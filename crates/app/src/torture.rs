//! A few thousand things done to a song in no sensible order, with undo in
//! between: the project stays sound, undo goes back to exactly what was, and
//! what plays is what a freshly opened copy of the song would play.

use std::collections::{BTreeSet, HashSet};

use innards_dsp::Config;
use innards_engine::{PatchBuilder, VoiceMode};

use super::*;
use crate::parts::lanes::blocks;
use crate::views::arrange::ops::{self, Across};
use crate::views::rack::chain;

/// Xorshift: the same every time.
pub(crate) struct Dice(pub u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 >> 8
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    pub fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }
    fn unit(&mut self) -> f32 {
        self.below(10_001) as f32 / 10_000.0
    }
    fn tick(&mut self, beats: usize) -> Tick {
        self.below(beats * 8) as Tick * PPQ / 8
    }
    pub fn pick<T: Clone>(&mut self, from: &[T]) -> Option<T> {
        (!from.is_empty()).then(|| from[self.below(from.len())].clone())
    }
}

/// Devices without a memory of when they were started, so that two engines
/// can be compared: a gate whose height tells the key, a gain, and a limiter
/// that comes late.
fn devices() -> [Arc<Patch>; 3] {
    let mut b = PatchBuilder::new("gate");
    let (g, note) = (b.voice_gate(), b.voice_note());
    let g = b.mul(g, note);
    let g = b.scale(g, 1.0 / 2000.0);
    let g = b.voice_sum(g);
    let level = b.param("level", 1.0, 0.0, 1.0);
    let y = b.mul(g, level);
    b.output("left", y);
    b.output("right", y);
    b.voice_mode(VoiceMode::poly(64));
    let gate = b.build();

    let mut b = PatchBuilder::new("gain");
    let level = b.param("level", 0.5, 0.0, 1.0);
    for side in ["left", "right"] {
        let x = b.input(side);
        let y = b.mul(x, level);
        b.output(side, y);
    }
    let gain = b.build();

    let mut b = PatchBuilder::new("late");
    let (l, r) = (b.input("left"), b.input("right"));
    let level = b.param("level", 0.5, 0.0, 1.0);
    let k = b.kernel("limit", "limiter", Config { mode: 2, ..Default::default() }, &[("left", l), ("right", r)]);
    for side in ["left", "right"] {
        let y = b.mul(k.out(side), level);
        b.output(side, y);
    }
    [gate, gain, b.build()]
}

fn text(p: &Project) -> String {
    let mut p = p.clone();
    // Counts on through undo, on purpose.
    p.next_id = 0;
    file::to_text(&p).expect("can be written")
}

/// What must be true of every project.
pub(crate) fn check(p: &Project, what: &str) {
    let mut fixed = p.clone();
    fixed.repair();
    assert_eq!(text(p), text(&fixed), "{what}: needs repair");
    let mut ids = HashSet::new();
    let buses: HashSet<u64> = p.tracks.iter().filter(|t| t.kind == TrackKind::Bus).map(|t| t.id).collect();
    for t in p.all_tracks() {
        assert!(ids.insert(t.id), "{what}: track id twice");
        for d in t.devices() {
            assert!(ids.insert(d.id), "{what}: device id twice");
            assert!(d.sidechain.is_none_or(|s| p.track(s).is_some()), "{what}: side chain from nowhere");
        }
        assert!(t.output.is_none_or(|o| buses.contains(&o)), "{what}: plays into nothing");
        assert!(t.sends.iter().all(|s| buses.contains(&s.to)), "{what}: sends to nothing");
        for l in &t.automation {
            match &l.target {
                Target::Param { device, .. } => {
                    assert!(t.devices().any(|d| d.id == *device), "{what}: automates nothing");
                }
                Target::Send(i) => assert!(*i < t.sends.len(), "{what}: automates no send"),
                _ => {}
            }
        }
        // Sounds may go over into each other; notes must not lie over notes.
        let mut places: Vec<(Tick, Tick)> = Vec::new();
        for c in &t.clips {
            assert!(ids.insert(c.id), "{what}: clip id twice");
            assert!(ops::fits(c, t.kind), "{what}: clip on the wrong kind of track");
            assert!(c.start >= 0, "{what}: clip before the song");
            if c.notes().is_some() {
                places.push((c.start, c.end()));
            }
        }
        places.sort();
        assert!(places.windows(2).all(|w| w[0].1 <= w[1].0), "{what}: clips overlap on {}: {places:?}", t.name);
    }
    for g in &p.groups {
        assert!(ids.insert(g.id), "{what}: group id twice");
        assert!(p.members(g.id).count() > 0, "{what}: an empty group");
    }
    assert!(ids.iter().all(|i| *i < p.next_id), "{what}: ids will be used twice");
    for t in &p.tracks {
        assert!(!p.valid_outputs(t.id).contains(&t.id));
        let round = t.output.into_iter().chain(t.sends.iter().map(|s| s.to)).any(|to| !p.valid_outputs(t.id).contains(&to));
        assert!(!round, "{what}: {} hears itself", t.name);
    }
}

fn tracks(d: &Desk, kind: TrackKind) -> Vec<u64> {
    d.p.tracks.iter().filter(|t| t.kind == kind).map(|t| t.id).collect()
}

fn some_clips(d: &Desk, r: &mut Dice) -> BTreeSet<u64> {
    let all: Vec<u64> = d.p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    (0..1 + r.below(4)).filter_map(|_| r.pick(&all)).collect()
}

const NAMES: [&str; 6] = ["Bass", "", "Ænglisc 音楽 🎹", "a/b:c\\d\"e", "…", "Untitled"];

fn change_tracks(d: &mut Desk, r: &mut Dice, all: &[u64]) -> &'static str {
    let any = r.pick(all).unwrap_or(MASTER);
    let group = r.pick(&d.p.groups).map(|g| g.id);
    match r.below(16) {
        0 | 1 if all.len() < 14 => {
            let kind = r.pick(&[TrackKind::Instrument, TrackKind::Instrument, TrackKind::Audio, TrackKind::Bus]);
            let id = d.edit("Add track", |p| p.add_track("new", kind.unwrap_or_default(), 0.3));
            d.select_track(id);
            "add track"
        }
        2 if all.len() < 14 => {
            d.edit("Duplicate track", |p| ops::duplicate_track(p, any));
            "duplicate track"
        }
        3 if r.chance(2) => {
            d.edit("Delete track", |p| p.remove_track(any));
            "remove track"
        }
        4 => {
            let to = r.below(all.len());
            let group = r.pick(&d.p.groups).map(|g| g.id).filter(|_| r.chance(2));
            d.edit("Move track", |p| ops::reorder(p, any, to, group));
            "reorder"
        }
        5 => {
            let to = r.pick(&d.p.valid_outputs(any));
            d.edit("Output", |p| p.track_mut(any).map(|t| t.output = to));
            "output"
        }
        6 | 7 => {
            let Some(to) = r.pick(&d.p.valid_outputs(any)) else { return "nothing" };
            let send = innards_song::Send { to, gain_db: r.unit() * -20.0, pre: r.chance(2) };
            d.edit("Add send", |p| p.track_mut(any).map(|t| t.sends.push(send)));
            "send"
        }
        8 => {
            let i = r.below(3);
            d.edit("Remove send", |p| p.track_mut(any).map(|t| t.remove_send(i)));
            "remove send"
        }
        9 => {
            let name = r.pick(&NAMES).unwrap_or("").repeat(1 + r.below(3) * r.below(200));
            d.edit("Rename", |p| p.track_mut(any).map(|t| t.name = name));
            "rename"
        }
        10 => {
            let some: Vec<u64> = (0..1 + r.below(4)).filter_map(|_| r.pick(all)).collect();
            d.edit("Group", |p| ops::make_group(p, &some));
            "group"
        }
        11 => {
            let group = group.filter(|_| r.chance(2));
            d.edit("Into group", |p| ops::into_group(p, &[any], group));
            "into group"
        }
        12 => {
            let to = r.below(all.len() + 1);
            if let Some(g) = group {
                d.edit("Move group", |p| ops::move_group(p, g, to));
            }
            "move group"
        }
        13 => {
            let end = Some(r.tick(64)).filter(|t| *t > 0);
            d.edit("End", |p| p.ends_at = end);
            "end"
        }
        _ => {
            let (which, x) = (r.below(5), r.unit());
            for i in 1..=3 {
                d.drag("Mix", 77, |p| {
                    let Some(t) = p.track_mut(any) else { return };
                    match which {
                        0 => t.strip.gain_db = -20.0 * x * i as f32 / 3.0,
                        1 => t.strip.pan = x * 2.0 - 1.0,
                        2 => t.strip.width = x * 2.0,
                        3 => t.strip.mute = i % 2 == 1,
                        _ => t.strip.solo = i % 2 == 0,
                    }
                });
            }
            d.seal();
            "mix"
        }
    }
}

fn change_clips(d: &mut Desk, r: &mut Dice) -> &'static str {
    let ids = some_clips(d, r);
    let at = r.tick(32);
    match r.below(16) {
        0..=2 => {
            let track = r.pick(&tracks(d, TrackKind::Instrument));
            let len = r.tick(8).max(ops::LEAST);
            let notes: Vec<Note> = (0..r.below(12))
                .map(|_| Note {
                    start: r.tick(8) - PPQ,
                    len: r.tick(4).max(PPQ / 16),
                    key: r.pick(&[0, 24, 36, 48, 60, 72, 127]).unwrap_or(0),
                    vel: r.unit(),
                    muted: r.chance(9),
                    ..Default::default()
                })
                .collect();
            let id = d.edit("Draw clip", |p| ops::draw_clip(p, track, at, at + len, 0.1));
            d.extend(|p| p.clip_mut(id).and_then(|c| c.notes_mut()).map(|n| *n = notes));
            "draw"
        }
        3 => {
            let hats = d.p.samples.get("hats").cloned().expect("hats");
            let track = r.pick(&tracks(d, TrackKind::Audio));
            d.edit("Add sample", |p| ops::add_sample(p, track, at, "hats", &hats, 0.2));
            "sample"
        }
        4 | 5 => {
            let (by, copy, kinds) = (at - 8 * PPQ, r.chance(2), if r.chance(9) { 3 } else { 2 });
            let across = [Across::Same, Across::By(r.below(5) as i32 - 2), Across::New][r.below(kinds)];
            let along = r.chance(2);
            d.edit("Move", |p| ops::shift(p, &ids, by, across, copy, along));
            "shift"
        }
        6 => {
            let along = r.chance(2);
            d.edit("Duplicate", |p| ops::duplicate(p, &ids, along));
            "duplicate"
        }
        7 => {
            let held = ops::clips(&d.p, &ids);
            let mut along = blocks::under_clips(&d.p, &held);
            let first = held.iter().map(|c| c.1.start).min().unwrap_or(0);
            let held: Vec<_> = held.into_iter().map(|(t, c)| (t, Clip { start: c.start - first, ..c })).collect();
            let all: Vec<u64> = d.p.tracks.iter().map(|t| t.id).collect();
            let onto = r.pick(&all);
            along.iter_mut().for_each(|h| h.from -= first);
            d.edit("Paste", |p| ops::paste(p, &held, &along, at, onto));
            "paste"
        }
        8 => {
            d.edit("Split", |p| ops::split(p, &ids, at));
            "split"
        }
        9 => {
            if let Some(t) = r.pick(&d.p.tracks) {
                let ids = t.clips.iter().map(|c| c.id).collect();
                let _ = d.edit("Join", |p| ops::join(p, &ids));
            }
            "join"
        }
        10 | 11 => {
            let left = r.chance(2);
            let by = at - 16 * PPQ;
            d.edit("Resize", |p| ops::resize(p, &ids, left, by));
            "resize"
        }
        12 => {
            d.edit("Loop", |p| ops::make_loop(p, &ids));
            "make loop"
        }
        13 => {
            d.edit("Unloop", |p| ops::unloop(p, &ids));
            "unloop"
        }
        14 => {
            let by = r.below(80) as i8 - 40;
            d.edit("Transpose", |p| ops::transpose(p, &ids, by));
            "transpose"
        }
        _ if r.chance(2) => {
            d.edit("Mute", |p| ops::toggle_mute(p, &ids));
            "mute"
        }
        _ => {
            d.edit("Delete", |p| ops::delete(p, &ids));
            "delete"
        }
    }
}

fn change_devices(d: &mut Desk, r: &mut Dice, all: &[u64], kinds: &[Arc<Patch>]) -> &'static str {
    let devices: Vec<u64> = d.p.devices().map(|d| d.id).collect();
    let (any, at) = (r.pick(all).unwrap_or(MASTER), r.below(4));
    let Some(dev) = r.pick(&devices) else {
        chain::add(d, any, at, &kinds[0], None);
        return "first device";
    };
    match r.below(10) {
        0..=2 => {
            if let Some(k) = r.pick(kinds) {
                chain::add(d, any, at, &k, None);
            }
            "add device"
        }
        3 => {
            chain::remove(d, dev);
            "remove device"
        }
        4 => {
            let copy = r.chance(2);
            chain::carry(d, dev, any, at, copy);
            "carry"
        }
        5 => {
            chain::duplicate(d, dev);
            "duplicate device"
        }
        6 => {
            chain::copy(d, dev);
            chain::paste(d, any, None);
            "paste device"
        }
        7 => {
            d.edit("Bypass", |p| p.device_mut(dev).map(|d| d.bypass = !d.bypass));
            "bypass"
        }
        8 => {
            // Rewired: one more gain in front of an output.
            let by = r.unit();
            d.edit("Rewire", |p| {
                let mut b = PatchBuilder::new("gain");
                for side in ["left", "right"] {
                    let x = b.input(side);
                    let y = b.scale(x, by);
                    b.output(side, y);
                }
                let new = b.build();
                p.device_mut(dev).filter(|d| !d.patch.inputs.is_empty()).map(|d| d.patch = new)
            });
            "rewire"
        }
        _ => {
            for _ in 0..3 {
                d.turn(dev, "level", r.unit());
            }
            d.seal();
            "turn"
        }
    }
}

fn change_time(d: &mut Desk, r: &mut Dice, all: &[u64]) -> &'static str {
    let (at, any) = (r.tick(32), r.pick(all).unwrap_or(MASTER));
    match r.below(9) {
        0 => {
            let bpm = r.pick(&[5.0, 60.0, 119.7, 120.0, 180.0, 300.0, 999.0]).unwrap_or(120.0);
            d.edit("Tempo", |p| ops::set_tempo(p, at, bpm));
            "tempo"
        }
        1 => {
            d.edit("Insert time", |p| ops::insert_time(p, at, PPQ * 4));
            "insert time"
        }
        2 => {
            let to = at + r.tick(8).max(1);
            d.edit("Delete time", |p| ops::delete_time(p, at, to));
            "delete time"
        }
        3 => {
            d.edit("Marker", |p| p.markers.push(Marker { tick: at, name: "m".into() }));
            "marker"
        }
        4 => {
            let to = r.tick(32);
            d.edit("Loop", |p| (p.loop_range, p.loop_on) = ((at.min(to), at.max(to)), !p.loop_on));
            "loop"
        }
        5 => {
            d.edit("Signature", |p| p.signature = [(4, 4), (7, 8), (1, 1), (3, 2)][r.below(4)]);
            "signature"
        }
        _ => {
            let Some(t) = d.p.track(any).cloned() else { return "nothing" };
            let mut targets = vec![Target::Gain, Target::Pan];
            targets.extend((0..t.sends.len()).map(Target::Send));
            targets.extend(t.devices().map(|d| Target::Param { device: d.id, name: "level".into() }));
            let Some(target) = r.pick(&targets) else { return "nothing" };
            let point = Point { tick: at, value: r.unit(), bend: r.unit() * 2.0 - 1.0, hold: r.chance(4) };
            d.edit("Automate", |p| p.track_mut(any).map(|t| t.lane_mut(target).insert(point)));
            "automate"
        }
    }
}

fn step(d: &mut Desk, r: &mut Dice, kinds: &[Arc<Patch>]) -> &'static str {
    let mut all: Vec<u64> = d.p.tracks.iter().map(|t| t.id).collect();
    all.push(MASTER);
    match r.below(20) {
        0..=5 => change_tracks(d, r, &all),
        6..=11 => change_clips(d, r),
        12..=15 => change_devices(d, r, &all, kinds),
        _ => change_time(d, r, &all),
    }
}

/// The song from its beginning, after a while of silence.
fn listen(s: &mut Studio, a: &mut AudioSide, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames];
    let mut other = vec![0.0; frames];
    s.stop();
    s.seek(0);
    a.process(&mut vec![0.0; 96_000], &mut vec![0.0; 96_000]);
    s.play();
    for (l, r) in out.chunks_mut(512).zip(other.chunks_mut(512)) {
        a.process(l, r);
    }
    s.stop();
    out
}

fn compare(d: &mut Desk, what: &str) {
    let mut p = d.p.clone();
    // Around a loop of nothing, time is a matter of taste.
    p.loop_on = false;
    d.studio.sync(&p);
    let (mut s, mut a) = Studio::new(48_000.0, 0);
    s.sync(&p);
    let fresh = listen(&mut s, &mut a, 48_000 * 6);
    let Sound::Offline(audio) = &mut d.sound else { return };
    let mine = listen(&mut d.studio, audio, 48_000 * 6);
    let worst = mine.iter().zip(&fresh).enumerate().max_by(|a, b| (a.1.0 - a.1.1).abs().total_cmp(&(b.1.0 - b.1.1).abs()));
    if let Some((i, (x, y))) = worst {
        assert!((x - y).abs() < 2e-3, "{what}: at {i} it plays {x} instead of {y}");
    }
    d.sync();
}

/// Recordings begin where they did in their file, unless somebody pulled or
/// cut them: what else is done to the song around them doesn't matter.
fn check_sounds(was: &Project, p: &Project, step: &str, what: &str) {
    let cuts = ["sample", "draw", "shift", "duplicate", "paste", "split", "join", "resize", "make loop", "unloop", "delete time"];
    for c in p.tracks.iter().flat_map(|t| &t.clips) {
        let Content::Audio(a) = &c.content else { continue };
        assert!(c.loop_len.is_some() || c.offset == 0, "{what}: begins somewhere in beats, which the tempo moves");
        let Some(Content::Audio(o)) = was.clip(c.id).map(|w| &w.1.content).filter(|_| !cuts.contains(&step)) else { continue };
        assert_eq!((o.start, o.rate, o.reverse), (a.start, a.rate, a.reverse), "{what}: another part of it");
    }
}

fn torture(seed: u64, steps: usize) {
    let kinds = devices();
    let mut r = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let mut d = Desk::offline();
    let mut p = Project::new("Torture", 140.0);
    p.samples = crate::fixture::song().samples.clone();
    d.open(p, None);
    let mut log: Vec<&str> = Vec::new();
    let mut base = (text(&d.p), 0);
    for i in 0..steps {
        let (before, n, was) = (text(&d.p), d.history.revision, d.p.clone());
        let what = step(&mut d, &mut r, &kinds);
        log.push(what);
        let trail = || format!("seed {seed}, step {i}, {:?}", &log[log.len().saturating_sub(4)..]);
        check(&d.p, &trail());
        check_sounds(&was, &d.p, what, &trail());
        if d.history.revision != n {
            base.1 += 1;
            let after = text(&d.p);
            d.undo();
            assert_eq!(text(&d.p), before, "undo: {}", trail());
            d.redo();
            assert_eq!(text(&d.p), after, "redo: {}", trail());
        }
        if r.chance(6) {
            match r.below(4) {
                0 => d.toggle_play(),
                1 => d.locate(r.tick(32)),
                _ => d.run(0.03 * r.unit()),
            }
        }
        if i % 100 == 99 {
            compare(&mut d, &trail());
            let now = text(&d.p);
            (0..base.1).for_each(|_| d.undo());
            assert_eq!(text(&d.p), base.0, "far undo: {}", trail());
            (0..base.1).for_each(|_| d.redo());
            assert_eq!(text(&d.p), now, "far redo: {}", trail());
            base = (now, 0);
        }
    }
}

#[test]
fn thousands_of_edits_leave_the_song_as_it_should_be() {
    for seed in 1..=3 {
        torture(seed, 800);
    }
}

#[test]
#[ignore = "takes minutes; look for new trouble with this"]
fn many_thousands_of_edits() {
    for seed in 100..=120 {
        torture(seed, 1000);
    }
}
