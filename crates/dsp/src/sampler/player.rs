//! The sampler and the slicer: voices that play a region of a sample.

use std::sync::Arc;

use super::edit::detect_slices;
use super::read::{Loop, Reader};
use crate::kernel::{BLOCK, Config, Kernel, KernelDef, MakeCtx, Zone, port};
use crate::math::{db_to_gain, exp2};
use crate::osc::util::{Edge, bi, fin};
use crate::sample::Sample;

pub const SAMPLER: KernelDef = KernelDef {
    kind: "sampler",
    title: "Sampler",
    group: "sampler",
    doc: "Plays the zones in its config (or one sample across all keys): key and velocity ranges, layers, round robin, loops with crossfade, reverse, one-shots. Zones of a choke group cut each other within a voice; across voices the engine has to do it.",
    inputs: &[
        port("trig", 0.0, 0.0, 1.0, "starts a note"),
        port(
            "gate",
            1.0,
            0.0,
            1.0,
            "below ½ the note ends over `release`, unless it is a one-shot",
        ),
        port(
            "note",
            60.0,
            0.0,
            127.0,
            "picks the zone at the trigger, and the pitch all along",
        ),
        port(
            "velocity",
            0.8,
            0.0,
            1.0,
            "picks the layer, and loudness through `dynamics`",
        ),
        port(
            "pitch",
            0.0,
            -24.0,
            24.0,
            "semitones on top; modulate freely",
        ),
        port(
            "start",
            0.0,
            0.0,
            1.0,
            "skip into the sample, taken at the trigger",
        ),
        port(
            "release",
            0.15,
            0.0,
            5.0,
            "seconds to fade after the gate; long if an envelope follows",
        ),
        port(
            "dynamics",
            1.0,
            0.0,
            1.0,
            "0 every hit equally loud, 1 full range",
        ),
        port(
            "loop fade",
            0.02,
            0.0,
            0.5,
            "seconds of crossfade at the loop point, taken at the trigger",
        ),
    ],
    outputs: &["left", "right", "playing", "position"],
    telemetry: "for each sounding region: zone number, position in the sample (0..1), level",
    make: |c, cfg| Box::new(Sampler::new(c, cfg)),
};

pub const SLICER: KernelDef = KernelDef {
    kind: "slicer",
    title: "Slicer",
    group: "sampler",
    doc: "Plays the slices of a loop from successive keys. Uses the sample's own slice marks, or finds the hits itself. Config mode: 0 whole slice, 1 only while held, 2 repeats while held, 3 plays on into the following slices.",
    inputs: &[
        port("trig", 0.0, 0.0, 1.0, "plays a slice"),
        port("gate", 1.0, 0.0, 1.0, "held; matters in modes 1 to 3"),
        port("note", 36.0, 0.0, 127.0, "key"),
        port(
            "base",
            36.0,
            0.0,
            127.0,
            "key of the first slice; keys beyond the last start over",
        ),
        port(
            "shift",
            0.0,
            -32.0,
            32.0,
            "added to the slice number: sequence or randomise it",
        ),
        port("velocity", 0.8, 0.0, 1.0, "loudness, through `dynamics`"),
        port(
            "pitch",
            0.0,
            -24.0,
            24.0,
            "semitones, like a turntable: speed changes too",
        ),
        port("start", 0.0, 0.0, 1.0, "skip into the slice"),
        port("release", 0.01, 0.0, 2.0, "seconds to fade after the gate"),
        port(
            "dynamics",
            1.0,
            0.0,
            1.0,
            "0 every hit equally loud, 1 full range",
        ),
    ],
    outputs: &["left", "right", "playing", "position", "slice"],
    telemetry: "for each sounding region: slice number, position in the sample (0..1), level",
    make: |c, cfg| Box::new(Slicer::new(c, cfg)),
};

/// A zone resolved to frames, in its direction of play.
struct Region {
    s: Arc<Sample>,
    zone: Zone,
    /// Octaves of speed at note 0.
    base: f32,
    gain: [f32; 2],
    from: f64,
    to: f64,
    /// Loop, and the frames before it that a crossfade can use.
    looped: Option<(f64, f64, f64)>,
    /// Loudest strength it plays at.
    vel_hi: f32,
}

impl Region {
    fn new(s: &Arc<Sample>, zone: Zone, sr: f32) -> Option<Self> {
        let n = s.len() as f64;
        if s.is_empty() || s.sample_rate.is_nan() || s.sample_rate <= 0.0 {
            return None;
        }
        let (a, b) = (
            fin(zone.start, 0.0, 1.0) as f64 * n,
            fin(zone.end, 0.0, 1.0) as f64 * n,
        );
        let (a, b) = (a.min(b), a.max(b));
        let flip = |v: f64| if zone.reverse { n - v } else { v };
        let (from, to) = (flip(a).min(flip(b)), flip(a).max(flip(b)));
        if to - from < 1.0 {
            return None;
        }
        let looped = (zone.looped && !zone.one_shot).then(|| {
            let (x, y) = s.loop_points.map_or((a, b), |(x, y)| (x as f64, y as f64));
            let (x, y) = (flip(x).min(flip(y)).max(from), flip(x).max(flip(y)).min(to));
            if y - x < 2.0 {
                (from, to, 0.0)
            } else {
                (x, y, x - from)
            }
        });
        let pan = bi(zone.pan, 1.0);
        let g = db_to_gain(bi(zone.gain_db, 60.0));
        // Balance, not pan: a centred zone keeps its level.
        let gain = [g * (1.0 - pan.max(0.0)), g * (1.0 + pan.min(0.0))];
        Some(Self {
            base: (s.sample_rate / sr).log2()
                + (bi(zone.tune, 120.0) - bi(zone.root, 240.0)) / 12.0,
            s: s.clone(),
            vel_hi: zone.vel_hi + SAME,
            zone,
            gain,
            from,
            to,
            looped,
        })
    }

    fn matches(&self, note: f32, vel: f32) -> bool {
        let z = &self.zone;
        let key = note.round();
        key >= z.lo as f32 && key <= z.hi as f32 && vel >= z.vel_lo - SAME && vel <= self.vel_hi
    }
}

/// Strengths this close are the same.
const SAME: f32 = 1e-4;
/// Layers this close touch: editors leave a thousandth between them.
const TOUCH: f32 = 0.0015;

/// Let layers that touch meet: a strength between them belongs to the softer
/// one, or it would be silent.
fn meet(regions: &mut [Region]) {
    let mut starts: Vec<f32> = regions.iter().map(|r| r.zone.vel_lo).filter(|v| v.is_finite()).collect();
    starts.sort_by(f32::total_cmp);
    for r in regions {
        let hi = r.zone.vel_hi;
        let next = starts.get(starts.partition_point(|v| *v <= hi)).filter(|v| **v - hi < TOUCH);
        if let Some(next) = next {
            r.vel_hi = r.vel_hi.max((next - SAME).next_down());
        }
    }
}

#[derive(Clone, Copy)]
struct Player {
    region: usize,
    /// 0 for a free slot.
    born: u64,
    pos: f64,
    /// Fixed once the note is over; the next note's pitch isn't this one's.
    note: Option<f32>,
    key: f32,
    gain: f32,
    fade_in: f32,
    level: f32,
    /// Level lost per frame, once fading.
    fall: f32,
    lp: Option<Loop>,
}

const FREE: Player = Player {
    region: 0,
    born: 0,
    pos: 0.0,
    note: None,
    key: 0.0,
    gain: 0.0,
    fade_in: 1.0,
    level: 0.0,
    fall: 0.0,
    lp: None,
};
const PLAYERS: usize = 8;

/// Up to eight regions sounding at once in one voice: layers, and the tails
/// of notes that were cut off.
struct Engine {
    sr: f32,
    reader: Reader,
    regions: Vec<Region>,
    players: [Player; PLAYERS],
    count: u64,
    position: f32,
}

struct Start {
    region: usize,
    key: f32,
    gain: f32,
    /// 0..1 into the region.
    skip: f32,
    loop_fade: f32,
}

impl Engine {
    fn new(sr: f32, regions: Vec<Region>) -> Self {
        Self {
            sr,
            reader: Reader::new(),
            regions,
            players: [FREE; PLAYERS],
            count: 0,
            position: 0.0,
        }
    }

    /// Make way for a note: quickly fade everything except one-shots of other
    /// keys that don't share a choke group.
    fn cut(&mut self, key: f32, choke: u8) {
        let fall = 1.0 / (0.004 * self.sr);
        for p in self.players.iter_mut().filter(|p| p.born != 0) {
            let z = &self.regions[p.region].zone;
            let spared = z.one_shot && p.key != key && (z.choke == 0 || z.choke != choke);
            if !spared {
                p.note = p.note.or(Some(p.key));
                p.fall = p.fall.max(fall);
            }
        }
    }

    fn start(&mut self, s: Start) {
        let r = &self.regions[s.region];
        self.count += 1;
        let skip = fin(s.skip, 0.0, 0.999) as f64;
        let slot = (0..PLAYERS)
            .min_by(|a, b| {
                let rank = |i: usize| {
                    let p = &self.players[i];
                    if p.born == 0 {
                        -1.0
                    } else {
                        p.level * if p.fall > 0.0 { 0.5 } else { 1.0 }
                    }
                };
                rank(*a).total_cmp(&rank(*b))
            })
            .unwrap_or(0);
        let cut_in = skip > 0.0 || r.from > 0.0;
        self.players[slot] = Player {
            region: s.region,
            born: self.count,
            pos: r.from + skip * (r.to - r.from),
            note: None,
            key: s.key,
            gain: s.gain,
            // Keep recorded attacks sharp; ease into the middle of a wave.
            fade_in: if cut_in { 0.0 } else { 1.0 },
            level: 1.0,
            fall: 0.0,
            lp: r.looped.map(|(from, to, before)| {
                let wanted = fin(s.loop_fade, 0.0, 10.0) as f64 * r.s.sample_rate as f64;
                Loop::new(&r.s, r.zone.reverse, (from, to), before, wanted)
            }),
        };
    }

    fn release(&mut self, seconds: f32) {
        let fall = 1.0 / (fin(seconds, 0.002, 1000.0) * self.sr);
        for p in self
            .players
            .iter_mut()
            .filter(|p| p.born != 0 && p.fall == 0.0)
        {
            if !self.regions[p.region].zone.one_shot {
                p.fall = fall;
            }
        }
    }

    /// A stretch of frames without events. `note` is the live pitch in
    /// semitones; with `steady`, that and `pitch` hold one value.
    fn run(&mut self, note: &[f32], pitch: &[f32], steady: bool, out: &mut [&mut [f32]], at: usize) {
        let n = note.len();
        let [left, right, playing, position, ..] = out else { return };
        let (left, right) = (&mut left[at..at + n], &mut right[at..at + n]);
        let (playing, position) = (&mut playing[at..at + n], &mut position[at..at + n]);
        left.fill(0.0);
        right.fill(0.0);
        playing.fill(0.0);
        if self.players.iter().all(|p| p.born == 0) {
            return position.fill(self.position);
        }
        // Who tells the position in each frame, and what it is.
        let mut newest = [(0u64, 0.0f32); BLOCK];
        for p in self.players.iter_mut().filter(|p| p.born != 0) {
            let g = &self.regions[p.region];
            let live = p.note.is_none();
            let speed = |i: usize| {
                let octaves = fin(g.base + (p.note.unwrap_or(note[i]) + pitch[i]) / 12.0, -10.0, 6.0);
                (octaves, exp2(octaves))
            };
            let mut now = speed(0);
            for i in 0..n {
                if !steady {
                    now = speed(i);
                }
                let (octaves, step) = now;
                let (a, b) = self.reader.read(&g.s, g.zone.reverse, p.pos, octaves, p.lp);
                let mut level = p.gain * p.level * p.fade_in;
                if p.lp.is_none() {
                    // Round off whatever is cut at the end of the region.
                    level *= ((g.to - p.pos) as f32 / (step * 0.0015 * self.sr)).min(1.0);
                }
                left[i] += a * level * g.gain[0];
                right[i] += b * level * g.gain[1];
                p.fade_in = (p.fade_in + 1.0 / (0.001 * self.sr)).min(1.0);
                if p.fall > 0.0 {
                    p.level -= p.fall * (0.15 + 1.7 * p.level);
                }
                if live {
                    p.key = note[i];
                    playing[i] = 1.0;
                }
                if p.born > newest[i].0 {
                    let at = (p.pos / g.s.len() as f64) as f32;
                    newest[i] = (p.born, if g.zone.reverse { 1.0 - at } else { at });
                }
                p.pos += step as f64;
                if let Some(lp) = p.lp.as_mut().filter(|lp| p.pos >= lp.to) {
                    p.pos = lp.from + (p.pos - lp.from) % (lp.to - lp.from);
                    lp.wrapped = true;
                }
                if p.pos >= g.to || p.level <= 0.0 {
                    p.born = 0;
                    break;
                }
            }
        }
        for (o, (born, x)) in position.iter_mut().zip(newest) {
            if born != 0 {
                self.position = x;
            }
            *o = self.position;
        }
    }

    fn reset(&mut self) {
        self.players = [FREE; PLAYERS];
        self.count = 0;
        self.position = 0.0;
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let mut n = 0;
        for (p, o) in self
            .players
            .iter()
            .filter(|p| p.born != 0)
            .zip(out.chunks_exact_mut(3))
        {
            let g = &self.regions[p.region];
            let at = (p.pos / g.s.len() as f64) as f32;
            o[0] = p.region as f32;
            o[1] = if g.zone.reverse { 1.0 - at } else { at };
            o[2] = p.level * p.gain;
            n += 3;
        }
        n
    }
}

/// Velocity to loudness: 1 is unity, soft notes fall about 40 dB at full depth.
fn loudness(vel: f32, dynamics: f32) -> f32 {
    let v = fin(vel, 0.0, 1.0);
    1.0 + fin(dynamics, 0.0, 1.0) * (v * v.sqrt() - 1.0)
}

struct Sampler {
    e: Engine,
    trig: Edge,
    held: bool,
    /// Next member of each round-robin group.
    turn: [u8; 256],
}

impl Sampler {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let zone = |z: &Zone| {
            c.samples
                .get(&z.sample)
                .and_then(|s| Region::new(s, z.clone(), c.sample_rate))
        };
        let mut regions: Vec<Region> = cfg.zones.iter().filter_map(zone).collect();
        meet(&mut regions);
        let whole = cfg.sample.as_ref().filter(|_| cfg.zones.is_empty());
        if let Some((name, s)) = whole.and_then(|n| Some((n, c.samples.get(n)?))) {
            regions.extend(zone(&Zone {
                sample: name.clone(),
                root: s.root,
                looped: s.loop_points.is_some(),
                ..Default::default()
            }));
        }
        Self {
            e: Engine::new(c.sample_rate, regions),
            trig: Edge::default(),
            held: false,
            turn: [0; 256],
        }
    }

    fn note_on(&mut self, inp: &[&[f32]], i: usize) {
        let note = fin(inp[2][i], 0.0, 127.0);
        let vel = fin(inp[3][i], 0.0, 1.0);
        let hits = |r: &Region| r.matches(note, vel);
        let choke = self
            .e
            .regions
            .iter()
            .filter(|r| hits(r))
            .map(|r| r.zone.choke)
            .max()
            .unwrap_or(0);
        self.e.cut(note, choke);
        let mut advanced = [false; 256];
        for k in 0..self.e.regions.len() {
            let r = &self.e.regions[k];
            if !hits(r) {
                continue;
            }
            let group = r.zone.round_robin as usize;
            if group != 0 {
                let same = |r: &&Region| r.zone.round_robin as usize == group && hits(r);
                let size = self.e.regions.iter().filter(same).count();
                let place = self.e.regions[..k].iter().filter(same).count();
                let turn = self.turn[group] as usize % size.max(1);
                advanced[group] = true;
                if place != turn {
                    continue;
                }
            }
            self.e.start(Start {
                region: k,
                key: note,
                gain: loudness(vel, inp[7][i]),
                skip: inp[5][i],
                loop_fade: inp[8][i],
            });
        }
        for (t, a) in self.turn.iter_mut().zip(advanced) {
            *t = t.wrapping_add(a as u8);
        }
    }
}

/// The frame from which on trigger and gate stay as they are in `from`.
fn quiet_until(trig: &[f32], gate: &[f32], from: usize) -> usize {
    let is = |x: f32| x > 0.5;
    (from + 1..trig.len())
        .find(|&i| is(trig[i]) != is(trig[from]) || is(gate[i]) != is(gate[from]))
        .unwrap_or(trig.len())
}

impl Kernel for Sampler {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        self.process_steady(0, inp, out);
    }
    fn process_steady(&mut self, steady: u32, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let n = out[0].len();
        let (mut note, mut pitch) = ([0.0; BLOCK], [0.0; BLOCK]);
        for i in 0..n {
            note[i] = fin(inp[2][i], 0.0, 127.0);
            pitch[i] = bi(inp[4][i], 120.0);
        }
        let steady = steady & 0b1_0100 == 0b1_0100;
        let mut i = 0;
        while i < n {
            if self.trig.rise(inp[0][i]) {
                self.note_on(inp, i);
            }
            let held = inp[1][i] > 0.5;
            if self.held && !held {
                self.e.release(inp[6][i]);
            }
            self.held = held;
            let end = quiet_until(inp[0], inp[1], i);
            self.e.run(&note[i..end], &pitch[i..end], steady, out, i);
            i = end;
        }
    }
    fn reset(&mut self) {
        self.e.reset();
        self.trig = Edge::default();
        self.held = false;
        self.turn = [0; 256];
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        self.e.telemetry(out)
    }
}

struct Slicer {
    e: Engine,
    mode: u32,
    trig: Edge,
    held: bool,
    slice: usize,
}

impl Slicer {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let regions = cfg
            .sample
            .as_ref()
            .and_then(|n| c.samples.get(n))
            .map(|s| Self::cut_up(s, cfg.mode, c.sample_rate))
            .unwrap_or_default();
        Self {
            e: Engine::new(c.sample_rate, regions),
            mode: cfg.mode,
            trig: Edge::default(),
            held: false,
            slice: 0,
        }
    }

    fn cut_up(s: &Arc<Sample>, mode: u32, sr: f32) -> Vec<Region> {
        let n = s.len();
        let mut marks: Vec<usize> = s.slices.iter().copied().filter(|m| *m < n).collect();
        if marks.is_empty() {
            marks = detect_slices(s, 0.5);
        }
        if marks.len() < 2 && n >= 16 {
            marks = (0..8).map(|k| k * n / 8).collect();
        }
        marks.dedup();
        (0..marks.len())
            .filter_map(|k| {
                let end = if mode == 3 {
                    n
                } else {
                    marks.get(k + 1).copied().unwrap_or(n)
                };
                let zone = Zone {
                    root: 0.0,
                    one_shot: mode == 0,
                    looped: mode == 2,
                    // One slice at a time, like a drummer with one pair of hands.
                    choke: 1,
                    ..Default::default()
                };
                let mut r = Region::new(s, zone, sr)?;
                // Exact frames; fractions of a long file would round.
                (r.from, r.to) = (marks[k] as f64, end as f64);
                r.looped = r.looped.map(|_| (r.from, r.to, 0.0));
                (r.to - r.from >= 1.0).then_some(r)
            })
            .collect()
    }
}

impl Kernel for Slicer {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        self.process_steady(0, inp, out);
    }
    fn process_steady(&mut self, steady: u32, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let n = out[0].len();
        let count = self.e.regions.len();
        let mut pitch = [0.0; BLOCK];
        for (p, x) in pitch[..n].iter_mut().zip(inp[6]) {
            *p = bi(*x, 120.0);
        }
        let mut i = 0;
        while i < n {
            if self.trig.rise(inp[0][i]) && count > 0 {
                let key = bi(inp[2][i], 1000.0) - bi(inp[3][i], 1000.0) + bi(inp[4][i], 1e6);
                self.slice = (key.round() as i64).rem_euclid(count as i64) as usize;
                // The slice number is the key here: the pitch stays put.
                self.e.cut(0.0, 1);
                self.e.start(Start {
                    region: self.slice,
                    key: 0.0,
                    gain: loudness(inp[5][i], inp[9][i]),
                    skip: inp[7][i],
                    loop_fade: 0.0,
                });
            }
            let held = inp[1][i] > 0.5;
            if self.held && !held && self.mode != 0 {
                self.e.release(inp[8][i]);
            }
            self.held = held;
            let end = quiet_until(inp[0], inp[1], i);
            self.e.run(&[0.0; BLOCK][i..end], &pitch[i..end], steady >> 6 & 1 == 1, out, i);
            out[4][i..end].fill(self.slice as f32);
            i = end;
        }
    }
    fn reset(&mut self) {
        self.e.reset();
        self.trig = Edge::default();
        self.held = false;
        self.slice = 0;
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        self.e.telemetry(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SamplePool;
    use crate::osc::measure::*;
    use crate::testkit::*;
    const SR: f32 = 48_000.0;

    fn pool(items: Vec<Sample>) -> SamplePool {
        let mut p = SamplePool::default();
        for s in items {
            p.insert(s.name.clone(), Arc::new(s));
        }
        p
    }
    fn zone(sample: &str) -> Zone {
        Zone {
            sample: sample.into(),
            ..Default::default()
        }
    }
    fn trig(at: &[usize], n: usize) -> Vec<f32> {
        let mut t = vec![0.0; n];
        at.iter().for_each(|k| t[*k] = 1.0);
        t
    }
    fn play(
        kind: &str,
        cfg: &Config,
        p: &SamplePool,
        ins: &[(&str, &[f32])],
        n: usize,
    ) -> Vec<Vec<f32>> {
        run(kind, make(kind, cfg, SR, p).as_mut(), ins, n)
    }

    #[test]
    fn plays_in_tune_and_on_time() {
        // Recorded at 44.1 kHz, root A4.
        let mut s = Sample::mono("a", 44_100.0, sine(440.0, 0.5, 44_100.0, 200_000));
        s.root = 69.0;
        let p = pool(vec![s]);
        let cfg = Config {
            sample: Some("a".into()),
            ..Default::default()
        };
        for note in [33.0f32, 57.0, 69.0, 70.0, 93.0] {
            let n = 40_000;
            let o = play(
                "sampler",
                &cfg,
                &p,
                &[
                    ("trig", &trig(&[777], n)),
                    ("note", &[note]),
                    ("velocity", &[1.0]),
                ],
                n,
            );
            assert!(o[0][..777].iter().all(|v| *v == 0.0) && o[2][776] == 0.0 && o[2][777] == 1.0);
            let hz = crate::math::note_to_hz(note);
            let c = cents_off(&o[0][1000..25_000], hz, SR);
            println!(
                "{note}: {c:.3} cents, {:.2} dB",
                db(rms(&o[0][1000..25_000]) / 0.35355)
            );
            assert!(c.abs() < 0.1 && db(rms(&o[0][1000..25_000]) / 0.35355).abs() < 0.2);
        }
    }

    #[test]
    fn loops_forever_without_a_seam() {
        for (fade, with_attack) in [(0.0f32, false), (0.02, true)] {
            // A loop of whole cycles, optionally after an attack.
            let mut s = Sample::mono(
                "l",
                SR,
                sine(480.0, 0.5, SR, if with_attack { 24_000 } else { 4000 }),
            );
            s.loop_points = Some(if with_attack {
                (12_000, 22_000)
            } else {
                (0, 4000)
            });
            let p = pool(vec![s]);
            for reverse in [false, true] {
                let z = Zone {
                    looped: true,
                    reverse,
                    ..zone("l")
                };
                let cfg = Config {
                    zones: vec![z],
                    ..Default::default()
                };
                let n = 200_000;
                let o = play(
                    "sampler",
                    &cfg,
                    &p,
                    &[
                        ("trig", &trig(&[0], n)),
                        ("note", &[67.0]),
                        ("velocity", &[1.0]),
                        ("loop fade", &[fade]),
                    ],
                    n,
                );
                let x = &o[0][30_000..];
                let hz = 480.0 * (7.0f32 / 12.0).exp2();
                let clean = (rms(x) / 0.35355, alias_db(&x[..131_072], hz, SR));
                println!(
                    "fade {fade} reverse {reverse}: level {:.3}, junk {:.0} dB",
                    clean.0, clean.1
                );
                assert!((clean.0 - 1.0).abs() < 0.02 && clean.1 < -70.0);
                assert!(max_step(x) < 0.06);
            }
        }
    }

    /// The first frames after a pass once lacked what came before them.
    #[test]
    fn a_loop_from_the_first_frame_has_no_tick() {
        // One cycle that doesn't start at zero.
        let wave: Vec<f32> = (0..100).map(|i| 0.5 * (i as f32 * std::f32::consts::TAU / 100.0).cos()).collect();
        let mut s = Sample::mono("l", 44_100.0, wave);
        s.loop_points = Some((0, 100));
        let p = pool(vec![s]);
        for reverse in [false, true] {
            let cfg = Config { zones: vec![Zone { looped: true, reverse, ..zone("l") }], ..Default::default() };
            let ins: [(&str, &[f32]); 3] = [("trig", &trig(&[0], 140_000)), ("note", &[67.0]), ("velocity", &[1.0])];
            let o = play("sampler", &cfg, &p, &ins, 140_000);
            let junk = alias_db(&o[0][5000..5000 + 131_072], 441.0 * (7.0f32 / 12.0).exp2(), SR);
            println!("reverse {reverse}: junk {junk:.0} dB");
            assert!(junk < -70.0, "{junk}");
        }
    }

    /// Somebody's own recording, set to repeat, with nothing before its start
    /// to fade over to.
    #[test]
    fn any_recording_repeats_without_a_click() {
        let n = 60_000;
        let wave = |cycles: f32| sine(480.0, 0.5, SR, (cycles * 100.0) as usize + 1);
        // Ends at the top of the wave, and starts at zero.
        let p = pool(vec![Sample::mono("l", SR, wave(120.25))]);
        let bend = |fade: f32, reverse: bool| {
            let cfg = Config { zones: vec![Zone { looped: true, reverse, ..zone("l") }], ..Default::default() };
            let o = play("sampler", &cfg, &p, &[("trig", &trig(&[0], n)), ("velocity", &[1.0]), ("loop fade", &[fade])], n);
            // Once round is still as long as the recording.
            let again = (5000..20_000).map(|i| (o[0][i] - o[0][i + 12_026]).abs()).fold(0.0, f32::max);
            assert!(again < 1e-3, "{again}");
            max_step(&o[0][5000..])
        };
        for reverse in [false, true] {
            let (hard, soft) = (bend(0.0, reverse), bend(0.02, reverse));
            println!("largest step: spliced {hard:.3}, crossfaded {soft:.3}");
            assert!(hard > 0.4 && soft < 0.05);
        }
    }

    #[test]
    fn touching_layers_leave_no_strength_silent() {
        let p = pool(vec![Sample::mono("s", SR, vec![0.5; 4800])]);
        // As the zone editor puts them.
        for border in [0.07f32, 0.11, 0.33, 0.5, 0.74, 0.96] {
            let layers = vec![Zone { vel_hi: border, ..zone("s") }, Zone { vel_lo: border + 0.001, ..zone("s") }];
            let cfg = Config { zones: layers, ..Default::default() };
            let mids = (0..=20).map(|k| border - 0.0005 + k as f32 * 1e-4);
            for v in (0..128).map(|v| v as f32 / 127.0).chain(mids) {
                let mut k = make("sampler", &cfg, SR, &p);
                run("sampler", k.as_mut(), &[("trig", &[1.0]), ("velocity", &[v])], 64);
                let playing = k.telemetry(&mut [0.0; 24]) / 3;
                assert_eq!(playing, 1, "{v} at the border {border}");
            }
        }
        // A real hole between layers stays one.
        let layers = vec![Zone { vel_hi: 0.4, ..zone("s") }, Zone { vel_lo: 0.41, ..zone("s") }];
        let mut k = make("sampler", &Config { zones: layers, ..Default::default() }, SR, &p);
        run("sampler", k.as_mut(), &[("trig", &[1.0]), ("velocity", &[0.405])], 64);
        assert_eq!(k.telemetry(&mut [0.0; 24]), 0);
    }

    /// A loop whose ends are half a cycle apart: the crossfade has to hide it.
    #[test]
    fn crossfade_hides_a_bad_splice() {
        let mut s = Sample::mono("l", SR, sine(480.0, 0.5, SR, 24_000));
        s.loop_points = Some((12_000, 21_950));
        let p = pool(vec![s]);
        let cfg = Config {
            sample: Some("l".into()),
            ..Default::default()
        };
        let n = 60_000;
        let step = |fade: f32| {
            let ins: [(&str, &[f32]); 3] = [
                ("trig", &trig(&[0], n)),
                ("velocity", &[1.0]),
                ("loop fade", &[fade]),
            ];
            let o = play("sampler", &cfg, &p, &ins, n);
            // Bend, not slope: a kink at a zero crossing hides in the slope.
            let x = &o[0][5000..];
            x.windows(3)
                .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
                .fold(0.0, f32::max)
        };
        let (hard, soft) = (step(0.0), step(0.02));
        println!("sharpest bend: spliced {hard:.4}, crossfaded {soft:.4}");
        // The sine itself bends by 0.002.
        assert!(hard > 0.02 && soft < 0.003);
    }

    #[test]
    fn zones_layers_and_round_robin() {
        let tone_at = |hz: f32| Sample::mono(&format!("{hz}"), SR, sine(hz, 0.5, SR, 24_000));
        let p = pool(vec![
            tone_at(300.0),
            tone_at(500.0),
            tone_at(700.0),
            tone_at(900.0),
        ]);
        let cfg = Config {
            zones: vec![
                Zone {
                    lo: 0,
                    hi: 59,
                    vel_hi: 0.5,
                    ..zone("300")
                },
                Zone {
                    lo: 0,
                    hi: 59,
                    vel_lo: 0.501,
                    ..zone("500")
                },
                Zone {
                    lo: 60,
                    round_robin: 1,
                    ..zone("700")
                },
                Zone {
                    lo: 60,
                    round_robin: 1,
                    ..zone("900")
                },
            ],
            ..Default::default()
        };
        let heard = |x: &[f32], hz: f32| tone(x, hz, SR) > 0.03;
        let o = play(
            "sampler",
            &cfg,
            &p,
            &[
                ("trig", &trig(&[0], 9600)),
                ("note", &[59.6]),
                ("velocity", &[0.3]),
            ],
            9600,
        );
        assert!(heard(&o[0], 700.0 * exp2(-0.4 / 12.0)));
        for (v, hz) in [(0.3, 300.0f32), (0.9, 500.0)] {
            let o = play(
                "sampler",
                &cfg,
                &p,
                &[
                    ("trig", &trig(&[0], 9600)),
                    ("note", &[59.0]),
                    ("velocity", &[v]),
                ],
                9600,
            );
            assert!(heard(&o[0], hz * exp2(-1.0 / 12.0)), "{v}");
        }
        let t = trig(&[0, 9600, 19_200], 28_800);
        let o = play("sampler", &cfg, &p, &[("trig", &t)], 28_800);
        for (k, hz) in [700.0, 900.0, 700.0].into_iter().enumerate() {
            let part = &o[0][k * 9600 + 1000..(k + 1) * 9600];
            assert!(heard(part, hz) && !heard(part, 1600.0 - hz), "hit {k}");
        }
    }

    #[test]
    fn retrigger_gate_and_offsets_do_not_click() {
        let p = pool(vec![Sample::mono("s", SR, sine(100.0, 0.5, SR, 96_000))]);
        let cfg = Config {
            sample: Some("s".into()),
            ..Default::default()
        };
        let n = 48_000;
        let gate: Vec<f32> = (0..n).map(|i| (i < 30_000) as u8 as f32).collect();
        let hits = trig(&[0, 5123, 5200, 11_111, 20_000], n);
        let note: Vec<f32> = (0..n)
            .map(|i| if i < 11_111 { 60.0 } else { 55.0 })
            .collect();
        for start in [0.0f32, 0.3141] {
            let o = play(
                "sampler",
                &cfg,
                &p,
                &[
                    ("trig", &hits),
                    ("gate", &gate),
                    ("start", &[start]),
                    ("note", &note),
                    ("release", &[0.01]),
                ],
                n,
            );
            println!("start {start}: largest step {:.4}", max_step(&o[0]));
            assert!(max_step(&o[0]) < 0.03, "{}", max_step(&o[0]));
            assert!(peak(&o[0][31_000..]) == 0.0);
        }
        // One-shots of different keys ring over each other unless choked.
        let ring = |choke: u8| {
            let z = |lo: u8, hi: u8| Zone {
                lo,
                hi,
                choke,
                one_shot: true,
                ..zone("s")
            };
            let cfg = Config {
                zones: vec![z(0, 57), z(58, 127)],
                ..Default::default()
            };
            let mut k = make("sampler", &cfg, SR, &p);
            run(
                "sampler",
                k.as_mut(),
                &[("trig", &hits), ("note", &note)],
                13_000,
            );
            let mut t = [0.0; 24];
            k.telemetry(&mut t) / 3
        };
        assert_eq!((ring(0), ring(1)), (2, 1));
    }

    fn drum_loop() -> (Sample, Vec<usize>) {
        let marks = vec![0usize, 9000, 21_000, 30_500, 44_000];
        let mut x = vec![0.0f32; 60_000];
        let mut r = crate::Rng::new(3);
        for (k, m) in marks.iter().enumerate() {
            for i in 0..12_000.min(x.len() - m) {
                let env = (-(i as f32) / 1500.0).exp();
                let hz = 150.0 + 170.0 * k as f32;
                x[m + i] += env
                    * (0.5 * (i as f32 * hz * std::f32::consts::TAU / SR).sin()
                        + 0.12 * r.bipolar());
            }
        }
        (Sample::mono("beat", SR, x), marks)
    }

    #[test]
    fn slicer_finds_and_plays_hits() {
        let (s, marks) = drum_loop();
        let found = detect_slices(&s, 0.5);
        println!("{found:?}");
        assert_eq!(found.len(), marks.len());
        for (a, b) in found.iter().zip(&marks) {
            assert!(a.abs_diff(*b) < 100, "{a} vs {b}");
        }
        let p = pool(vec![s]);
        let cfg = |mode| Config {
            sample: Some("beat".into()),
            mode,
            ..Default::default()
        };
        let n = 30_000;
        for k in 0..5 {
            let o = play(
                "slicer",
                &cfg(0),
                &p,
                &[("trig", &trig(&[0], n)), ("note", &[36.0 + k as f32])],
                n,
            );
            let hz = 150.0 + 170.0 * k as f32;
            assert!(tone(&o[0][..6000], hz, SR) > 0.05, "slice {k}");
            assert_eq!(o[4][100], k as f32);
        }
        // Gated, repeating and running on.
        let gate: Vec<f32> = (0..n).map(|i| (i < 15_000) as u8 as f32).collect();
        let level = |mode, a: usize| {
            let o = play(
                "slicer",
                &cfg(mode),
                &p,
                &[("trig", &trig(&[0], n)), ("gate", &gate)],
                n,
            );
            db(rms(&o[0][a..a + 1000]))
        };
        assert!(level(0, 9500) < -100.0 && level(2, 9500) > -20.0 && level(3, 9500) > -20.0);
        assert!(level(2, 16_000) < -100.0 && level(1, 16_000) < -100.0);
    }
}
