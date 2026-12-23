//! What the microphone hears, on its way to safety. The audio callback only
//! puts frames into a queue. A thread of its own takes them out, keeps them,
//! and writes them to a file in the recovery folder as they come, so that a
//! take in progress outlives a crash.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_queue::ArrayQueue;
use innards_song::Tick;
use innards_song::file::write_text;
use serde::{Deserialize, Serialize};

/// Left and right of every frame, 32-bit floats with the low byte first.
const SOUND: &str = "take.sound";
/// [`Memo`] as text.
const MEMO: &str = "take.ron";

/// Between two looks into the queue.
const EVERY: Duration = Duration::from_millis(50);
/// Between two waits for the disk, which count when the power goes.
const SYNC: Duration = Duration::from_secs(3);

/// Where a take belongs in the song.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub track: u64,
    /// Song position where it begins.
    pub from: Tick,
    /// When the start of the song was or would have been heard.
    pub heard_from: Option<f64>,
    /// Seconds of count-in before it.
    pub count: f64,
}

/// What a microphone heard.
pub struct Heard {
    pub sample_rate: f32,
    pub frames: Vec<[f32; 2]>,
    /// When the first frame was in the air, on the clock of the output.
    pub first: Option<f64>,
}

impl Heard {
    /// Too short, or nothing but zeros: what a microphone gives that isn't
    /// allowed to listen.
    pub fn is_nothing(&self) -> bool {
        self.frames.len() < 1000 || self.frames.iter().all(|f| *f == [0.0; 2])
    }

    /// Left and right, or only one of them if nothing was plugged into the
    /// other.
    pub fn channels(&self) -> Vec<Vec<f32>> {
        let peak = |c: usize| self.frames.iter().fold(0.0f32, |m, f| m.max(f[c].abs()));
        let (l, r) = (peak(0), peak(1));
        let side = |c: usize| self.frames.iter().map(|f| f[c]).collect();
        // −40 dB: no more than noise and crosstalk.
        match () {
            _ if r <= l * 0.01 => vec![side(0)],
            _ if l <= r * 0.01 => vec![side(1)],
            _ if self.frames.iter().all(|f| f[0] == f[1]) => vec![side(0)],
            _ => vec![side(0), side(1)],
        }
    }
}

/// Everything needed to make a clip of the file with the sound.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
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
}

impl Head {
    fn new(sample_rate: f32) -> Self {
        // Enough for the machine to be busy with something else for a while.
        let queue = Arc::new(ArrayQueue::new(sample_rate as usize * 20));
        Self { queue, first: Arc::new(AtomicU64::new(f64::NAN.to_bits())) }
    }

    /// Frames heard at `when` (of the first) in seconds.
    pub fn put(&self, when: f64, frames: impl Iterator<Item = [f32; 2]>) {
        if self.first().is_none() {
            self.first.store(when.to_bits(), Ordering::Relaxed);
        }
        for f in frames {
            let _ = self.queue.push(f);
        }
    }

    fn first(&self) -> Option<f64> {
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
    sample_rate: f32,
    /// `None` once it has been stopped.
    orders: Option<Sender<Order>>,
    worker: Option<JoinHandle<Vec<[f32; 2]>>>,
    spot: Option<Spot>,
}

impl Tape {
    pub fn new(sample_rate: f32) -> Self {
        let head = Head::new(sample_rate);
        let (orders, rx) = channel();
        let mut reel = Reel { head: head.clone(), sample_rate, take: Vec::new(), spot: None, safe: None, copy: None, told: None };
        let worker = std::thread::spawn(move || {
            while reel.turn(&rx) {}
            reel.take
        });
        Self { head, sample_rate, orders: Some(orders), worker: Some(worker), spot: None }
    }

    /// Write a copy to the disk from now on, and what came so far.
    pub fn keep(&self, safe: Safe) {
        self.order(Order::Keep(safe));
    }

    /// Say where the take belongs; again whenever more is known.
    pub fn belongs(&mut self, spot: Spot) {
        if self.spot != Some(spot) {
            self.spot = Some(spot);
            self.order(Order::Spot(spot));
        }
    }

    fn order(&self, o: Order) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(o);
        }
    }

    /// Stop and hand over what was recorded.
    pub fn finish(mut self) -> Heard {
        let frames = self.stop();
        Heard { sample_rate: self.sample_rate, frames, first: self.head.first() }
    }

    /// Takes a moment at most: the thread wakes up at once.
    fn stop(&mut self) -> Vec<[f32; 2]> {
        self.orders = None;
        self.worker.take().and_then(|w| w.join().ok()).unwrap_or_default()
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
    take: Vec<[f32; 2]>,
    spot: Option<Spot>,
    safe: Option<Safe>,
    copy: Option<Backup>,
    /// The memo on the disk.
    told: Option<Memo>,
}

/// The file with the sound.
struct Backup {
    dir: PathBuf,
    file: File,
    /// Frames of the take that are in it.
    written: usize,
    synced: Instant,
}

impl Reel {
    /// Returns `false` when it is over.
    fn turn(&mut self, orders: &Receiver<Order>) -> bool {
        let on = match orders.recv_timeout(EVERY) {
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
        self.take.extend(std::iter::from_fn(|| self.head.queue.pop()));
        if let Err(e) = self.save() {
            // Once is enough; the recording itself goes on.
            if let Some(safe) = self.safe.take() {
                let _ = safe.trouble.send(e.to_string());
            }
            self.copy = None;
        }
        on
    }

    fn save(&mut self) -> std::io::Result<()> {
        let Some(safe) = &self.safe else { return Ok(()) };
        if self.copy.is_none() {
            let Ok(dir) = safe.folder.try_recv() else { return Ok(()) };
            let file = File::create(dir.join(SOUND))?;
            self.copy = Some(Backup { dir, file, written: 0, synced: Instant::now() });
        }
        let Some(c) = &mut self.copy else { return Ok(()) };
        if let Some(spot) = self.spot {
            let memo = Memo { sample_rate: self.sample_rate, first: self.head.first(), spot };
            if self.told != Some(memo) {
                let text = ron::to_string(&memo).map_err(std::io::Error::other)?;
                write_text(&c.dir.join(MEMO), &text).map_err(std::io::Error::other)?;
                self.told = Some(memo);
            }
        }
        // What is written is safe from a crash of this program at once.
        for part in self.take[c.written..].chunks(4096) {
            let bytes: Vec<u8> = part.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
            c.file.write_all(&bytes)?;
        }
        c.written = self.take.len();
        if c.synced.elapsed() > SYNC {
            c.file.sync_data()?;
            c.synced = Instant::now();
        }
        Ok(())
    }
}

/// The take that a crash has left in `dir`.
pub fn read(dir: &Path) -> Option<(Heard, Spot)> {
    let memo: Memo = ron::from_str(&std::fs::read_to_string(dir.join(MEMO)).ok()?).ok()?;
    let bytes = std::fs::read(dir.join(SOUND)).ok()?;
    let number = |b: &[u8]| b.try_into().map_or(0.0, f32::from_le_bytes);
    let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
    // The last frame may be half there.
    let frames = bytes.chunks_exact(8).map(|b| [clean(number(&b[..4])), clean(number(&b[4..]))]).collect();
    let heard = Heard { sample_rate: memo.sample_rate, frames, first: memo.first };
    (memo.sample_rate > 0.0 && !heard.is_nothing()).then_some((heard, memo.spot))
}

/// Is there one? Without reading it.
pub fn is_in(dir: &Path) -> bool {
    dir.join(MEMO).exists() && std::fs::metadata(dir.join(SOUND)).is_ok_and(|m| m.len() > 8000)
}

/// Remove the take in `dir`: it is part of the project now, or not wanted.
pub fn forget(dir: &Path) {
    for f in [MEMO, SOUND] {
        let _ = std::fs::remove_file(dir.join(f));
    }
}
