//! The audio thread: transport, tracks, buses, mixing.
//!
//! A callback buffer is cut into slices of at most [`BLOCK`] frames at which
//! song position and automation are updated. Each track then renders the
//! whole buffer as one job; buses and side-chain listeners depend on the
//! tracks they hear, and [`crate::pool`] spreads the jobs over cores.

use std::cell::UnsafeCell;
use std::sync::{Arc, LazyLock};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crossbeam_queue::ArrayQueue;
use innards_dsp::{BLOCK, Sample};
use innards_dsp::math::{db_to_gain, hermite};
use innards_engine::{Clock, Engine, Event, Timed};
use innards_host::time::Instant;

use crate::course::{Course, Jump, MOST_WAIT, Slice};
use crate::ear::{Ear, Listener};
use crate::joints::{Cut, Delay, Mend, Stereo};
use crate::model::PPQ;
use crate::pool::{Flush, Jobs, Pool};
use crate::score::{Dest, Region, Score, TrackScore};
use crate::trail::{Moment, Past, Place, Trail};

/// Largest buffer processed at once; bigger callbacks are split.
pub const MAX_FRAMES: usize = 2048;
pub(crate) const MAX_SENDS: usize = 16;
const MAX_EVENTS: usize = 4096;
/// See [`StripShared::shut`].
pub(crate) const MAIN: u32 = 1 << 31;
/// Length of the master and focus-track taps for visualisers.
pub const TAP_LEN: usize = 16_384;

pub(crate) fn load(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}
pub(crate) fn store(a: &AtomicU32, v: f32) {
    a.store(v.to_bits(), Ordering::Relaxed);
}

/// Mixer controls and meters of one track, shared with the host.
pub(crate) struct StripShared {
    pub gain: AtomicU32,
    pub pan: AtomicU32,
    pub width: AtomicU32,
    pub audible: AtomicBool,
    /// Ways out that stay closed while others are soloed: [`MAIN`], and bit
    /// `i` for send `i`.
    pub shut: AtomicU32,
    pub sends: [AtomicU32; MAX_SENDS],
    /// Highest peak since the host last looked.
    pub peak: [AtomicU32; 2],
    pub rms: [AtomicU32; 2],
    /// Fader position in dB as heard now, automation included.
    pub gain_now: AtomicU32,
    pub pan_now: AtomicU32,
    pub past: Past,
    /// A device of this track that has just panicked; 0 = none.
    pub crashed: AtomicU64,
}

impl StripShared {
    pub fn new() -> Self {
        let zero = || AtomicU32::new(0);
        Self {
            gain: AtomicU32::new(1.0f32.to_bits()),
            pan: zero(),
            width: AtomicU32::new(1.0f32.to_bits()),
            audible: AtomicBool::new(true),
            shut: zero(),
            sends: std::array::from_fn(|_| zero()),
            peak: [zero(), zero()],
            rms: [zero(), zero()],
            gain_now: zero(),
            pan_now: zero(),
            past: Past::new(),
            crashed: AtomicU64::new(0),
        }
    }
}

pub(crate) enum Cmd {
    Rig(Box<Rig>),
    Score(Box<Score>),
    /// Ticks of metronome to hear first.
    Play(f64),
    Stop,
    /// Ticks.
    Seek(f64),
    /// Ticks.
    Loop(Option<(f64, f64)>),
    Click(bool),
    Record(bool),
    Live(u64, Event),
    /// The same for notes that nobody plays, and that aren't recorded.
    Strike(u64, Event),
    /// Which track feeds the second tap; 0 = none.
    Focus(u64),
    /// Kill all sound and state.
    Reset,
    /// Play a sample straight to the output, replacing the previous one.
    Audition(Option<Arc<Sample>>),
}

#[allow(dead_code)] // held only to be dropped on the host thread
pub(crate) enum Trash {
    Rig(Box<Rig>),
    Score(Box<Score>),
    Sample(Arc<Sample>),
}

/// Frames in a [`Tap`]. A browser may work far ahead, and what is shown is
/// what is heard.
const TAP_RING: usize = if innards_host::WEB { 8 * TAP_LEN } else { TAP_LEN };

/// A stereo ring for visualisers.
pub(crate) struct Tap {
    pub data: [Box<[AtomicU32]>; 2],
    pub head: AtomicU32,
}

impl Tap {
    fn new() -> Self {
        let ring = || (0..TAP_RING).map(|_| AtomicU32::new(0)).collect();
        Self { data: [ring(), ring()], head: AtomicU32::new(0) }
    }
    fn write(&self, l: &[f32], r: &[f32]) {
        let head = self.head.load(Ordering::Relaxed) as usize;
        for (ring, x) in self.data.iter().zip([l, r]) {
            for (i, v) in x.iter().enumerate() {
                store(&ring[(head + i) % TAP_RING], *v);
            }
        }
        self.head.store(((head + l.len()) % TAP_RING) as u32, Ordering::Release);
    }
    /// What was written before `head`, oldest first.
    pub fn read(&self, head: u32, left: &mut [f32], right: &mut [f32]) {
        for (ring, out) in self.data.iter().zip([left, right]) {
            let n = out.len().min(TAP_LEN);
            for (i, o) in out[..n].iter_mut().enumerate() {
                *o = load(&ring[(head as usize + TAP_RING - n + i) % TAP_RING]);
            }
        }
    }
}

/// Everything the two sides share.
pub(crate) struct Link {
    pub cmds: ArrayQueue<Cmd>,
    pub trash: ArrayQueue<Trash>,
    /// (track, tick, event) of live playing while recording.
    pub recorded: ArrayQueue<(u64, f64, Event)>,
    /// What [`crate::LiveSender`]s played, for the interface.
    pub heard: ArrayQueue<Event>,
    /// Song position in ticks (f64 bits).
    pub position: AtomicU64,
    pub playing: AtomicBool,
    /// Ticks until the song starts, while it is being counted in.
    pub counting: AtomicU32,
    pub load: AtomicU32,
    /// When the start of the song was or would have been heard, on the clock
    /// given to [`AudioSide::set_clock`] (f64 bits); NaN = not known.
    pub heard_from: AtomicU64,
    /// Track on which each key held live was struck; 0 = none.
    pub struck: [AtomicU64; 128],
    pub master: Tap,
    pub focus: Tap,
    /// What was made for when.
    pub trail: Trail,
    /// Goes up before anything changes that is heard.
    pub touched: AtomicU32,
    pub ear: Ear,
}

impl Link {
    pub fn new() -> Self {
        Self {
            cmds: ArrayQueue::new(4096),
            trash: ArrayQueue::new(256),
            recorded: ArrayQueue::new(4096),
            heard: ArrayQueue::new(256),
            position: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            counting: AtomicU32::new(0),
            load: AtomicU32::new(0),
            heard_from: AtomicU64::new(f64::NAN.to_bits()),
            struck: std::array::from_fn(|_| AtomicU64::new(0)),
            master: Tap::new(),
            focus: Tap::new(),
            trail: Trail::new(),
            touched: AtomicU32::new(0),
            ear: Ear::new(),
        }
    }
}

/// Seconds. In a shorter loop the song would jump about more often than a
/// buffer has room for.
const SHORTEST_LOOP: f64 = 0.002;

/// Beats before the start in which a note was meant for the start: closer to
/// it than to the last eighth of the count-in.
const EARLY: f64 = 0.25;

fn stereo() -> Stereo {
    [vec![0.0; MAX_FRAMES], vec![0.0; MAX_FRAMES]]
}

/// The track that a device listens to beside its input.
pub(crate) struct Side {
    pub job: usize,
    track: u64,
    /// Until the input of the device is as late as the track.
    delay: Delay,
    late: Stereo,
}

impl Side {
    pub fn new(job: usize, track: u64, delay: usize) -> Self {
        let late = if delay > 0 { stereo() } else { Default::default() };
        Self { job, track, delay: Delay::new(delay), late }
    }
}

pub(crate) struct Slot {
    pub id: u64,
    /// `None` means: take the running engine from the previous rig.
    pub engine: Option<Box<Engine>>,
    pub bypass: bool,
    /// Samples between the song and what is heard after this device.
    pub late: usize,
    pub side: Option<Side>,
    /// 1 = effect in, 0 = bypassed; glides.
    wet: f32,
    /// Bypassed, and not running.
    slept: bool,
    /// It panicked and is left out until it is edited.
    broken: bool,
    #[cfg(test)]
    sabotaged: bool,
}

impl Slot {
    pub fn new(id: u64, engine: Option<Box<Engine>>, bypass: bool, late: usize, side: Option<Side>) -> Self {
        Self {
            id,
            engine,
            bypass,
            late,
            side,
            wet: if bypass { 0.0 } else { 1.0 },
            slept: false,
            broken: false,
            #[cfg(test)]
            sabotaged: false,
        }
    }
}

/// Something a bus hears.
pub(crate) struct Source {
    pub job: usize,
    track: u64,
    /// Send index on the source track, or its main output.
    pub send: Option<usize>,
    /// What is still missing until it is as late as the others. Mostly
    /// nothing: tracks begin late rather than being held back here.
    delay: Delay,
    /// 1 = not delayed, since somebody sings into it right now and wants to
    /// hear it at once; glides.
    direct: f32,
    mend: Mend,
    cut: Cut,
}

impl Source {
    pub fn new(job: usize, track: u64, send: Option<usize>, delay: usize) -> Self {
        Self { job, track, send, delay: Delay::new(delay), direct: 0.0, mend: Mend::default(), cut: Cut::No }
    }
}

pub(crate) struct TrackRt {
    pub id: u64,
    pub shared: Arc<StripShared>,
    pub has_instrument: bool,
    pub slots: Vec<Slot>,
    pub sources: Vec<Source>,
    /// `true` = pre-fader.
    pub sends: Vec<bool>,
    /// Samples between the song and what the fader hears.
    pub late: usize,
    /// Samples by which the track does later what the transport does, see
    /// [`Course`].
    pub wait: usize,
    /// The frame of the course that comes next.
    next: Option<u64>,
    score: usize,
    cur: Stereo,
    tmp: Stereo,
    /// After the inserts, before the fader (side chains listen here).
    pre: Stereo,
    out: Stereo,
    send_out: Vec<Stereo>,
    events: Vec<Timed>,
    /// Keys the song has struck and not let go yet, one bit each.
    down: u128,
    /// The same of the player.
    held: u128,
    /// Of the audio clips.
    mend: Mend,
    /// Is the main output open?
    open: f32,
    /// (gain left, gain right, width) reached so far; NaN = start.
    now: [f32; 3],
    send_now: Vec<f32>,
    rms: [f32; 2],
    /// What the last buffer took, in units of [`Round::stopwatch`], and what one
    /// usually takes.
    cost: u64,
    usual: f32,
}

impl TrackRt {
    pub fn new(
        id: u64,
        shared: Arc<StripShared>,
        has_instrument: bool,
        slots: Vec<Slot>,
        sources: Vec<Source>,
        sends: Vec<bool>,
        late: usize,
    ) -> Self {
        Self {
            id,
            shared,
            has_instrument,
            slots,
            sources,
            late,
            wait: 0,
            next: None,
            score: usize::MAX,
            cur: stereo(),
            tmp: stereo(),
            pre: stereo(),
            out: stereo(),
            send_out: sends.iter().map(|_| stereo()).collect(),
            events: Vec::with_capacity(MAX_EVENTS),
            down: 0,
            held: 0,
            mend: Mend::default(),
            open: f32::NAN,
            now: [f32::NAN; 3],
            send_now: vec![f32::NAN; sends.len()],
            sends,
            rms: [0.0; 2],
            cost: 0,
            usual: 0.0,
        }
    }
}

pub(crate) struct Rig {
    /// Dependencies come before dependants; the master is last.
    tracks: Vec<UnsafeCell<TrackRt>>,
    deps: Vec<Vec<usize>>,
    /// The order to take the tracks in.
    order: Vec<usize>,
    /// What stands between the start of a track and the end of the buffer:
    /// its own cost and that of the longest chain that waits for it.
    ahead: Vec<f32>,
}

// SAFETY: a `TrackRt` is only mutated by the one job that owns it, and only
// read by jobs that depend on it (see `Jobs`).
unsafe impl Sync for Rig {}

impl Rig {
    pub fn new(tracks: Vec<TrackRt>, deps: Vec<Vec<usize>>) -> Self {
        let n = tracks.len();
        Self {
            tracks: tracks.into_iter().map(UnsafeCell::new).collect(),
            deps,
            order: (0..n).collect(),
            ahead: vec![0.0; n],
        }
    }

    /// Longest way to the end first: that keeps the helpers busy and the last
    /// of them from finishing late.
    fn schedule(&mut self) {
        let Self { tracks, deps, order, ahead } = self;
        ahead.fill(0.0);
        for j in (0..tracks.len()).rev() {
            ahead[j] += tracks[j].get_mut().usual;
            for &d in &deps[j] {
                ahead[d] = ahead[d].max(ahead[j]);
            }
        }
        // A track is never further from the end than what it waits for, and
        // comes later in the list: with ties in list order it follows.
        order.sort_unstable_by(|a, b| ahead[*b].total_cmp(&ahead[*a]).then(a.cmp(b)));
    }

    fn iter_mut(&mut self) -> impl Iterator<Item = &mut TrackRt> {
        self.tracks.iter_mut().map(|t| t.get_mut())
    }

    /// Move running engines and smoothing state over from `old`.
    fn adopt(&mut self, old: &mut Rig) {
        for t in self.iter_mut() {
            if let Some(o) = old.iter_mut().find(|o| o.id == t.id) {
                t.now = o.now;
                t.rms = o.rms;
                (t.down, t.held, t.next) = (o.down, o.held, o.next);
                (t.mend, t.open) = (o.mend, o.open);
                t.usual = o.usual;
                for (n, v) in t.send_now.iter_mut().zip(&o.send_now) {
                    *n = *v;
                }
                adopt_sources(&mut t.sources, &mut o.sources);
                for s in &mut t.slots {
                    let Some(side) = &mut s.side else { continue };
                    let old = o.slots.iter_mut().find(|o| o.id == s.id).and_then(|o| o.side.as_mut());
                    if let Some(old) = old.filter(|o| o.track == side.track) {
                        side.delay.adopt(&mut old.delay);
                    }
                }
            }
            for s in t.slots.iter_mut().filter(|s| s.engine.is_none()) {
                if let Some(o) = old.iter_mut().flat_map(|o| &mut o.slots).find(|o| o.id == s.id) {
                    std::mem::swap(&mut s.engine, &mut o.engine);
                    s.wet = o.wet;
                    s.slept = o.slept;
                    s.broken = o.broken;
                }
            }
        }
    }

    /// Samples by which the mix is late to keep all tracks in time.
    fn delay(&mut self) -> usize {
        self.tracks.last_mut().map_or(0, |t| t.get_mut().late)
    }

    fn bind(&mut self, score: &Score) {
        for t in self.iter_mut() {
            t.score = score.tracks.iter().position(|s| s.id == t.id).unwrap_or(usize::MAX);
            for e in t.slots.iter_mut().filter_map(|s| s.engine.as_mut()) {
                e.clear_automation();
            }
        }
    }
}

/// Those that are still there go on with the sound they hold.
fn adopt_sources(new: &mut [Source], old: &mut [Source]) {
    for i in 0..new.len() {
        // The number of a send changes when one before it is removed. Several
        // from one track to the same bus are told apart by their order.
        let alike = |a: &Source, b: &Source| a.track == b.track && a.send.is_some() == b.send.is_some();
        let nth = new[..i].iter().filter(|s| alike(s, &new[i])).count();
        let Some(o) = old.iter_mut().filter(|o| alike(o, &new[i])).nth(nth) else { continue };
        let s = &mut new[i];
        (s.direct, s.mend) = (o.direct, o.mend);
        s.cut = if s.delay.adopt(&mut o.delay) { o.cut } else { Cut::Maybe };
    }
}

/// The clock that costs are measured with by default.
fn nanos() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_nanos() as u64
}

/// One buffer's worth of work.
struct Round<'a> {
    rig: &'a Rig,
    score: &'a Score,
    course: &'a Course,
    /// The frame of the course at which this buffer begins.
    start: u64,
    live: &'a [(u64, Event)],
    frames: usize,
    /// The player's notes end now: playback was started, stopped or moved.
    hush: bool,
    /// The song was edited: notes may have gone from under the playhead.
    edited: bool,
    /// The tempo has changed, so tracks that wait are elsewhere.
    retuned: bool,
    /// The song went back to where it was some frames ago.
    again: bool,
    /// Nobody has played along yet, so nothing sounds before the beginning.
    alone: bool,
    sr: f32,
    stopwatch: Option<fn() -> u64>,
    /// The number of this buffer, for the trail.
    number: u32,
    /// The track that hears the microphone, and what it hears.
    ear: Option<(u64, &'a Stereo)>,
}

impl Round<'_> {
    /// What a track does that waits for so many samples.
    fn slices(&self, wait: usize) -> impl Iterator<Item = Slice> {
        self.course.view(self.start - wait as u64, self.frames).map(|mut s| {
            if s.at == 0 && self.again && s.playing && s.jump == Jump::No {
                s.jump = Jump::Loop;
            }
            s
        })
    }

    /// Where the song was when what comes out at the end of `s`, `late`
    /// samples behind it, was played: automation belongs to what is heard.
    fn heard(&self, s: &Slice, wait: usize, late: usize) -> f64 {
        if late == wait {
            return s.tick.1;
        }
        self.course.tick(self.start + (s.at + s.n) as u64 - late as u64)
    }
}

impl Jobs for Round<'_> {
    fn count(&self) -> usize {
        self.rig.tracks.len()
    }
    fn turn(&self, turn: usize) -> usize {
        self.rig.order[turn]
    }
    fn deps(&self, job: usize) -> &[usize] {
        &self.rig.deps[job]
    }
    unsafe fn run(&self, job: usize) {
        // SAFETY: this job has exclusive use of its track; the tracks it
        // depends on are finished and only read from here on.
        let t = unsafe { &mut *self.rig.tracks[job].get() };
        let other = |j: usize| unsafe { &*self.rig.tracks[j].get() };
        let before = self.stopwatch.map(|c| c());
        render_track(t, &other, self);
        if let (Some(c), Some(b)) = (self.stopwatch, before) {
            t.cost = c() - b;
            t.usual += (t.cost as f32 - t.usual) * 0.1;
        }
    }
}

fn render_track<'t>(t: &mut TrackRt, other: &dyn Fn(usize) -> &'t TrackRt, r: &Round) {
    let empty = TrackScore::default();
    let score = r.score.tracks.get(t.score).unwrap_or(&empty);
    t.cur.iter_mut().for_each(|c| c[..r.frames].fill(0.0));

    for s in &mut t.sources {
        let from = other(s.job);
        let src = match s.send {
            Some(k) => &from.send_out[k],
            None => &from.out,
        };
        let direct = r.ear.is_some_and(|e| e.0 == from.id);
        mix(s, src, &mut t.cur, &mut t.tmp, r.frames, if direct { 1.0 } else { 0.0 }, r.sr);
    }
    if let Some((_, heard)) = r.ear.filter(|e| e.0 == t.id && !t.has_instrument) {
        for (d, x) in t.cur.iter_mut().zip(heard) {
            d[..r.frames].iter_mut().zip(x).for_each(|(d, x)| *d += x);
        }
    }
    for side in t.slots.iter_mut().filter_map(|s| s.side.as_mut()).filter(|s| s.delay.len() > 0) {
        let Side { job, delay, late, .. } = side;
        delay.run(&other(*job).pre, r.frames, |c, i, x| late[c][i] = x);
    }

    let start = r.start - t.wait as u64;
    // Does it go on somewhere else, since it waits longer now or less long?
    let moved = !r.again && t.next.is_some_and(|n| n != start || r.retuned && t.wait > 0);
    t.next = Some(start + r.frames as u64);
    for s in r.slices(t.wait) {
        if s.before && r.alone {
            continue;
        }
        let range = collect_events(t, score, r, &s, moved);
        play_clips(t, score, r, &s, moved);
        let clock = Clock { bpm: s.bpm, beat: s.beat, playing: s.playing };
        automate(t, score, &s, r);
        for i in 0..t.slots.len() {
            run_slot(t, i, other, &clock, &s, range.clone(), r.sr);
        }
    }
    strip(t, score, r);
}

fn mix(s: &mut Source, src: &Stereo, dst: &mut Stereo, tmp: &mut Stereo, frames: usize, direct: f32, sr: f32) {
    let cut = std::mem::replace(&mut s.cut, Cut::No);
    if s.delay.len() == 0 && cut == Cut::No && s.mend.idle() {
        for (c, (d, x)) in dst.iter_mut().zip(src).enumerate() {
            s.mend.see(&x[..frames], c);
            d[..frames].iter_mut().zip(x).for_each(|(d, x)| *d += *x);
        }
        return;
    }
    let step = 100.0 / sr;
    let mut now = s.direct;
    s.delay.run(src, frames, |c, i, late| {
        if i == 0 {
            now = s.direct;
        }
        now += (direct - now).clamp(-step, step);
        tmp[c][i] = late + (src[c][i] - late) * now;
    });
    s.direct = now;
    for (c, (d, x)) in dst.iter_mut().zip(tmp).enumerate() {
        s.mend.run(&mut x[..frames], c, cut, sr);
        d[..frames].iter_mut().zip(x).for_each(|(d, x)| *d += *x);
    }
}

/// The audio clips, cut without a click.
fn play_clips(t: &mut TrackRt, score: &TrackScore, r: &Round, s: &Slice, moved: bool) {
    let sounds = s.playing && !score.regions.is_empty();
    if !sounds && t.mend.rests() {
        return;
    }
    let w = s.at..s.at + s.n;
    t.tmp.iter_mut().for_each(|c| c[w.clone()].fill(0.0));
    if sounds {
        for region in &score.regions {
            play_region(region, s, &mut t.tmp, r.sr);
        }
    }
    let cut = match s.jump {
        _ if s.release || moved && s.at == 0 => Cut::Yes,
        // The page goes back to the same music.
        Jump::Loop if s.at == 0 && r.again => Cut::Maybe,
        Jump::Loop | Jump::Seek => Cut::Yes,
        Jump::No if s.at == 0 && r.edited => Cut::Maybe,
        Jump::No => Cut::No,
    };
    for c in 0..2 {
        t.mend.run(&mut t.tmp[c][w.clone()], c, cut, r.sr);
        t.cur[c][w.clone()].iter_mut().zip(&t.tmp[c][w.clone()]).for_each(|(d, x)| *d += *x);
    }
}

/// Append this slice's events, with frames relative to the slice.
fn collect_events(t: &mut TrackRt, score: &TrackScore, r: &Round, s: &Slice, moved: bool) -> std::ops::Range<usize> {
    let first = s.at == 0;
    if first {
        t.events.clear();
    }
    let moved = moved && first;
    let start = t.events.len();
    if !t.has_instrument {
        return start..start;
    }
    let id = t.id;
    let TrackRt { events, down, held, .. } = t;
    let mut push = |frame: usize, event: Event| {
        if events.len() < events.capacity() {
            events.push(Timed { frame: frame as u32, event });
        }
    };
    if first && r.hush {
        keys(*held).for_each(|k| push(0, Event::off(k)));
        *held = 0;
    }
    // Notes of the song that nothing will end any more.
    let mut orphans = match s.jump {
        Jump::Loop => *down,
        _ if first && (r.edited || moved) => *down & !if s.playing { held_at(score, s.tick.0) } else { 0 },
        _ => 0,
    };
    if s.jump == Jump::Seek || s.release {
        if *held == 0 {
            push(0, Event::AllNotesOff);
            (*down, orphans) = (0, 0);
        } else {
            // The track waits, and somebody plays already.
            orphans = *down;
        }
    }
    keys(orphans).for_each(|k| push(0, Event::off(k)));
    *down &= !orphans;
    if first {
        for (_, ev) in r.live.iter().filter(|l| l.0 == id) {
            match *ev {
                Event::NoteOn { key, velocity, .. } if velocity > 0.0 => *held |= 1 << (key & 127),
                Event::NoteOn { key, .. } | Event::NoteOff { key } => *held &= !(1 << (key & 127)),
                Event::AllNotesOff => *held = 0,
                _ => {}
            }
            push(0, *ev);
        }
    }
    if s.playing {
        let (a, b) = s.tick;
        let sounding = *down;
        let mut strike = |frame: usize, ev: Event| {
            match ev {
                Event::NoteOn { key, .. } => *down |= 1 << (key & 127),
                Event::NoteOff { key } => *down &= !(1 << (key & 127)),
                _ => {}
            }
            push(frame, ev);
        };
        if s.jump != Jump::No || moved {
            for (on, off, ev) in &score.held {
                if *on as f64 >= a {
                    break;
                }
                let goes_on = matches!(ev, Event::NoteOn { key, .. } if sounding >> (key & 127) & 1 == 1);
                if *off as f64 > a && !goes_on {
                    strike(0, *ev);
                }
            }
        }
        let first = score.events.partition_point(|e| (e.0 as f64) < a);
        for (tick, ev) in &score.events[first..] {
            let at = *tick as f64;
            if at >= b {
                break;
            }
            let f = ((at - a) / (b - a) * s.n as f64) as usize;
            strike(f.min(s.n - 1), *ev);
        }
    }
    start..t.events.len()
}

/// Of one bit each.
fn keys(bits: u128) -> impl Iterator<Item = u8> {
    (0..128).filter(move |k| bits >> k & 1 == 1)
}

/// Keys the song holds down at `tick`, one bit each.
fn held_at(score: &TrackScore, tick: f64) -> u128 {
    let begun = score.held.iter().take_while(|h| (h.0 as f64) < tick);
    begun.filter(|h| h.1 as f64 > tick).fold(0, |keys, h| match h.2 {
        Event::NoteOn { key, .. } => keys | 1 << (key & 127),
        _ => keys,
    })
}

fn play_region(g: &Region, s: &Slice, out: &mut Stereo, sr: f32) {
    let sr = sr as f64;
    let end = s.seconds + s.n as f64 / sr;
    if g.end <= s.seconds || g.start >= end {
        return;
    }
    let len = g.sample.len() as f64;
    let (l, r) = (g.sample.left(), g.sample.right());
    let rd = |c: &[f32], pos: f64| {
        let k = pos as isize;
        let at = |j: isize| c.get((k + j).max(0) as usize).copied().unwrap_or(0.0);
        hermite(at(-1), at(0), at(1), at(2), (pos - k as f64) as f32)
    };
    for i in 0..s.n {
        let t = s.seconds + i as f64 / sr;
        if t < g.start || t >= g.end {
            continue;
        }
        let into = g.offset + (t - g.start) * g.rate;
        let mut pos = into * g.sample.sample_rate as f64;
        if g.reverse {
            pos = len - 1.0 - pos;
        }
        if pos < 0.0 || pos >= len {
            continue;
        }
        let fade = crate::model::fade_at((t - g.start) / g.fade_in, (g.end - t) / g.fade_out, g.round);
        let k = g.gain * fade;
        out[0][s.at + i] += k * rd(l, pos);
        out[1][s.at + i] += k * rd(r, pos);
    }
}

fn automate(t: &mut TrackRt, score: &TrackScore, s: &Slice, r: &Round) {
    for c in &score.lanes {
        match c.dest {
            Dest::Param { device, slot } => {
                if let Some(d) = t.slots.iter_mut().find(|d| d.id == device) {
                    let tick = r.heard(s, t.wait, d.late);
                    if let Some(e) = d.engine.as_mut() {
                        e.automate(slot, c.at(tick));
                    }
                }
            }
            // Goes in where the notes do.
            Dest::Hand(hand) => {
                let x = c.at(s.tick.1);
                t.slots.iter_mut().filter_map(|d| d.engine.as_mut()).for_each(|e| e.automate_hand(hand, x));
            }
            _ => {}
        }
    }
}

fn run_slot<'t>(
    t: &mut TrackRt,
    i: usize,
    other: &dyn Fn(usize) -> &'t TrackRt,
    clock: &Clock,
    s: &Slice,
    events: std::ops::Range<usize>,
    sr: f32,
) {
    let instrument = i == 0 && t.has_instrument;
    let slot = &mut t.slots[i];
    let Some(engine) = slot.engine.as_mut() else { return };
    let goal = if slot.bypass { 0.0 } else { 1.0 };
    if slot.broken && engine.idle() {
        engine.reset();
        slot.broken = false;
    }
    if slot.broken || (slot.wet == goal && goal == 0.0) {
        // Edits keep coming.
        engine.idle();
        slot.slept = true;
        return;
    }
    if std::mem::take(&mut slot.slept) {
        // It missed the ends of its notes, and its echoes are long over.
        engine.reset();
    }
    let w = s.at..s.at + s.n;
    let [tl, tr] = &mut t.tmp;
    let mut outs = [&mut tl[w.clone()], &mut tr[w.clone()]];
    let evs = if instrument { &t.events[events] } else { &[] };
    #[cfg(test)]
    let sabotaged = std::mem::take(&mut slot.sabotaged);
    let side = slot.side.as_ref().map(|s| if s.delay.len() > 0 { &s.late } else { &other(s.job).pre });
    // Everybody waits for this job. If it never ended because of a mistake
    // in one part, the whole program would stand still.
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        #[cfg(test)]
        assert!(!sabotaged, "a test wants this");
        match side {
            Some(o) if !instrument => {
                let ins = [&t.cur[0][w.clone()], &t.cur[1][w.clone()], &o[0][w.clone()], &o[1][w.clone()]];
                engine.process(clock, &ins, evs, &mut outs);
            }
            _ if instrument => engine.process(clock, &[], evs, &mut outs),
            _ => engine.process(clock, &[&t.cur[0][w.clone()], &t.cur[1][w.clone()]], evs, &mut outs),
        }
    }));
    if run.is_err() {
        slot.broken = true;
        t.shared.crashed.store(slot.id, Ordering::Release);
        return;
    }
    // Bypass crossfades over about 5 ms.
    let step = (goal - slot.wet).clamp(-1.0, 1.0) / (0.005 * sr);
    let mut wet = slot.wet;
    for k in w {
        if wet != goal {
            wet = if (goal - wet).abs() <= step.abs() || step == 0.0 { goal } else { wet + step };
        }
        for c in 0..2 {
            let dry = t.cur[c][k];
            t.cur[c][k] = if instrument { dry + t.tmp[c][k] * wet } else { dry + (t.tmp[c][k] - dry) * wet };
        }
    }
    slot.wet = if (goal - wet).abs() < 0.01 { goal } else { wet };
}

/// Fader, pan, width, sends and meters.
fn strip(t: &mut TrackRt, score: &TrackScore, r: &Round) {
    let sh = &*t.shared;
    let lane = |d: Dest| score.lanes.iter().find(|c| c.dest == d);
    let (gain_lane, pan_lane) = (lane(Dest::Gain), lane(Dest::Pan));
    let audible = sh.audible.load(Ordering::Relaxed);
    let shut = sh.shut.load(Ordering::Relaxed);
    let mut peak = [0.0f32; 2];
    for s in r.slices(t.wait) {
        let w = s.at..s.at + s.n;
        if s.before && r.alone {
            for x in t.pre.iter_mut().chain(&mut t.out).chain(t.send_out.iter_mut().flatten()) {
                x[w.clone()].fill(0.0);
            }
            continue;
        }
        let tick = r.heard(&s, t.wait, t.late);
        let gain = gain_lane.map_or_else(|| load(&sh.gain), |c| fader(c.at(tick)));
        let pan = pan_lane.map_or_else(|| load(&sh.pan), |c| c.at(tick));
        store(&sh.gain_now, gain);
        store(&sh.pan_now, pan);
        let g = if audible { gain } else { 0.0 };
        // Equal power, unity in the centre.
        let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        let goal = [g * a.cos() * std::f32::consts::SQRT_2, g * a.sin() * std::f32::consts::SQRT_2, load(&sh.width)];
        let step = ramp(&mut t.now, goal, s.n, r.sr);
        let from = t.now;
        for (i, k) in w.clone().enumerate() {
            let (l, rr) = (t.cur[0][k], t.cur[1][k]);
            t.pre[0][k] = l;
            t.pre[1][k] = rr;
            let i = i as f32;
            let width = from[2] + step[2] * i;
            let (m, d) = ((l + rr) * 0.5, (l - rr) * 0.5 * width);
            let (ol, or) = ((m + d) * (from[0] + step[0] * i), (m - d) * (from[1] + step[1] * i));
            t.out[0][k] = ol;
            t.out[1][k] = or;
        }
        for (now, st) in t.now.iter_mut().zip(step) {
            *now += st * s.n as f32;
        }
        for (j, pre) in t.sends.iter().enumerate() {
            let level = lane(Dest::Send(j)).map_or_else(|| load(&sh.sends[j]), |c| fader(c.at(tick)));
            // Post-fader sends follow the fader because they tap `out`;
            // muted tracks don't send at all.
            let goal = if audible && shut >> j & 1 == 0 { level } else { 0.0 };
            let step = ramp(std::slice::from_mut(&mut t.send_now[j]), [goal], s.n, r.sr)[0];
            let base = t.send_now[j];
            for c in 0..2 {
                let src = if *pre { &t.pre[c] } else { &t.out[c] };
                for (i, k) in w.clone().enumerate() {
                    t.send_out[j][c][k] = src[k] * (base + step * i as f32);
                }
            }
            t.send_now[j] += step * s.n as f32;
        }
        let goal = if shut & MAIN == 0 { 1.0 } else { 0.0 };
        let step = ramp(std::slice::from_mut(&mut t.open), [goal], s.n, r.sr)[0];
        for (c, peak) in peak.iter_mut().enumerate() {
            let out = &mut t.out[c][w.clone()];
            if t.open != 1.0 || step != 0.0 {
                out.iter_mut().enumerate().for_each(|(i, x)| *x *= t.open + step * i as f32);
            }
            *peak = out.iter().fold(*peak, |m, x| m.max(x.abs()));
        }
        t.open += step * s.n as f32;
    }
    let k = 1.0 - (-(r.frames as f32) / (0.12 * r.sr)).exp();
    for (c, peak) in peak.iter().enumerate() {
        let ms = t.out[c][..r.frames].iter().map(|x| x * x).sum::<f32>() / r.frames.max(1) as f32;
        t.rms[c] += (if ms.is_finite() { ms } else { 0.0 } - t.rms[c]) * k;
        store(&sh.rms[c], t.rms[c].sqrt());
        sh.peak[c].fetch_max(peak.to_bits(), Ordering::Relaxed); // ordered like the floats, since ≥ 0
    }
    sh.past.put(r.number, [peak[0], peak[1], load(&sh.rms[0]), load(&sh.rms[1]), load(&sh.gain_now), load(&sh.pan_now)]);
    t.slots.iter().filter_map(|d| d.engine.as_ref()).for_each(|e| e.remember(r.number));
}

fn fader(db: f32) -> f32 {
    if db <= -60.0 { 0.0 } else { db_to_gain(db) }
}

/// Per-sample steps that move `now` most of the way to `goal`; snaps on the
/// first block.
fn ramp<const N: usize>(now: &mut [f32], goal: [f32; N], n: usize, sr: f32) -> [f32; N] {
    let k = 1.0 - (-(n as f32) / (0.008 * sr)).exp();
    std::array::from_fn(|i| {
        if now[i].is_nan() || (goal[i] - now[i]).abs() < 1e-6 {
            now[i] = goal[i];
        }
        (goal[i] - now[i]) * k / n as f32
    })
}

/// The realtime end of a [`crate::Studio`].
pub struct AudioSide {
    link: Arc<Link>,
    pool: Pool,
    rig: Box<Rig>,
    score: Box<Score>,
    sr: f32,
    playing: bool,
    jump: Jump,
    release: bool,
    /// See [`Round`].
    hush: bool,
    edited: bool,
    retuned: bool,
    again: bool,
    alone: bool,
    /// (when this buffer is being made, when it will be heard), in seconds.
    clock: Option<(f64, f64)>,
    /// Where playback began or was moved to; NaN once the loop started over.
    began: f64,
    /// Frames of count-in still to come before the song starts.
    count: usize,
    /// Playback began with a count-in: what was played long before the start
    /// was for practice.
    counted: bool,
    /// Ticks by which each key was struck before the start. It is recorded at
    /// the start, and as long as it was.
    ahead: [f64; 128],
    seconds: f64,
    tick: f64,
    /// Beat clock that also runs while stopped.
    free_beat: f64,
    looping: Option<(f64, f64)>,
    click: bool,
    record: bool,
    focus: u64,
    course: Course,
    live: Vec<(u64, Event)>,
    /// (samples since the click started, frequency)
    tick_sound: Option<(usize, f32)>,
    /// Clicks for frames before this one belong to another playback.
    clicks: u64,
    /// Auditioned sample and how far it has played, in its own frames.
    audition: Option<(Arc<Sample>, f64)>,
    stopwatch: Option<fn() -> u64>,
    /// See [`AudioSide::revise`].
    revises: bool,
    /// [`Link::touched`] when it was last looked at.
    seen: u32,
    /// Frames made since anybody played or changed something.
    calm: usize,
    listener: Listener,
}

impl AudioSide {
    pub(crate) fn new(link: Arc<Link>, rig: Box<Rig>, score: Box<Score>, sr: f32, helpers: usize) -> Self {
        Self {
            link,
            pool: Pool::new(helpers),
            rig,
            score,
            sr,
            playing: false,
            jump: Jump::No,
            release: false,
            hush: false,
            edited: false,
            retuned: false,
            again: false,
            alone: true,
            clock: None,
            began: 0.0,
            count: 0,
            counted: false,
            ahead: [0.0; 128],
            seconds: 0.0,
            tick: 0.0,
            free_beat: 0.0,
            looping: None,
            click: false,
            record: false,
            focus: 0,
            course: Course::new(sr),
            live: Vec::with_capacity(1024),
            tick_sound: None,
            clicks: 0,
            audition: None,
            stopwatch: if helpers > 0 { Some(nanos) } else { None },
            revises: false,
            seen: 0,
            calm: 0,
            listener: Listener::new(),
        }
    }

    /// For players that work ahead, before each buffer: something may have
    /// changed that should be heard sooner than after the `spare` frames that
    /// were made last. Then the song goes back to where it was before them,
    /// and the player has to throw away as many frames as this returns.
    ///
    /// Devices can't go back; their echoes stay as they are. So notes that
    /// are held begin anew, as when a loop starts over.
    pub fn revise(&mut self, spare: usize) -> usize {
        self.revises = true;
        let touched = self.link.touched.load(Ordering::Acquire);
        if std::mem::replace(&mut self.seen, touched) == touched {
            return 0;
        }
        self.calm = 0;
        if !self.playing || self.count > 0 {
            return 0;
        }
        let Some((frames, Moment { place, head, focus })) = self.link.trail.back(spare) else { return 0 };
        (self.tick, self.seconds) = (place.tick, place.seconds);
        self.again = true;
        self.jump = self.course.back(frames);
        self.tick_sound = self.tick_sound.and_then(|(k, hz)| Some((k.checked_sub(frames)?, hz)));
        self.link.master.head.store(head, Ordering::Release);
        self.link.focus.head.store(focus, Ordering::Release);
        frames
    }

    /// Seconds since anybody played along or changed something, if the song
    /// plays by itself.
    pub fn calm(&self) -> Option<f32> {
        // Whoever sings along must hear it at once.
        let sung = self.link.ear.track.load(Ordering::Relaxed) != 0;
        let alone = self.playing && !self.record && self.count == 0 && self.audition.is_none() && !sung;
        alone.then(|| self.calm as f32 / self.sr)
    }

    fn poll(&mut self) {
        if self.revises && self.link.touched.load(Ordering::Acquire) != self.seen {
            // They are for another place, to which `revise` goes first.
            return;
        }
        while let Some(cmd) = self.link.cmds.pop() {
            match cmd {
                Cmd::Rig(mut next) => {
                    next.adopt(&mut self.rig);
                    next.bind(&self.score);
                    self.discard(|s| Trash::Rig(std::mem::replace(&mut s.rig, next)));
                }
                Cmd::Score(next) => {
                    if next.tempo != self.score.tempo {
                        if !self.began.is_nan() {
                            self.began = next.tempo.seconds(self.score.tempo.tick(self.began));
                        }
                        self.course.retune(&next.tempo, self.tick, MOST_WAIT);
                        self.retuned = true;
                    }
                    self.seconds = next.tempo.seconds(self.tick);
                    self.rig.bind(&next);
                    self.edited = true;
                    self.discard(|s| Trash::Score(std::mem::replace(&mut s.score, next)));
                }
                Cmd::Play(count) => {
                    if !self.playing {
                        self.jump = Jump::Seek;
                        self.hush = true;
                        self.clicks = self.course.end();
                        self.began = self.seconds;
                        self.count = (count * self.frames_per_tick()).round().max(0.0) as usize;
                        self.counted = self.count > 0;
                        self.link.trail.clear();
                    }
                    self.playing = true;
                }
                Cmd::Stop => {
                    self.count = 0;
                    self.release |= self.playing;
                    self.hush |= self.playing;
                    self.free_beat = self.tick / PPQ as f64;
                    self.playing = false;
                    self.tick_sound = None;
                }
                Cmd::Seek(t) => {
                    self.tick = t;
                    self.seconds = self.score.tempo.seconds(t);
                    self.jump = Jump::Seek;
                    self.hush = true;
                    self.began = self.seconds;
                }
                Cmd::Loop(l) => self.looping = l.filter(|l| l.1 - l.0 > 1.0),
                Cmd::Click(on) => self.click = on,
                Cmd::Record(on) => self.record = on,
                Cmd::Focus(t) => self.focus = t,
                Cmd::Live(track, ev) => {
                    if self.record && self.playing && let Some(tick) = self.recorded_tick(ev) {
                        let _ = self.link.recorded.push((track, tick, ev));
                    }
                    self.play(track, ev);
                }
                Cmd::Strike(track, ev) => self.play(track, ev),
                Cmd::Audition(s) => {
                    self.end_audition();
                    self.audition = s.map(|s| (s, 0.0));
                }
                Cmd::Reset => {
                    for e in self.rig.iter_mut().flat_map(|t| &mut t.slots).filter_map(|s| s.engine.as_mut()) {
                        e.reset();
                    }
                }
            }
        }
    }

    fn play(&mut self, track: u64, ev: Event) {
        self.calm = 0;
        self.alone = false;
        if self.live.len() < self.live.capacity() {
            self.live.push((track, ev));
        }
    }

    /// Frames that a tick takes at the tempo of this place.
    fn frames_per_tick(&self) -> f64 {
        60.0 / (self.score.tempo.bpm_at(self.tick) * PPQ as f64) * self.sr as f64
    }

    /// The song position the player hears while this buffer is being made,
    /// and how many ticks are left until the song starts for them.
    fn heard_tick(&mut self) -> (f64, f64) {
        let late = self.rig.delay() as f64 / self.sr as f64 + self.clock.map_or(0.0, |(now, heard)| heard - now);
        let tempo = &self.score.tempo;
        let at = self.seconds - late.max(0.0) - self.count as f64 / self.sr as f64;
        match self.looping {
            // Still the end of the round before.
            Some((a, b)) if self.began.is_nan() && at < tempo.seconds(a) => {
                (tempo.tick(tempo.seconds(b) - (tempo.seconds(a) - at)).max(a), 0.0)
            }
            _ if at < self.began => {
                let start = tempo.tick(self.began);
                (start, (self.began - at) * tempo.bpm_at(start) * PPQ as f64 / 60.0)
            }
            _ => (tempo.tick(at), 0.0),
        }
    }

    /// Where to record what is played live now. What is struck a little
    /// before the start belongs to the first beat; `None` for what comes
    /// earlier in a count-in.
    fn recorded_tick(&mut self, ev: Event) -> Option<f64> {
        let (tick, left) = self.heard_tick();
        let wanted = !self.counted || left <= EARLY * PPQ as f64;
        match ev {
            Event::NoteOn { key, velocity, .. } if velocity > 0.0 => {
                self.ahead[key as usize & 127] = left;
                wanted.then_some(tick)
            }
            Event::NoteOn { key, .. } | Event::NoteOff { key } => {
                let ahead = std::mem::take(&mut self.ahead[key as usize & 127]);
                Some(tick + (ahead - left).max(0.0))
            }
            _ => wanted.then_some(tick),
        }
    }

    /// Tell when the next buffer is made and when it will be heard, in
    /// seconds on one clock. Recording needs both to put things in time.
    pub fn set_clock(&mut self, now: f64, heard: f64) {
        self.clock = Some((now, heard));
    }

    fn end_audition(&mut self) {
        if let Some((s, _)) = self.audition.take() {
            self.discard(|_| Trash::Sample(s));
        }
    }

    fn play_audition(&mut self, left: &mut [f32], right: &mut [f32]) {
        let Some((s, pos)) = &mut self.audition else { return };
        let step = s.sample_rate as f64 / self.sr as f64;
        let len = s.len();
        for (l, r) in left.iter_mut().zip(right) {
            let k = *pos as usize;
            if k + 1 >= len {
                self.end_audition();
                return;
            }
            let t = (*pos - k as f64) as f32;
            let at = |c: &[f32]| (c[k] + (c[k + 1] - c[k]) * t) * 0.7;
            *l += at(s.left());
            *r += at(s.right());
            *pos += step;
        }
    }

    fn discard(&mut self, take: impl FnOnce(&mut Self) -> Trash) {
        let old = take(self);
        if let Err(old) = self.link.trash.push(old) {
            // The host isn't collecting: leak rather than free here.
            std::mem::forget(old);
        }
    }

    /// Work out where the song is throughout the next `frames` frames.
    fn plan(&mut self, frames: usize) {
        let sr = self.sr as f64;
        let mut at = 0;
        while at < frames {
            let mut n = (frames - at).min(BLOCK);
            let bpm = self.score.tempo.bpm_at(self.tick);
            let release = std::mem::take(&mut self.release);
            if !self.playing || self.count > 0 {
                let mut beats = None;
                let mut jump = Jump::No;
                if self.playing {
                    n = n.min(self.count);
                    let each = self.frames_per_tick().recip();
                    beats = Some((self.tick - self.count as f64 * each, self.tick - (self.count - n) as f64 * each));
                    self.count -= n;
                    // Quiet before the count; keys held by its end stay down.
                    jump = std::mem::replace(&mut self.jump, Jump::Loop);
                }
                self.course.push(Slice {
                    n,
                    playing: false,
                    tick: (self.tick, self.tick),
                    seconds: self.seconds,
                    beat: self.free_beat,
                    bpm: bpm as f32,
                    jump: if jump == Jump::Loop { Jump::No } else { jump },
                    release,
                    beats,
                    ..Default::default()
                });
                self.free_beat += n as f64 * bpm / 60.0 / sr;
                at += n;
                continue;
            }
            let mut wrap = None;
            if let Some((a, b)) = self.looping {
                let end = self.score.tempo.seconds(b);
                if self.seconds < end && end - self.score.tempo.seconds(a) >= SHORTEST_LOOP {
                    let left = ((end - self.seconds) * sr).ceil().max(1.0) as usize;
                    if left <= n {
                        n = left;
                        wrap = Some((self.score.tempo.seconds(a), end));
                    }
                }
            }
            let next = self.seconds + n as f64 / sr;
            let mut end_tick = self.score.tempo.tick(next);
            if let (Some(_), Some((_, b))) = (wrap, self.looping) {
                end_tick = end_tick.min(b); // nothing past the loop end sounds
            }
            self.course.push(Slice {
                n,
                playing: true,
                tick: (self.tick, end_tick),
                seconds: self.seconds,
                beat: self.tick / PPQ as f64,
                bpm: bpm as f32,
                jump: std::mem::take(&mut self.jump),
                release,
                beats: Some((self.tick, end_tick)),
                ..Default::default()
            });
            match wrap {
                Some((start, end)) => {
                    self.seconds = start + (next - end);
                    self.tick = self.looping.map_or(0.0, |l| l.0);
                    self.seconds = self.seconds.max(start);
                    self.jump = Jump::Loop;
                    self.began = f64::NAN;
                }
                None => {
                    self.seconds = next;
                    self.tick = end_tick;
                }
            }
            at += n;
        }
    }

    /// Render into two equally long channels.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let started = nanos();
        let _flush = Flush::on();
        for (l, r) in left.chunks_mut(MAX_FRAMES).zip(right.chunks_mut(MAX_FRAMES)) {
            self.chunk(l, r);
        }
        let budget = left.len() as f32 / self.sr;
        if budget > 0.0 {
            let used = (nanos() - started) as f32 * 1e-9 / budget;
            // A peak that rises within a few buffers and takes its time to
            // fall, at the same pace however long the buffers are.
            let was = load(&self.link.load);
            let seconds = if used > was { 0.03 } else { 0.4 };
            store(&self.link.load, was + (used - was) * (1.0 - (-budget / seconds).exp()));
        }
    }

    fn chunk(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.poll();
        let frames = left.len();
        let place = Place { tick: self.tick, seconds: self.seconds };
        let heard = self.clock.filter(|_| self.playing && self.count == 0).map(|c| c.1);
        let number = self.link.trail.next();
        if self.playing && let Some((now, heard)) = &mut self.clock {
            let late = self.rig.delay() as f64 / self.sr as f64;
            let count = self.count as f64 / self.sr as f64;
            self.link.heard_from.store((*heard + late + count - self.seconds).to_bits(), Ordering::Relaxed);
            let on = frames as f64 / self.sr as f64;
            (*now, *heard) = (*now + on, *heard + on);
        }
        let start = self.course.end();
        self.plan(frames);
        self.rig.schedule();
        let ear = self.listener.listen(&self.link.ear, frames, self.sr);
        self.alone &= ear.is_none();
        let round = Round {
            rig: &self.rig,
            score: &self.score,
            course: &self.course,
            start,
            live: &self.live,
            frames,
            hush: std::mem::take(&mut self.hush),
            edited: std::mem::take(&mut self.edited),
            retuned: std::mem::take(&mut self.retuned),
            again: std::mem::take(&mut self.again),
            alone: self.alone,
            sr: self.sr,
            stopwatch: self.stopwatch,
            number,
            ear: ear.map(|t| (t, &self.listener.out)),
        };
        self.pool.run(&round);
        self.live.clear();
        if let Some(t) = ear.and_then(|id| self.rig.iter_mut().find(|t| t.id == id)) {
            self.listener.guard(&self.link.ear, [&t.out[0], &t.out[1]], frames, self.sr);
        }

        let heads = [&self.link.master, &self.link.focus].map(|t| t.head.load(Ordering::Relaxed));
        let focus = self.focus;
        if let Some(t) = self.rig.iter_mut().find(|t| t.id == focus) {
            self.link.focus.write(&t.out[0][..frames], &t.out[1][..frames]);
        }
        if let Some(m) = self.rig.tracks.last_mut().map(|t| t.get_mut()) {
            for (dst, src) in [(&mut *left, &m.out[0]), (&mut *right, &m.out[1])] {
                for (d, s) in dst.iter_mut().zip(src) {
                    // Not a number passes through `clamp`, and into the speakers.
                    *d = if s.is_nan() { 0.0 } else { s.clamp(-1.0, 1.0) };
                }
            }
        } else {
            left.fill(0.0);
            right.fill(0.0);
        }
        self.play_audition(left, right);
        self.link.master.write(left, right);
        if self.click || self.counted {
            self.metronome(start, left, right);
        }
        store(&self.link.counting, (self.count as f64 / self.frames_per_tick()) as f32);
        self.link.position.store(self.tick.to_bits(), Ordering::Relaxed);
        if let Some(heard) = heard {
            self.link.trail.put(heard, frames, Moment { place, head: heads[0], focus: heads[1] });
        }
        self.calm = self.calm.saturating_add(frames);
        // After the rest: who sees it playing sees what belongs to it.
        self.link.playing.store(self.playing, Ordering::Release);
    }

    /// With what is heard: the mix is late, and so are the clicks.
    fn metronome(&mut self, start: u64, left: &mut [f32], right: &mut [f32]) {
        let (bar, beat) = (self.score.bar.max(1.0), self.score.beat.max(1.0));
        let late = self.rig.delay() as u64;
        for s in self.course.view(start - late, left.len()) {
            // A count-in is there to be heard, whatever comes after it.
            let beats = s.beats.filter(|_| (self.click || !s.playing) && self.playing && s.from >= self.clicks);
            for i in 0..s.n {
                if let Some((from, to)) = beats {
                    let t = from + (to - from) * i as f64 / s.n as f64;
                    let step = (to - from) / s.n as f64;
                    let into = t.rem_euclid(bar);
                    // Rounding could find the same beat in two frames.
                    let just = self.tick_sound.is_some_and(|(k, _)| k < 8);
                    if into.rem_euclid(beat) < step && !just {
                        self.tick_sound = Some((0, if into < step { 1760.0 } else { 1174.7 }));
                    }
                }
                if let Some((k, hz)) = &mut self.tick_sound {
                    let t = *k as f32 / self.sr;
                    let x = 0.35 * (-t * 70.0).exp() * innards_dsp::math::sin2pi(*hz * t);
                    left[s.at + i] += x;
                    right[s.at + i] += x;
                    *k += 1;
                    if t > 0.1 {
                        self.tick_sound = None;
                    }
                }
            }
        }
    }

    /// Post-fader output of a track for the last `process` of at most
    /// [`MAX_FRAMES`] frames. For stems and tests.
    pub fn track_output(&mut self, id: u64) -> Option<[&[f32]; 2]> {
        self.rig.iter_mut().find(|t| t.id == id).map(|t| [&t.out[0][..], &t.out[1][..]])
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    /// Let a device panic in the next buffer.
    #[cfg(test)]
    pub(crate) fn sabotage(&mut self, device: u64) {
        let slot = self.rig.iter_mut().flat_map(|t| &mut t.slots).find(|s| s.id == device);
        slot.expect("a device").sabotaged = true;
    }

    /// The sound goes to a sound card, so helpers have deadlines to meet.
    pub fn go_live(&mut self) {
        // Starts the clock here rather than in the first buffer.
        nanos();
        self.pool.go_live();
    }

    /// For profiling tools: the order in which tracks are handed out, as
    /// positions in the list of [`Self::jobs`].
    pub fn order(&self) -> &[usize] {
        &self.rig.order
    }

    /// For profiling tools: every device's engine with (track id, device id).
    pub fn engines(&mut self) -> impl Iterator<Item = (u64, u64, &mut Engine)> {
        self.poll();
        self.rig.iter_mut().flat_map(|t| {
            let id = t.id;
            t.slots.iter_mut().filter_map(move |s| Some((id, s.id, &mut **s.engine.as_mut()?)))
        })
    }

    /// For profiling tools: measure from now on what every track costs.
    /// Only meaningful without helper threads.
    pub fn profile(&mut self, clock: fn() -> u64) {
        self.stopwatch = Some(clock);
    }
    /// Track, the tracks it waits for (as positions in this list) and what
    /// it cost in the last buffer.
    pub fn jobs(&mut self) -> impl Iterator<Item = (u64, &[usize], u64)> {
        let Rig { tracks, deps, .. } = &mut *self.rig;
        tracks.iter_mut().zip(deps).map(|(t, d)| {
            let t = t.get_mut();
            (t.id, &d[..], t.cost)
        })
    }
}
