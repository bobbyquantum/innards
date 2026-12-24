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

use crate::ear::{Ear, Listener};
use crate::model::PPQ;
use crate::pool::{Flush, Jobs, Pool};
use crate::score::{Dest, Region, Score, TrackScore};
use crate::trail::{Moment, Past, Place, Trail};

/// Largest buffer processed at once; bigger callbacks are split.
pub const MAX_FRAMES: usize = 2048;
pub(crate) const MAX_SENDS: usize = 16;
const MAX_EVENTS: usize = 4096;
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
    /// Samples by which the mix is late to keep all tracks in time.
    pub mix_delay: AtomicU32,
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
            mix_delay: AtomicU32::new(0),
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

type Stereo = [Vec<f32>; 2];

fn stereo() -> Stereo {
    [vec![0.0; MAX_FRAMES], vec![0.0; MAX_FRAMES]]
}

pub(crate) struct Slot {
    pub id: u64,
    /// `None` means: take the running engine from the previous rig.
    pub engine: Option<Box<Engine>>,
    pub bypass: bool,
    /// Samples between the song and what is heard after this device.
    pub late: usize,
    /// Job index of the side-chain source.
    pub side: Option<usize>,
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
    pub fn new(id: u64, engine: Option<Box<Engine>>, bypass: bool, late: usize, side: Option<usize>) -> Self {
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
    /// Send index on the source track, or its main output.
    pub send: Option<usize>,
    /// Latency compensation.
    ring: Stereo,
    at: usize,
    /// 1 = not delayed, since somebody sings or plays into it right now and
    /// wants to hear it at once; glides.
    direct: f32,
}

impl Source {
    pub fn new(job: usize, send: Option<usize>, delay: usize) -> Self {
        Self { job, send, ring: [vec![0.0; delay], vec![0.0; delay]], at: 0, direct: 0.0 }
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
            score: usize::MAX,
            cur: stereo(),
            tmp: stereo(),
            pre: stereo(),
            out: stereo(),
            send_out: sends.iter().map(|_| stereo()).collect(),
            events: Vec::with_capacity(MAX_EVENTS),
            down: 0,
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
                t.down = o.down;
                t.usual = o.usual;
                for (n, v) in t.send_now.iter_mut().zip(&o.send_now) {
                    *n = *v;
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

    fn bind(&mut self, score: &Score) {
        for t in self.iter_mut() {
            t.score = score.tracks.iter().position(|s| s.id == t.id).unwrap_or(usize::MAX);
            for e in t.slots.iter_mut().filter_map(|s| s.engine.as_mut()) {
                e.clear_automation();
            }
        }
    }
}

/// The clock that costs are measured with by default.
fn nanos() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_nanos() as u64
}

/// A stretch of the buffer with uniform transport state.
#[derive(Clone, Copy, Debug)]
struct Slice {
    at: usize,
    n: usize,
    playing: bool,
    /// Song position at the start and end.
    tick: (f64, f64),
    seconds: f64,
    beat: f64,
    bpm: f32,
    jump: Jump,
    /// Where the metronome is, from and to: with the song, or ahead of it
    /// while counting in.
    beats: Option<(f64, f64)>,
}

impl Slice {
    /// Where the song was when what now comes out `late` samples behind it
    /// was played: automation belongs to what is heard.
    fn heard(&self, late: usize, sr: f32) -> f64 {
        let back = if self.playing { late as f64 / sr as f64 * self.bpm as f64 / 60.0 * PPQ as f64 } else { 0.0 };
        self.tick.1 - back
    }
}

/// How the song got to where a slice starts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Jump {
    /// It went on.
    #[default]
    No,
    /// The loop started over, or the song begins after a count-in: end the
    /// song's notes, not the player's.
    Loop,
    /// Playback starts here or was moved here: end all notes.
    Seek,
}

/// One buffer's worth of work.
struct Round<'a> {
    rig: &'a Rig,
    score: &'a Score,
    slices: &'a [Slice],
    live: &'a [(u64, Event)],
    frames: usize,
    release: bool,
    /// The song was edited: notes may have gone from under the playhead.
    edited: bool,
    sr: f32,
    stopwatch: Option<fn() -> u64>,
    /// The number of this buffer, for the trail.
    number: u32,
    /// The track that hears the microphone, and what it hears.
    ear: Option<(u64, &'a Stereo)>,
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
        mix_delayed(s, src, &mut t.cur, r.frames, if direct { 1.0 } else { 0.0 }, 100.0 / r.sr);
    }
    if let Some((_, heard)) = r.ear.filter(|e| e.0 == t.id && !t.has_instrument) {
        for (d, x) in t.cur.iter_mut().zip(heard) {
            d[..r.frames].iter_mut().zip(x).for_each(|(d, x)| *d += x);
        }
    }

    for s in r.slices {
        let range = collect_events(t, score, r, s);
        if s.playing {
            for region in &score.regions {
                play_region(region, s, &mut t.cur, r.sr);
            }
        }
        let clock = Clock { bpm: s.bpm, beat: s.beat, playing: s.playing };
        automate(t, score, s, r.sr);
        for i in 0..t.slots.len() {
            run_slot(t, i, other, &clock, s, range.clone(), r.sr);
        }
    }
    strip(t, score, r);
}

fn mix_delayed(s: &mut Source, src: &Stereo, dst: &mut Stereo, frames: usize, direct: f32, step: f32) {
    let len = s.ring[0].len();
    let mut now = s.direct;
    for c in 0..2 {
        if len == 0 {
            for (d, x) in dst[c][..frames].iter_mut().zip(&src[c]) {
                *d += x;
            }
            continue;
        }
        let mut at = s.at;
        now = s.direct;
        for (d, x) in dst[c][..frames].iter_mut().zip(&src[c]) {
            let late = std::mem::replace(&mut s.ring[c][at], *x);
            now += (direct - now).clamp(-step, step);
            *d += late + (x - late) * now;
            at = (at + 1) % len;
        }
    }
    s.direct = now;
    if len > 0 {
        s.at = (s.at + frames) % len;
    }
}

/// Append this slice's events, with frames relative to the slice.
fn collect_events(t: &mut TrackRt, score: &TrackScore, r: &Round, s: &Slice) -> std::ops::Range<usize> {
    if s.at == 0 {
        t.events.clear();
    }
    let start = t.events.len();
    if !t.has_instrument {
        return start..start;
    }
    let id = t.id;
    let TrackRt { events, down, .. } = t;
    let mut push = |frame: usize, event: Event| {
        if events.len() < events.capacity() {
            events.push(Timed { frame: frame as u32, event });
        }
    };
    if s.jump == Jump::Seek || (s.at == 0 && r.release) {
        push(0, Event::AllNotesOff);
        *down = 0;
    }
    // Notes of the song that nothing will end any more.
    let orphans = match s.jump {
        Jump::Loop => *down,
        _ if s.at == 0 && r.edited && s.playing => *down & !held_at(score, s.tick.0),
        _ => 0,
    };
    if orphans != 0 {
        for key in (0..128).filter(|k| orphans >> k & 1 == 1) {
            push(0, Event::off(key));
        }
        *down &= !orphans;
    }
    if s.at == 0 {
        for (_, ev) in r.live.iter().filter(|l| l.0 == id) {
            push(0, *ev);
        }
    }
    if s.playing {
        let (a, b) = s.tick;
        let mut strike = |frame: usize, ev: Event| {
            match ev {
                Event::NoteOn { key, .. } => *down |= 1 << (key & 127),
                Event::NoteOff { key } => *down &= !(1 << (key & 127)),
                _ => {}
            }
            push(frame, ev);
        };
        if s.jump != Jump::No {
            for (on, off, ev) in &score.held {
                if *on as f64 >= a {
                    break;
                }
                if *off as f64 > a {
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

fn automate(t: &mut TrackRt, score: &TrackScore, s: &Slice, sr: f32) {
    for c in &score.lanes {
        match c.dest {
            Dest::Param { device, slot } => {
                if let Some(d) = t.slots.iter_mut().find(|d| d.id == device) {
                    let tick = s.heard(d.late, sr);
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
    let side = slot.side.map(other);
    // Everybody waits for this job. If it never ended because of a mistake
    // in one part, the whole program would stand still.
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        #[cfg(test)]
        assert!(!sabotaged, "a test wants this");
        match side {
            Some(o) if !instrument => {
                let ins = [&t.cur[0][w.clone()], &t.cur[1][w.clone()], &o.pre[0][w.clone()], &o.pre[1][w.clone()]];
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
    let mut peak = [0.0f32; 2];
    for s in r.slices {
        let w = s.at..s.at + s.n;
        let tick = s.heard(t.late, r.sr);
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
            peak = [peak[0].max(ol.abs()), peak[1].max(or.abs())];
        }
        for (now, st) in t.now.iter_mut().zip(step) {
            *now += st * s.n as f32;
        }
        for (j, pre) in t.sends.iter().enumerate() {
            let level = lane(Dest::Send(j)).map_or_else(|| load(&sh.sends[j]), |c| fader(c.at(tick)));
            // Post-fader sends follow the fader because they tap `out`;
            // muted tracks don't send at all.
            let goal = if audible { level } else { 0.0 };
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
    edited: bool,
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
    slices: Vec<Slice>,
    live: Vec<(u64, Event)>,
    /// (samples since the click started, frequency)
    tick_sound: Option<(usize, f32)>,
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
            edited: false,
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
            slices: Vec::with_capacity(MAX_FRAMES / BLOCK * 4 + 64),
            live: Vec::with_capacity(1024),
            tick_sound: None,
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
        self.jump = Jump::Loop;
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
                    self.seconds = next.tempo.seconds(self.tick);
                    self.rig.bind(&next);
                    self.edited = true;
                    self.discard(|s| Trash::Score(std::mem::replace(&mut s.score, next)));
                }
                Cmd::Play(count) => {
                    if !self.playing {
                        self.jump = Jump::Seek;
                        self.began = self.seconds;
                        self.count = (count * self.frames_per_tick()).round().max(0.0) as usize;
                        self.counted = self.count > 0;
                        self.link.trail.clear();
                    }
                    self.playing = true;
                }
                Cmd::Stop => {
                    self.count = 0;
                    self.release = self.playing;
                    self.free_beat = self.tick / PPQ as f64;
                    self.playing = false;
                    self.tick_sound = None;
                }
                Cmd::Seek(t) => {
                    self.tick = t;
                    self.seconds = self.score.tempo.seconds(t);
                    self.jump = Jump::Seek;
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
    fn heard_tick(&self) -> (f64, f64) {
        let late = load(&self.link.mix_delay) as f64 / self.sr as f64 + self.clock.map_or(0.0, |(now, heard)| heard - now);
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
        self.slices.clear();
        let sr = self.sr as f64;
        let mut at = 0;
        while at < frames && self.slices.len() < self.slices.capacity() {
            let mut n = (frames - at).min(BLOCK);
            let bpm = self.score.tempo.bpm_at(self.tick);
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
                self.slices.push(Slice {
                    at,
                    n,
                    playing: false,
                    tick: (self.tick, self.tick),
                    seconds: self.seconds,
                    beat: self.free_beat,
                    bpm: bpm as f32,
                    jump: if jump == Jump::Loop { Jump::No } else { jump },
                    beats,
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
            self.slices.push(Slice {
                at,
                n,
                playing: true,
                tick: (self.tick, end_tick),
                seconds: self.seconds,
                beat: self.tick / PPQ as f64,
                bpm: bpm as f32,
                jump: std::mem::take(&mut self.jump),
                beats: Some((self.tick, end_tick)),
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
            let late = load(&self.link.mix_delay) as f64 / self.sr as f64;
            let count = self.count as f64 / self.sr as f64;
            self.link.heard_from.store((*heard + late + count - self.seconds).to_bits(), Ordering::Relaxed);
            let on = frames as f64 / self.sr as f64;
            (*now, *heard) = (*now + on, *heard + on);
        }
        self.plan(frames);
        self.rig.schedule();
        let ear = self.listener.listen(&self.link.ear, frames, self.sr);
        let round = Round {
            rig: &self.rig,
            score: &self.score,
            slices: &self.slices,
            live: &self.live,
            frames,
            release: std::mem::take(&mut self.release),
            edited: std::mem::take(&mut self.edited),
            sr: self.sr,
            stopwatch: self.stopwatch,
            number,
            ear: ear.map(|t| (t, &self.listener.out)),
        };
        self.pool.run(&round);
        self.live.clear();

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
            self.metronome(left, right);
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

    fn metronome(&mut self, left: &mut [f32], right: &mut [f32]) {
        let bar = self.score.bar.max(1.0);
        let ppq = PPQ as f64;
        for s in &self.slices {
            // A count-in is there to be heard, whatever comes after it.
            let beats = s.beats.filter(|_| self.click || !s.playing);
            for i in 0..s.n {
                if let Some((from, to)) = beats {
                    let t = from + (to - from) * i as f64 / s.n as f64;
                    let step = (to - from) / s.n as f64;
                    if t.rem_euclid(ppq) < step {
                        let down = t.rem_euclid(bar) < step;
                        self.tick_sound = Some((0, if down { 1760.0 } else { 1174.7 }));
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
