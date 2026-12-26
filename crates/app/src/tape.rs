//! What the microphone hears, on its way to safety. The audio callback only
//! puts frames into a queue. A thread of its own takes them out, keeps them,
//! and writes them to a file in the recovery folder as they come, so that a
//! take in progress outlives a crash.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use crossbeam_queue::ArrayQueue;
use innards_dsp::words::plain;
use innards_host::fs::{self, File};
use innards_host::time::Instant;
use innards_host::work::{self, Turning};
use innards_song::Tick;
use innards_song::file::write_text;
use serde::{Deserialize, Serialize};

/// Left and right of every frame, 32-bit floats with the low byte first. If a
/// take is in several files, these are the first frames.
const FILE: &str = "take.sound";
/// Frames in each of them. A browser stores a file as a whole whenever it has
/// changed, so there it never changes.
const PART: usize = if innards_host::WEB { 2 * 48_000 } else { usize::MAX };

fn part(dir: &Path, i: usize) -> PathBuf {
    dir.join(if i == 0 { FILE.to_string() } else { format!("take.{i}.sound") })
}

/// [`Memo`] as text.
const MEMO: &str = "take.ron";

/// Between two looks into the queue.
const EVERY: Duration = Duration::from_millis(50);
/// Between two waits for the disk, which count when the power goes.
const SYNC: Duration = Duration::from_secs(3);

/// Where a take belongs in the song.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub track: u64,
    /// Song position where it begins.
    pub from: Tick,
    /// When the start of the song was or would have been heard.
    pub heard_from: Option<f64>,
    /// Seconds of count-in before it.
    pub count: f64,
    /// The loop that the song went round in.
    #[serde(default)]
    pub looped: Option<(Tick, Tick)>,
    #[serde(default)]
    pub slips: Vec<Slip>,
}

/// The song stood still for a moment while the microphone went on: the
/// computer was too busy, or the output became another one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slip {
    /// Seconds of the song that were played since the take began.
    pub at: f64,
    /// Seconds that the sound is late from there on.
    pub by: f64,
}

/// What a microphone heard.
#[derive(Clone)]
pub struct Heard {
    pub sample_rate: f32,
    pub sound: Sound,
    /// When the first frame was in the air, on the clock of the output.
    pub first: Option<f64>,
}

impl Heard {
    /// Too short, or nothing but zeros: what a microphone gives that isn't
    /// allowed to listen.
    pub fn is_nothing(&self) -> bool {
        self.sound.len() < 1000 || self.sound.sides().all(|s| s.iter().all(|x| *x == 0.0))
    }

    /// Left and right, or only one of them if nothing was plugged into the
    /// other.
    pub fn channels(self) -> Vec<Vec<f32>> {
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let Sound { left, right } = self.sound;
        let Some(right) = right else { return vec![left] };
        let (l, r) = (peak(&left), peak(&right));
        // −40 dB: no more than noise and crosstalk.
        match () {
            _ if r <= l * 0.01 => vec![left],
            _ if l <= r * 0.01 => vec![right],
            _ => vec![left, right],
        }
    }
}

/// Frames in memory. Hours of them are gigabytes, and most microphones have
/// one channel: as long as both sides are the same, there is only one.
#[derive(Clone, Default)]
pub struct Sound {
    left: Vec<f32>,
    right: Option<Vec<f32>>,
}

impl Sound {
    fn push(&mut self, [l, r]: [f32; 2]) {
        /// Longer lists don't grow to twice their size but by this part.
        const LONG: usize = 1 << 24;
        let room = |x: &mut Vec<f32>| {
            if x.len() == x.capacity() && x.len() >= LONG {
                x.reserve_exact(x.len() / 8);
            }
        };
        if r != l && self.right.is_none() {
            self.right = Some(self.left.clone());
        }
        room(&mut self.left);
        self.left.push(l);
        if let Some(right) = &mut self.right {
            room(right);
            right.push(r);
        }
    }

    fn len(&self) -> usize {
        self.left.len()
    }

    fn sides(&self) -> impl Iterator<Item = &[f32]> {
        [Some(&self.left), self.right.as_ref()].into_iter().flatten().map(Vec::as_slice)
    }

    fn frame(&self, i: usize) -> [f32; 2] {
        [self.left[i], self.right.as_ref().unwrap_or(&self.left)[i]]
    }
}

impl FromIterator<[f32; 2]> for Sound {
    fn from_iter<I: IntoIterator<Item = [f32; 2]>>(frames: I) -> Self {
        let mut s = Self::default();
        frames.into_iter().for_each(|f| s.push(f));
        s
    }
}

/// What a take looks like while it grows: lowest and highest value of both
/// sides, for every few frames.
#[derive(Default)]
pub struct Outline {
    /// [`Self::BIN`] frames each.
    fine: Vec<[f32; 2]>,
    /// [`Self::MANY`] of those each, for hours seen from afar.
    coarse: Vec<[f32; 2]>,
    frames: usize,
}

impl Outline {
    const BIN: usize = 256;
    const MANY: usize = 64;

    fn push(&mut self, [l, r]: [f32; 2]) {
        let v = [l.min(r), l.max(r)];
        let bin = self.frames / Self::BIN;
        for (bins, i) in [(&mut self.fine, bin), (&mut self.coarse, bin / Self::MANY)] {
            match bins.get_mut(i) {
                Some(b) => *b = [b[0].min(v[0]), b[1].max(v[1])],
                None => bins.push(v),
            }
        }
        self.frames += 1;
    }

    /// Between two places in frames; `None` where nothing was heard yet.
    pub fn span(&self, from: f64, to: f64) -> Option<[f32; 2]> {
        if from < 0.0 || from >= self.frames as f64 {
            return None;
        }
        let far = to - from > (4 * Self::BIN * Self::MANY) as f64;
        let (bins, size) = if far { (&self.coarse, Self::BIN * Self::MANY) } else { (&self.fine, Self::BIN) };
        let i = (from as usize / size).min(bins.len() - 1);
        let j = ((to / size as f64).ceil() as usize).clamp(i + 1, bins.len());
        bins[i..j].iter().copied().reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
    }

    pub fn frames(&self) -> usize {
        self.frames
    }
}

/// Everything needed to make a clip of the file with the sound.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Memo {
    sample_rate: f32,
    first: Option<f64>,
    spot: Spot,
}

/// The end of the tape that the audio callback holds. Nothing here waits or
/// allocates.
#[derive(Clone)]
pub struct Head {
    queue: Arc<ArrayQueue<[f32; 2]>>,
    /// When the first frame was in the air (f64 bits); NaN = not yet.
    first: Arc<AtomicU64>,
    /// When the next one should be (the same).
    next: Arc<AtomicU64>,
    /// The last frames came later than that.
    late: Arc<AtomicBool>,
    /// Something other than zeros has come.
    sound: Arc<AtomicBool>,
    rate: f64,
    /// Frames on the tape.
    long: Arc<AtomicUsize>,
    /// Between the thread that empties the queue and the interface.
    outline: Arc<Mutex<Outline>>,
}

impl Head {
    fn new(sample_rate: f32) -> Self {
        // Enough for the machine to be busy with something else for a while.
        let queue = Arc::new(ArrayQueue::new(sample_rate as usize * 20));
        let never = || Arc::new(AtomicU64::new(f64::NAN.to_bits()));
        Self {
            queue,
            first: never(),
            next: never(),
            late: Arc::default(),
            sound: Arc::default(),
            rate: sample_rate as f64,
            long: Arc::default(),
            outline: Arc::default(),
        }
    }

    /// Frames heard at `when` (of the first) in seconds.
    pub fn put(&self, when: f64, frames: impl Iterator<Item = [f32; 2]>) {
        if self.first().is_none() {
            self.first.store(when.to_bits(), Ordering::Relaxed);
            self.next.store(when.to_bits(), Ordering::Relaxed);
        }
        let mut next = f64::from_bits(self.next.load(Ordering::Relaxed));
        // Frames that were lost on the way leave a gap: what comes after it
        // stays where it was in time. A single time can be wrong, and clocks
        // run a little differently; both are no gap.
        let gap = when - next;
        let late = (0.02..2.0).contains(&gap);
        if !late {
            let little = 2e-4 * frames.size_hint().0 as f64 / self.rate;
            next += gap.clamp(-little, little);
        } else if self.late.load(Ordering::Relaxed) {
            for _ in 0..(gap * self.rate) as usize {
                let _ = self.queue.push([0.0; 2]);
            }
            next = when;
        }
        self.late.store(late && next < when, Ordering::Relaxed);
        let (mut count, mut sound) = (0, false);
        for f in frames {
            let _ = self.queue.push(f);
            count += 1;
            sound |= f != [0.0; 2];
        }
        self.next.store((next + count as f64 / self.rate).to_bits(), Ordering::Relaxed);
        if sound {
            self.sound.store(true, Ordering::Relaxed);
        }
    }

    #[cfg(test)]
    pub fn waits(&self) -> bool {
        !self.queue.is_empty()
    }

    /// What it looks like so far. Not for the audio callback: this may wait.
    pub fn outline(&self) -> MutexGuard<'_, Outline> {
        self.outline.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn first(&self) -> Option<f64> {
        Some(f64::from_bits(self.first.load(Ordering::Relaxed))).filter(|t| !t.is_nan())
    }
}

/// Where copies go: the folder, as soon as it is there, and who to tell if
/// that doesn't work.
pub struct Safe {
    pub folder: Receiver<PathBuf>,
    pub trouble: Sender<String>,
}

enum Order {
    Keep(Safe),
    Spot(Spot),
}

/// A recording that is going on. Dropping it throws it away, but not its file.
pub struct Tape {
    pub head: Head,
    pub sample_rate: f32,
    /// Frames that fit into a file when both sides differ: three hours at
    /// 48 kHz. What doesn't fit can't be saved with the song. A browser has
    /// less room, and keeps several copies on the way.
    most: usize,
    orders: Option<Sender<Order>>,
    worker: Option<Turning<(Reel, Receiver<Order>)>>,
    spot: Option<Spot>,
}

impl Tape {
    pub fn new(sample_rate: f32) -> Self {
        let head = Head::new(sample_rate);
        let (orders, rx) = channel();
        let reel = Reel { head: head.clone(), sample_rate, take: Sound::default(), spot: None, safe: None, copy: None, told: None, part: PART };
        let worker = Turning::start((reel, rx), |(reel, rx)| reel.turn(rx), EVERY);
        let most = if innards_host::WEB { 600 } else { innards_dsp::MOST_WAV as usize / 8 / sample_rate as usize - 60 } * sample_rate as usize;
        Self { head, sample_rate, most, orders: Some(orders), worker: Some(worker), spot: None }
    }

    /// Write a copy to the disk from now on, and what came so far.
    pub fn keep(&self, safe: Safe) {
        self.order(Order::Keep(safe));
    }

    /// Say where the take belongs; again whenever more is known.
    pub fn belongs(&mut self, spot: Spot) {
        if self.spot.as_ref() != Some(&spot) {
            self.spot = Some(spot.clone());
            self.order(Order::Spot(spot));
        }
    }

    /// So many seconds have come, and nothing but zeros.
    pub fn is_silent_for(&self, seconds: f32) -> bool {
        !self.head.sound.load(Ordering::Relaxed) && self.head.long.load(Ordering::Relaxed) as f32 > seconds * self.sample_rate
    }

    /// Nothing more should be recorded on it.
    pub fn is_full(&self) -> bool {
        self.head.long.load(Ordering::Relaxed) >= self.most
    }

    #[cfg(test)]
    pub fn cut(&mut self, most: usize) {
        self.most = most;
    }

    fn order(&self, o: Order) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(o);
        }
    }

    /// Stop and hand over what was recorded.
    pub fn finish(mut self) -> Heard {
        let sound = self.stop();
        Heard { sample_rate: self.sample_rate, sound, first: self.head.first() }
    }

    /// Takes a moment at most: the thread wakes up at once.
    fn stop(&mut self) -> Sound {
        self.orders = None;
        self.worker.take().and_then(Turning::finish).map(|w| w.0.take).unwrap_or_default()
    }
}

impl Drop for Tape {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The thread's side.
struct Reel {
    head: Head,
    sample_rate: f32,
    take: Sound,
    spot: Option<Spot>,
    safe: Option<Safe>,
    copy: Option<Backup>,
    /// The memo on the disk.
    told: Option<Memo>,
    /// See [`PART`].
    part: usize,
}

/// The files with the sound.
struct Backup {
    dir: PathBuf,
    /// The one that grows.
    file: Option<File>,
    /// Frames of the take that are in it.
    written: usize,
    synced: Instant,
}

impl Reel {
    /// Returns `false` when it is over.
    fn turn(&mut self, orders: &Receiver<Order>) -> bool {
        let on = match work::listen(orders, EVERY) {
            Ok(Order::Keep(safe)) => {
                self.safe = Some(safe);
                true
            }
            Ok(Order::Spot(spot)) => {
                self.spot = Some(spot);
                true
            }
            Err(e) => e == RecvTimeoutError::Timeout,
        };
        let mut outline = self.head.outline();
        while let Some(f) = self.head.queue.pop() {
            self.take.push(f);
            outline.push(f);
        }
        drop(outline);
        self.head.long.store(self.take.len(), Ordering::Relaxed);
        if let Err(e) = self.save(!on) {
            // Once is enough; the recording itself goes on.
            if let Some(safe) = self.safe.take() {
                let _ = safe.trouble.send(plain(&e));
            }
            self.copy = None;
        }
        on
    }

    /// `over`: nothing more will come.
    fn save(&mut self, over: bool) -> std::io::Result<()> {
        let Some(safe) = &self.safe else { return Ok(()) };
        if self.copy.is_none() {
            let Ok(dir) = safe.folder.try_recv() else { return Ok(()) };
            self.copy = Some(Backup { dir, file: None, written: 0, synced: Instant::now() });
        }
        let Some(c) = &mut self.copy else { return Ok(()) };
        if let Some(spot) = &self.spot {
            let memo = Memo { sample_rate: self.sample_rate, first: self.head.first(), spot: spot.clone() };
            if self.told.as_ref() != Some(&memo) {
                let text = ron::to_string(&memo).map_err(std::io::Error::other)?;
                write_text(&c.dir.join(MEMO), &text).map_err(std::io::Error::other)?;
                self.told = Some(memo);
            }
        }
        // What is written is safe from a crash of this program at once.
        // In parts only whole ones, and at the end what is left.
        let ready = if over || self.part == usize::MAX { self.take.len() } else { self.take.len() / self.part * self.part };
        while c.written < ready {
            let (i, done) = (c.written / self.part, c.written % self.part);
            if done == 0 {
                c.file = None;
            }
            let file = match &mut c.file {
                Some(f) => f,
                None => c.file.insert(File::create(part(&c.dir, i))?),
            };
            let to = ready.min(c.written + (self.part - done).min(4096));
            let bytes: Vec<u8> = (c.written..to).flat_map(|i| self.take.frame(i)).flat_map(f32::to_le_bytes).collect();
            file.write_all(&bytes)?;
            c.written = to;
        }
        if let Some(f) = c.file.as_ref().filter(|_| c.synced.elapsed() > SYNC) {
            f.sync_data()?;
            c.synced = Instant::now();
        }
        Ok(())
    }
}

/// The take that a crash has left in `dir`.
pub fn read(dir: &Path) -> Option<(Heard, Spot)> {
    let memo: Memo = ron::from_str(&fs::read_to_string(dir.join(MEMO)).ok()?).ok()?;
    let mut file: Box<dyn Read> = Box::new(File::open(dir.join(FILE)).ok()?);
    for i in 1.. {
        let Ok(more) = File::open(part(dir, i)) else { break };
        file = Box::new(file.chain(more));
    }
    let mut file = std::io::BufReader::new(file);
    let number = |b: &[u8]| b.try_into().map_or(0.0, f32::from_le_bytes);
    let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
    let mut b = [0; 8];
    // The last frame may be half there.
    let frames = std::iter::from_fn(|| file.read_exact(&mut b).ok().map(|_| [clean(number(&b[..4])), clean(number(&b[4..]))]));
    let heard = Heard { sample_rate: memo.sample_rate, sound: frames.collect(), first: memo.first };
    (memo.sample_rate > 0.0 && !heard.is_nothing()).then_some((heard, memo.spot))
}

/// Is there one? Without reading it.
pub fn is_in(dir: &Path) -> bool {
    fs::is_there(&dir.join(MEMO)) && fs::metadata(dir.join(FILE)).is_ok_and(|m| m.len() > 8000)
}

/// Remove the take in `dir`: it is part of the project now, or not wanted.
pub fn forget(dir: &Path) {
    let _ = fs::remove_file(dir.join(MEMO));
    // One that couldn't be written may be missing.
    let _ = fs::remove_file(part(dir, 0));
    for i in 1.. {
        if fs::remove_file(part(dir, i)).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lost_frames_leave_a_gap_and_wrong_times_do_not() {
        let block = 480;
        // Blocks of a hundredth of a second, each full of its own number.
        let taped = |when: &dyn Fn(usize) -> f64| {
            let tape = Tape::new(48_000.0);
            for i in 0..200 {
                tape.head.put(when(i), (0..block).map(|_| [i as f32 + 1.0; 2]));
            }
            tape.finish().sound.left
        };
        // Clocks that run apart by one in ten thousand, that jump about, and
        // one time that is wrong.
        let even = |i: usize| i as f64 * 0.010001 + 0.003 * (i as f64 * 1.3).sin() + if i == 50 { 0.2 } else { 0.0 };
        assert_eq!(taped(&even).len(), 200 * block);
        // A tenth of a second is lost.
        let sound = taped(&|i| i as f64 * 0.01 + if i >= 100 { 0.1 } else { 0.0 });
        assert_eq!(sound.len(), 210 * block);
        let at = sound.iter().position(|x| *x == 151.0).unwrap();
        assert!(at.abs_diff(160 * block) < 50, "{at}");
    }

    #[test]
    fn a_take_in_several_files_is_one() {
        let dir = std::env::temp_dir().join(format!("innards-parts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let head = Head::new(48_000.0);
        let ((tx, folder), (trouble, _keep)) = (channel(), channel());
        tx.send(dir.clone()).unwrap();
        let spot = Spot { track: 1, from: 0, heard_from: None, count: 0.0, looped: None, slips: Vec::new() };
        let safe = Some(Safe { folder, trouble });
        let mut reel = Reel { head, sample_rate: 48_000.0, take: Sound::default(), spot: Some(spot), safe, copy: None, told: None, part: 5000 };
        let files = || std::fs::read_dir(&dir).unwrap().filter(|f| f.as_ref().unwrap().path().extension().is_some_and(|e| e == "sound")).count();
        for n in 1..=4 {
            (0..4500).for_each(|i| reel.take.push([(n * 10_000 + i) as f32; 2]));
            reel.save(false).unwrap();
            assert_eq!(files(), 4500 * n / 5000, "only whole ones");
        }
        // After a crash the last part is missing, and otherwise nothing.
        let now = read(&dir).unwrap().0.sound;
        assert_eq!(now.left, reel.take.left[..15_000]);
        reel.save(true).unwrap();
        assert_eq!((files(), read(&dir).unwrap().0.sound.left == reel.take.left), (4, true));
        assert!(is_in(&dir));
        forget(&dir);
        assert!(!is_in(&dir) && files() == 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn one_channel_is_kept_once_and_two_are_when_they_differ() {
        let one = |n: usize| (0..n).map(|i| [i as f32; 2]);
        let s: Sound = one(5000).collect();
        assert!(s.right.is_none() && s.len() == 5000);
        let s: Sound = one(5000).chain([[1.0, 2.0], [3.0, 4.0]]).collect();
        assert_eq!((s.frame(7), s.frame(5000), s.frame(5001)), ([7.0; 2], [1.0, 2.0], [3.0, 4.0]));
        assert_eq!(s.sides().map(<[f32]>::len).collect::<Vec<_>>(), [5002; 2]);
    }
}
