//! What people do to a song while it plays, and what must never follow:
//! notes that hang, sound that doesn't come back, stems out of time.

use std::sync::Arc;

use innards_dsp::{Config, Sample};
use innards_engine::{Event, Patch, PatchBuilder, VoiceMode};

use crate::model::*;
use crate::*;

const SR: f32 = 48_000.0;
const BEAT: usize = 24_000;

/// `level` while a note is held; no release.
fn gate() -> Arc<Patch> {
    let mut b = PatchBuilder::new("gate");
    let g = b.voice_gate();
    let g = b.voice_sum(g);
    let l = b.param("level", 0.25, 0.0, 1.0);
    let y = b.mul(g, l);
    b.output("left", y);
    b.output("right", y);
    b.voice_mode(VoiceMode::poly(8));
    b.build()
}

/// `y = x + again · y'`: explodes above 1, and stays there.
fn feedback() -> Arc<Patch> {
    let mut b = PatchBuilder::new("feedback");
    let again = b.param("again", 0.5, 0.0, 4.0);
    for side in ["left", "right"] {
        let x = b.input(side);
        let (before, back) = b.feedback(&format!("loop {side}"));
        let y = b.mul(before, again);
        let y = b.add(y, x);
        b.close(back, y);
        b.output(side, y);
    }
    b.build()
}

/// A limiter that looks ahead, and so comes late.
fn late() -> Arc<Patch> {
    let mut b = PatchBuilder::new("late");
    let (l, r) = (b.input("left"), b.input("right"));
    let k = b.kernel("limit", "limiter", Config { mode: 2, ..Default::default() }, &[("left", l), ("right", r)]);
    b.output("left", k.out("left"));
    b.output("right", k.out("right"));
    b.build()
}

/// A track with one note over eight beats.
fn long_note() -> (Project, u64, u64) {
    let mut p = Project::new("t", 120.0);
    let t = p.add_track("a", TrackKind::Instrument, 0.1);
    p.set_instrument(t, &gate());
    let c = p.add_notes(t, 0, 8 * PPQ, "c", vec![Note::new(0.0, 8.0, 60, 1.0)]);
    (p, t, c)
}

fn play(a: &mut AudioSide, frames: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
    a.process(&mut l, &mut r);
    l
}

fn last(a: &mut AudioSide) -> f32 {
    play(a, 4096)[4095]
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.004
}

#[test]
fn notes_end_when_an_edit_takes_them_away() {
    type Edit = Box<dyn Fn(&mut Project, u64, u64)>;
    let edits: Vec<(&str, Edit)> = vec![
        ("clip deleted", Box::new(|p, t, _| p.track_mut(t).unwrap().clips.clear())),
        ("clip muted", Box::new(|p, _, c| p.clip_mut(c).unwrap().muted = true)),
        ("clip moved", Box::new(|p, _, c| p.clip_mut(c).unwrap().start = 20 * PPQ)),
        ("clip shortened", Box::new(|p, _, c| p.clip_mut(c).unwrap().len = PPQ / 4)),
        ("transposed", Box::new(|p, _, c| p.clip_mut(c).unwrap().transpose = 5)),
        ("note deleted", Box::new(|p, _, c| p.clip_mut(c).unwrap().notes_mut().unwrap().clear())),
        ("note muted", Box::new(|p, _, c| p.clip_mut(c).unwrap().notes_mut().unwrap()[0].muted = true)),
    ];
    for (what, edit) in edits {
        let (mut p, t, c) = long_note();
        let (mut s, mut a) = Studio::new(SR, 0);
        s.sync(&p);
        s.play();
        assert!(near(play(&mut a, BEAT)[BEAT - 1], 0.25));
        edit(&mut p, t, c);
        s.sync(&p);
        assert!(near(last(&mut a), 0.0), "{what}: the note hangs");
    }
}

#[test]
fn edits_elsewhere_do_not_end_notes() {
    let (mut p, t, _) = long_note();
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.play();
    play(&mut a, BEAT);
    p.add_notes(t, 4 * PPQ, PPQ, "", vec![Note::new(0.0, 1.0, 72, 1.0)]);
    p.tempo[0].bpm = 100.0;
    s.sync(&p);
    let x = play(&mut a, 4096);
    assert!(x.iter().all(|x| near(*x, 0.25)));
}

#[test]
fn a_device_switched_off_forgets_its_notes() {
    let (mut p, t, _) = long_note();
    let d = p.track(t).unwrap().instrument.as_ref().unwrap().id;
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.play();
    play(&mut a, BEAT);
    p.device_mut(d).unwrap().bypass = true;
    s.sync(&p);
    assert!(near(last(&mut a), 0.0));
    s.stop();
    play(&mut a, 4096);
    p.device_mut(d).unwrap().bypass = false;
    s.sync(&p);
    assert!(near(last(&mut a), 0.0), "a note from before hangs");
}

#[test]
fn live_notes_end_on_the_track_where_they_began() {
    let (mut p, t, _) = long_note();
    let other = p.add_track("b", TrackKind::Instrument, 0.1);
    p.set_instrument(other, &gate());
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.set_live_target(t);
    let keys = s.live_sender();
    keys.send(Event::on(60, 1.0));
    assert!(near(last(&mut a), 0.25));
    s.set_live_target(other);
    keys.send(Event::off(60));
    assert!(near(last(&mut a), 0.0), "the key is up, the note hangs");
}

#[test]
fn held_keys_go_on_when_the_loop_starts_over() {
    let (mut p, t, c) = long_note();
    p.clip_mut(c).unwrap().notes_mut().unwrap()[0] = Note::new(0.5, 8.0, 48, 1.0);
    p.loop_on = true;
    p.loop_range = (0, PPQ);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.play();
    play(&mut a, 512);
    s.set_live_target(t);
    s.live_sender().send(Event::on(72, 1.0));
    let x = play(&mut a, 2 * BEAT);
    // Alone in the first half of the round, with the song's note in the second.
    for (beat, want) in [(0.25, 0.25), (0.75, 0.5), (1.25, 0.25), (1.75, 0.5)] {
        let got = x[(beat * BEAT as f64) as usize];
        assert!(near(got, want), "at {beat}: {got}, not {want}");
    }
}

#[test]
fn devices_come_back_after_blowing_up() {
    let (mut p, t, _) = long_note();
    let fx = p.add_insert(t, &feedback());
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.play();
    let calm = last(&mut a);
    assert!(near(calm, 0.5), "{calm}");
    p.device_mut(fx).unwrap().set("again", 4.0);
    s.sync(&p);
    let x = play(&mut a, 8192);
    assert!(x.iter().all(|x| x.is_finite()));
    p.device_mut(fx).unwrap().set("again", 0.5);
    s.sync(&p);
    play(&mut a, 8192);
    let after = last(&mut a);
    assert!(near(after, calm), "still {after}");
}

#[test]
fn stems_line_up_with_the_mix() {
    // Clicks on two tracks, one of them with a device that comes late, the
    // other late in the mix because of it.
    let mut p = Project::new("t", 120.0);
    let mut click = vec![0.0; 4000];
    click[0] = 0.5;
    p.samples.insert("click", Arc::new(Sample::mono("click", SR, click)));
    for i in 0..2 {
        let t = p.add_track("a", TrackKind::Audio, 0.0);
        let id = p.fresh_id();
        let audio = AudioClip { sample: "click".into(), fade_in: 0.0, ..Default::default() };
        let c = Clip { id, start: PPQ, len: PPQ, content: Content::Audio(audio), ..Default::default() };
        p.track_mut(t).unwrap().clips.push(Arc::new(c));
        if i == 0 {
            p.add_insert(t, &late());
        }
    }
    let r = render(&p, &RenderOptions { stems: true, helpers: 0, tail: 0.0, ..Default::default() }, |_| true);
    let peak = |x: &[f32]| (0..x.len()).max_by(|&a, &b| x[a].abs().total_cmp(&x[b].abs())).unwrap();
    assert_eq!(r.left.len(), 2 * BEAT);
    assert!(peak(&r.left).abs_diff(BEAT) <= 1);
    for (_, l, right) in &r.stems {
        assert_eq!((l.len(), right.len()), (r.left.len(), r.left.len()));
        assert!(peak(l).abs_diff(peak(&r.left)) <= 1, "{} but the mix at {}", peak(l), peak(&r.left));
    }
    // With nothing on the master, the stems add up to the mix.
    for i in 0..r.left.len() {
        let sum: f32 = r.stems.iter().map(|s| s.1[i]).sum();
        assert!((sum - r.left[i]).abs() < 1e-5, "at {i}: {sum} and {}", r.left[i]);
    }
}

#[test]
fn hundreds_of_tracks_are_all_heard() {
    let mut p = Project::new("t", 120.0);
    let gate = gate();
    for _ in 0..600 {
        let t = p.add_track("a", TrackKind::Instrument, 0.0);
        p.track_mut(t).unwrap().strip.gain_db = -55.0;
    }
    let t = p.add_track("last", TrackKind::Instrument, 0.0);
    p.set_instrument(t, &gate);
    p.add_notes(t, 0, PPQ, "", vec![Note::new(0.0, 1.0, 60, 1.0)]);
    let r = render(&p, &RenderOptions { helpers: 2, tail: 0.0, ..Default::default() }, |_| true);
    assert!(near(r.left[BEAT / 2], 0.25), "{}", r.left[BEAT / 2]);
}

#[test]
fn removing_a_bus_keeps_send_automation_with_its_send() {
    let mut p = Project::new("t", 120.0);
    let t = p.add_track("a", TrackKind::Instrument, 0.0);
    let (x, y) = (p.add_track("x", TrackKind::Bus, 0.0), p.add_track("y", TrackKind::Bus, 0.0));
    let track = p.track_mut(t).unwrap();
    for (to, gain) in [(x, -1.0), (y, -2.0)] {
        track.sends.push(Send { to, gain_db: gain, pre: false });
        let lane = track.sends.len() - 1;
        track.lane_mut(Target::Send(lane)).insert(Point::new(0.0, gain));
    }
    p.remove_track(x);
    let track = p.track(t).unwrap();
    assert_eq!((track.sends.len(), track.automation.len()), (1, 1));
    assert_eq!(track.lane(&Target::Send(0)).unwrap().points[0].value, -2.0);
}

#[test]
fn notes_are_recorded_where_they_were_heard() {
    let (p, t, _) = long_note();
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.set_live_target(t);
    s.record(true);
    s.play();
    // The sound card plays a buffer 100 ms after it was made.
    let mut now = 5.0;
    let mut buffer = |a: &mut AudioSide, frames: usize| {
        a.set_clock(now, now + 0.1);
        play(a, frames);
        now += frames as f64 / SR as f64;
    };
    for _ in 0..10 {
        buffer(&mut a, 480);
    }
    s.live_sender().send(Event::on(60, 1.0)); // before anything was heard
    for _ in 0..50 {
        buffer(&mut a, 480);
    }
    s.live_sender().send(Event::off(60));
    buffer(&mut a, 480);
    let r = s.recorded();
    let seconds: Vec<f64> = r.iter().map(|r| r.tick / PPQ as f64 * 0.5).collect();
    assert!(seconds[0].abs() < 1e-9 && (seconds[1] - 0.5).abs() < 0.011, "{seconds:?}");
    // Song time 0 left the speakers at 5.1 s.
    assert!((s.heard_from().unwrap() - 5.1).abs() < 1e-6, "{:?}", s.heard_from());
}

#[test]
fn a_burst_of_rewiring_ends_with_the_last_version() {
    let (mut p, t, _) = long_note();
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.play();
    play(&mut a, 512);
    let device = p.track(t).unwrap().instrument.as_ref().unwrap().id;
    // Dragging a part's value between two buffers of the sound card.
    for i in 1..=20 {
        let mut b = PatchBuilder::new("dc");
        let l = b.konst(i as f32 * 0.02);
        b.output("left", l);
        p.device_mut(device).unwrap().patch = b.build();
        s.sync(&p);
    }
    assert_eq!(s.error(device), None);
    play(&mut a, 512);
    while s.behind() {
        s.sync(&p);
        play(&mut a, 512);
    }
    assert!(near(last(&mut a), 0.4));
}

#[test]
fn a_tail_without_end_fades_out() {
    let (mut p, t, c) = long_note();
    p.clip_mut(c).unwrap().notes_mut().unwrap()[0].len = PPQ;
    p.clip_mut(c).unwrap().len = PPQ;
    let d = p.add_insert(t, &feedback());
    p.device_mut(d).unwrap().params.insert("again".into(), 1.0);
    let r = render(&p, &RenderOptions { tail: 2.0, stems: true, helpers: 0, ..Default::default() }, |_| true);
    assert_eq!(r.left.len(), 3 * BEAT + 2 * BEAT);
    for x in [&r.left, &r.stems[0].1] {
        // It grew without end, too, and was held down for that.
        assert!((x[2 * BEAT].abs() - 0.2).abs() < 0.05 && x.last().unwrap().abs() < 1e-3);
        assert!((x[x.len() - 2400] / x[2 * BEAT] - 0.05).abs() < 0.01);
    }
}

#[test]
fn odd_songs_play() {
    let mut p = Project::new("", 999.0);
    let quick = |p: &Project| render(p, &RenderOptions { tail: 0.2, helpers: 1, ..Default::default() }, |_| true);
    // Nothing at all.
    assert!(quick(&p).peak() == 0.0);
    let t = p.add_track(&"\u{1F3B9}名".repeat(5000), TrackKind::Instrument, 0.1);
    assert!(quick(&p).peak() == 0.0);
    p.set_instrument(t, &gate());
    let n = |start: Tick, len: Tick, key: u8| Note { start, len, key, vel: 1.0, ..Default::default() };
    let notes = vec![n(0, PPQ, 0), n(0, PPQ, 127), n(-5 * PPQ, PPQ * 2, 60), n(1 << 45, 1, 60), n(PPQ, 0, 61), n(PPQ, 1, 62)];
    p.add_notes(t, 0, 4 * PPQ, "", notes);
    // Keys at the ends of the range sound, and end.
    let r = quick(&p);
    assert!(near(r.left[1000], 0.5), "{}", r.left[1000]);
    assert!(near(*r.left.last().unwrap(), 0.0));
    // Clips of no length, before the song, and beyond all reason.
    for (start, len) in [(0, 0), (-9 * PPQ, PPQ), (-PPQ, 2 * PPQ), (0, -5)] {
        let id = p.add_notes(t, start, len, "", vec![n(0, PPQ, 60)]);
        for l in [None, Some(0), Some(-3), Some(1)] {
            p.clip_mut(id).unwrap().loop_len = l;
            assert!(quick(&p).peak().is_finite());
        }
    }
    // Loops of nothing, tempos of nothing.
    for (range, bpm) in [((0, 0), 1.0), ((PPQ, 0), 0.0), ((0, 1), -5.0), ((-4, 4), 1e9)] {
        (p.loop_range, p.loop_on) = (range, true);
        p.tempo[0].bpm = bpm;
        let (mut s, mut a) = Studio::new(SR, 0);
        s.sync(&p);
        s.play();
        assert!(play(&mut a, BEAT).iter().all(|x| x.is_finite()), "{range:?} {bpm}");
        s.seek(-100);
        play(&mut a, 512);
        s.seek(1 << 40);
        assert!(play(&mut a, 512).iter().all(|x| x.is_finite()));
    }
}

#[test]
fn tracks_that_hear_each_other_do_not_blow_up() {
    // The app doesn't offer this, but a file may say it.
    let (mut p, t, _) = long_note();
    let (a, b) = (p.add_track("a", TrackKind::Bus, 0.0), p.add_track("b", TrackKind::Bus, 0.0));
    p.track_mut(t).unwrap().output = Some(a);
    p.track_mut(a).unwrap().output = Some(b);
    p.track_mut(b).unwrap().sends.push(Send { to: a, gain_db: 6.0, pre: true });
    p.track_mut(b).unwrap().sends.push(Send { to: b, gain_db: 6.0, pre: false });
    p.track_mut(b).unwrap().sends.push(Send { to: 777, gain_db: 0.0, pre: false });
    p.track_mut(MASTER).unwrap().output = Some(b);
    let r = render(&p, &RenderOptions { tail: 0.5, ..Default::default() }, |_| true);
    assert!(r.peak() < 2.0, "{}", r.peak());
}

/// One input pair and a side chain: what comes in goes out, plus the side.
fn sidechained() -> Arc<Patch> {
    let mut b = PatchBuilder::new("side");
    let x = [b.input("left"), b.input("right")];
    let side = [b.input("side l"), b.input("side r")];
    for (i, name) in ["left", "right"].into_iter().enumerate() {
        let y = b.add(x[i], side[i]);
        b.output(name, y);
    }
    b.build()
}

#[test]
fn a_side_chain_never_silences_a_track() {
    // Listening to the bus the track itself plays into can't work, but it
    // must not cost the track its place in the mix.
    let (mut p, t, _) = long_note();
    let bus = p.add_track("bus", TrackKind::Bus, 0.0);
    p.track_mut(t).unwrap().output = Some(bus);
    let d = p.add_insert(t, &sidechained());
    p.device_mut(d).unwrap().sidechain = Some(bus);
    let quick = |p: &Project| render(p, &RenderOptions { tail: 0.0, helpers: 0, ..Default::default() }, |_| true).left[BEAT];
    assert!(near(quick(&p), 0.25), "{}", quick(&p));
    // Two tracks that listen to each other: both are still heard.
    let (mut p, t, _) = long_note();
    let u = p.add_track("b", TrackKind::Instrument, 0.0);
    for (a, b) in [(t, u), (u, t)] {
        let d = p.add_insert(a, &sidechained());
        p.device_mut(d).unwrap().sidechain = Some(b);
    }
    assert!(near(quick(&p), 0.25), "{}", quick(&p));
}

#[test]
fn side_chains_that_would_loop_are_known_beforehand() {
    let (mut p, t, _) = long_note();
    let bus = p.add_track("bus", TrackKind::Bus, 0.0);
    let far = p.add_track("far", TrackKind::Bus, 0.0);
    let u = p.add_track("b", TrackKind::Instrument, 0.0);
    p.track_mut(t).unwrap().output = Some(bus);
    p.track_mut(bus).unwrap().sends.push(Send { to: far, gain_db: 0.0, pre: false });
    let d = p.add_insert(t, &sidechained());
    let m = p.add_insert(MASTER, &sidechained());
    let loops = |p: &Project, d: u64| [t, bus, far, u].map(|from| side_chain_loops(p, d, from));
    assert_eq!(loops(&p, d), [true, true, true, false]);
    assert_eq!(loops(&p, m), [false; 4]);
    // Another track listens to this one: now that one is out, too. What the
    // device itself listens to doesn't matter.
    let e = p.add_insert(u, &sidechained());
    p.device_mut(e).unwrap().sidechain = Some(t);
    p.device_mut(d).unwrap().sidechain = Some(u);
    p.device_mut(m).unwrap().sidechain = Some(u);
    assert_eq!(loops(&p, m), [false; 4]);
    p.device_mut(d).unwrap().sidechain = None;
    assert_eq!(loops(&p, d), [true; 4]);
}

#[test]
fn a_song_sounds_the_same_at_every_rate_and_buffer_size() {
    let (mut p, t, _) = long_note();
    p.add_insert(t, &late());
    for sr in [8_000.0, 22_050.0, 44_100.0, 96_000.0, 192_000.0] {
        let (mut s, mut a) = Studio::new(sr, 0);
        s.sync(&p);
        s.play();
        let whole = play(&mut a, sr as usize);
        let second = whole[sr as usize - 1];
        assert!(second.is_finite() && second > 0.1, "{sr}: {second}");
        let (mut s, mut a) = Studio::new(sr, 0);
        s.sync(&p);
        s.play();
        let mut parts = Vec::new();
        for n in [1, 7, 64, 1000, 4096, 9000].iter().cycle() {
            parts.extend(play(&mut a, *n));
            if parts.len() >= whole.len() {
                break;
            }
        }
        let worst = whole.iter().zip(&parts).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(worst < 0.02, "{sr}: {worst}");
    }
}

/// A device that is switched off can be rewired as often as one likes, and
/// is up to date when it is switched on again.
#[test]
fn edits_reach_a_device_that_is_switched_off() {
    let (mut p, t, _) = long_note();
    let d = p.add_insert(t, &feedback());
    p.device_mut(d).unwrap().bypass = true;
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.play();
    play(&mut a, 4096);
    for i in 0..40 {
        let mut b = PatchBuilder::new(format!("v{i}"));
        let gain = b.konst(i as f32 * 0.01);
        for side in ["left", "right"] {
            let x = b.input(side);
            let y = b.mul(x, gain);
            b.output(side, y);
        }
        p.device_mut(d).unwrap().patch = b.build();
        s.sync(&p);
        play(&mut a, 512);
        assert!(!s.behind(), "edit {i} is stuck");
    }
    p.device_mut(d).unwrap().bypass = false;
    s.sync(&p);
    assert!(near(last(&mut a), 0.25 * 0.39));
}

/// A bug in one part must not take the song down with it: neither the sound
/// of the other tracks nor whoever waits for the end of the buffer.
#[test]
fn a_device_that_panics_is_switched_off_and_the_rest_plays_on() {
    for helpers in [0, 2] {
        let mut p = Project::new("t", 120.0);
        let mut tracks = Vec::new();
        for _ in 0..4 {
            let t = p.add_track("a", TrackKind::Instrument, 0.1);
            p.set_instrument(t, &gate());
            p.add_notes(t, 0, 8 * PPQ, "c", vec![Note::new(0.0, 8.0, 60, 0.8)]);
            tracks.push(t);
        }
        let fx = p.add_insert(tracks[1], &feedback());
        let (mut s, mut a) = Studio::new(SR, helpers);
        s.sync(&p);
        s.play();
        play(&mut a, 512);
        a.sabotage(fx);
        play(&mut a, 512);
        // An effect that is gone lets the sound through.
        assert!(near(last(&mut a), 1.0));
        s.collect();
        assert_eq!(s.crashed(), [fx]);
        assert!(s.error(fx).is_some() && s.crashed().is_empty());
        let voice = p.track(tracks[0]).unwrap().instrument.as_ref().unwrap().id;
        a.sabotage(voice);
        assert!(near(last(&mut a), 0.75));
        // Edited, it gets another chance.
        let patch = Patch { name: "better".into(), ..(*gate()).clone() };
        p.device_mut(voice).unwrap().patch = Arc::new(patch);
        s.sync(&p);
        play(&mut a, 512);
        s.live(tracks[0], Event::on(60, 1.0));
        assert!(near(last(&mut a), 1.0));
        assert_eq!(s.error(voice), None);
    }
}

/// Another patch in the same place, as when a sound is swapped or another
/// song is opened: knobs nobody has touched stand where the new one has them.
#[test]
fn untouched_knobs_follow_the_patch() {
    let (mut p, t, _) = long_note();
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.play();
    assert!(near(last(&mut a), 0.25));
    let mut other = (*gate()).clone();
    for n in &mut other.nodes {
        if let innards_engine::NodeKind::Prim(innards_engine::Prim::Param(k)) = &mut n.kind {
            k.default = 0.75;
        }
    }
    let d = p.track(t).unwrap().instrument.as_ref().unwrap().id;
    p.device_mut(d).unwrap().patch = Arc::new(other);
    s.sync(&p);
    assert!(near(last(&mut a), 0.75), "{}", last(&mut a));
}

/// Edits faster than the audio thread takes them: the last one counts, with
/// everything that hangs on it.
#[test]
fn automation_finds_a_knob_that_came_late() {
    let (mut p, t, _) = long_note();
    let d = p.track(t).unwrap().instrument.as_ref().unwrap().id;
    p.track_mut(t).unwrap().lane_mut(Target::Param { device: d, name: "k11".into() }).insert(Point::new(0.0, 0.125));
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.play();
    for i in 0..12 {
        let mut b = PatchBuilder::new("gate");
        let k = b.param(&format!("k{i}"), 0.5, 0.0, 1.0);
        b.output("left", k);
        b.output("right", k);
        p.device_mut(d).unwrap().patch = b.build();
        s.sync(&p);
    }
    assert!(s.behind());
    play(&mut a, 512);
    s.sync(&p);
    assert!(!s.behind());
    assert!(near(last(&mut a), 0.125), "{}", last(&mut a));
}

#[test]
fn another_song_starts_with_nothing_of_the_last_one() {
    let (mut p, t, _) = long_note();
    let fx = p.add_insert(t, &feedback());
    p.device_mut(fx).unwrap().set("again", 1.0);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.play();
    play(&mut a, SR as usize);
    s.stop();
    play(&mut a, 512);
    // A loop that never dies away, held down by the ear protection.
    let rings = last(&mut a);
    assert!(rings > 0.1, "{rings}");
    let (mut p, t, c) = long_note();
    assert_eq!(p.add_insert(t, &feedback()), fx);
    // The same endless loop, with nothing to feed it.
    p.device_mut(fx).unwrap().set("again", 1.0);
    p.track_mut(t).unwrap().clips.retain(|x| x.id != c);
    s.forget();
    s.sync(&p);
    s.seek(0);
    play(&mut a, 4096);
    assert_eq!(last(&mut a), 0.0);
}
