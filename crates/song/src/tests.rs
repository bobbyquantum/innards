use std::sync::Arc;

use innards_dsp::Sample;
use innards_engine::{Event, Patch, PatchBuilder, VoiceMode};

use crate::model::*;
use crate::*;

const SR: f32 = 48_000.0;
/// One beat at 120 bpm.
const BEAT: usize = 24_000;

/// Outputs `level` while any note is held.
fn gate() -> Arc<Patch> {
    let mut b = PatchBuilder::new("gate");
    let g = b.voice_gate();
    let g = b.voice_sum(g);
    let l = b.param("level", 0.25, 0.0, 1.0);
    let y = b.mul(g, l);
    b.output("left", y);
    b.output("right", y);
    b.voice_mode(VoiceMode::poly(4));
    b.build()
}

/// Constant tone generator that never stops: `level`.
fn dc() -> Arc<Patch> {
    let mut b = PatchBuilder::new("dc");
    let l = b.param("level", 0.25, -1.0, 1.0);
    b.output("left", l);
    b.output("right", l);
    b.build()
}

fn gain_fx() -> Arc<Patch> {
    let mut b = PatchBuilder::new("gain");
    let (l, r) = (b.input("left"), b.input("right"));
    let k = b.param("amount", 2.0, 0.0, 4.0);
    let (l, r) = (b.mul(l, k), b.mul(r, k));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

/// Replaces its input by the side chain.
fn side_fx() -> Arc<Patch> {
    let mut b = PatchBuilder::new("side");
    for n in ["left", "right"] {
        b.input(n);
    }
    let (l, r) = (b.input("side l"), b.input("side r"));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

fn song(notes: Vec<Note>) -> (Project, u64) {
    let mut p = Project::new("t", 120.0);
    let t = p.add_track("a", TrackKind::Instrument, 0.1);
    p.set_instrument(t, &gate());
    p.add_notes(t, 0, 4 * PPQ, "c", notes);
    (p, t)
}

fn bounce(p: &Project) -> Rendered {
    let r = render(p, &RenderOptions { tail: 0.0, ..Default::default() }, |_| true);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    r
}

/// Where the signal goes from silent to sounding.
fn onsets(x: &[f32]) -> Vec<usize> {
    (0..x.len()).filter(|&i| x[i] > 0.01 && (i == 0 || x[i - 1] <= 0.01)).collect()
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.004
}

#[test]
fn tempo_changes_map_both_ways() {
    let m = TempoMap::new(&[
        TempoPoint::new(0, 120.0),
        TempoPoint::new(4 * PPQ, 60.0),
        TempoPoint::new(8 * PPQ, 240.0),
    ]);
    assert_eq!(m.seconds((4 * PPQ) as f64), 2.0);
    assert_eq!(m.seconds((8 * PPQ) as f64), 6.0);
    assert_eq!(m.bpm_at((5 * PPQ) as f64), 60.0);
    for t in [0.0, 100.5, 3840.0, 5000.0, 7680.0, 20_000.0] {
        assert!((m.tick(m.seconds(t)) - t).abs() < 1e-6);
    }
}

#[test]
fn tempo_glides_evenly_to_the_next_point() {
    let mut p = [TempoPoint::new(0, 60.0), TempoPoint::new(8 * PPQ, 120.0), TempoPoint::new(12 * PPQ, 90.0)];
    p[0].glide = true;
    // Nothing comes after the last one.
    p[2].glide = true;
    let m = TempoMap::new(&p);
    assert_eq!([0, 4 * PPQ, 8 * PPQ, 10 * PPQ, 90 * PPQ].map(|t| m.bpm_at(t as f64)), [60.0, 90.0, 120.0, 120.0, 90.0]);
    // Beats at a steadily growing speed: 8 * ln(2) seconds.
    assert!((m.seconds((8 * PPQ) as f64) - 8.0 * 2f64.ln()).abs() < 0.04, "{}", m.seconds((8 * PPQ) as f64));
    for t in [0.0, 100.5, 3840.0, 5000.0, 7680.0, 20_000.0] {
        assert!((m.tick(m.seconds(t)) - t).abs() < 1e-6);
    }
    // Files without a glide look as before.
    let text = |p: &TempoPoint| ron::to_string(p).unwrap();
    assert_eq!(text(&p[1]), "(tick:7680,bpm:120.0)");
    assert!(ron::from_str::<TempoPoint>(&text(&p[0])).unwrap().glide);
}

#[test]
fn clips_loop_offset_and_cut_their_notes() {
    let mut c = Clip { start: beats(8.0), len: beats(5.0), offset: beats(1.0), loop_len: Some(beats(2.0)), ..Default::default() };
    c.content = Content::Notes(Arc::new(vec![Note::new(0.0, 0.5, 60, 1.0), Note::new(1.5, 4.0, 62, 1.0)]));
    let got: Vec<_> = c.sounding().iter().map(|s| (s.0 as f64 / 960.0, s.1 as f64 / 960.0, s.2)).collect();
    // Content runs from beat 1 to 6, repeating every 2.
    assert_eq!(got, [(8.5, 9.0, 1), (9.0, 9.5, 0), (10.5, 11.0, 1), (11.0, 11.5, 0), (12.5, 13.0, 1)]);
}

#[test]
fn notes_land_on_the_exact_sample() {
    let (p, _) = song(vec![Note::new(0.0, 0.5, 60, 1.0), Note::new(1.0, 0.25, 60, 1.0), Note::new(2.123, 0.5, 64, 1.0)]);
    let r = bounce(&p);
    assert_eq!(r.left.len(), 4 * BEAT);
    let want = [0usize, BEAT, (beats(2.123) as f64 / PPQ as f64 * BEAT as f64) as usize];
    let got = onsets(&r.left);
    assert_eq!(got.len(), 3, "{got:?}");
    for (g, w) in got.iter().zip(want) {
        assert!(g.abs_diff(w) <= 1, "{g} vs {w}");
    }
    assert!(near(r.left[1000], 0.25) && r.left[BEAT / 2 + 10] == 0.0);
}

#[test]
fn helper_threads_do_not_change_the_sound() {
    let (mut p, t) = song((0..32).map(|i| Note::new(i as f64 / 8.0, 0.1, 50 + i as u8, 0.7)).collect());
    let bus = p.add_track("bus", TrackKind::Bus, 0.5);
    p.add_insert(bus, &gain_fx());
    for i in 0..6 {
        let mut copy = (**p.track(t).unwrap()).clone();
        copy.id = p.fresh_id();
        copy.output = (i % 2 == 0).then_some(bus);
        copy.instrument = Some(p.make_device(&gate()));
        copy.strip.gain_db = -12.0;
        p.tracks.push(Arc::new(copy));
    }
    let opt = |helpers| RenderOptions { helpers, tail: 0.0, ..Default::default() };
    let (a, b) = (render(&p, &opt(0), |_| true), render(&p, &opt(4), |_| true));
    assert!(a.left == b.left && a.right == b.right);
    assert!(a.left.iter().any(|x| *x > 0.1));
}

#[test]
fn tracks_are_handed_out_by_how_much_waits_for_them() {
    let (mut p, t) = song(vec![Note::new(0.0, 4.0, 60, 1.0)]);
    let last = p.add_track("alone", TrackKind::Instrument, 0.0);
    let bus = p.add_track("bus", TrackKind::Bus, 0.5);
    p.add_insert(bus, &gain_fx());
    p.track_mut(t).unwrap().output = Some(bus);
    let (mut s, mut a) = Studio::new(SR, 2);
    s.sync(&p);
    s.play();
    for _ in 0..20 {
        play(&mut a, 512);
        let jobs: Vec<_> = a.jobs().map(|(id, deps, _)| (id, deps.to_vec())).collect();
        let order = a.order().to_vec();
        let turn = |job: usize| order.iter().position(|o| *o == job).expect("everyone has a turn");
        assert_eq!(order.len(), jobs.len());
        for (i, (_, deps)) in jobs.iter().enumerate() {
            assert!(deps.iter().all(|d| turn(*d) < turn(i)), "{order:?}");
        }
        assert!(jobs.iter().any(|(id, _)| *id == last));
    }
}

#[test]
fn faders_buses_sends_mute_and_solo() {
    let mut p = Project::new("t", 120.0);
    let a = p.add_track("a", TrackKind::Instrument, 0.0);
    let b = p.add_track("b", TrackKind::Instrument, 0.0);
    let bus = p.add_track("bus", TrackKind::Bus, 0.0);
    for t in [a, b] {
        p.set_instrument(t, &dc());
        p.add_notes(t, 0, PPQ, "", vec![]);
    }
    p.add_insert(bus, &gain_fx());
    let end = |p: &Project| bounce(p).left[BEAT - 1];
    assert!(near(end(&p), 0.5));
    p.track_mut(a).unwrap().output = Some(bus);
    assert!(near(end(&p), 0.75), "a doubled by the bus");
    p.track_mut(b).unwrap().sends.push(Send { to: bus, gain_db: -6.0206, pre: false });
    assert!(near(end(&p), 1.0), "b dry + b at half through the bus");
    p.track_mut(b).unwrap().strip.gain_db = -6.0206;
    assert!(near(end(&p), 0.75), "post-fader send follows the fader");
    p.track_mut(b).unwrap().sends[0].pre = true;
    assert!(near(end(&p), 0.875), "pre-fader send doesn't");
    p.track_mut(b).unwrap().sends.clear();
    p.track_mut(a).unwrap().strip.solo = true;
    assert!(near(end(&p), 0.5), "soloed track is heard through its bus");
    p.track_mut(a).unwrap().strip.solo = false;
    p.track_mut(a).unwrap().strip.mute = true;
    assert!(near(end(&p), 0.125));
    p.track_mut(b).unwrap().strip = Strip { pan: 1.0, ..Default::default() };
    let r = bounce(&p);
    assert!(r.left[BEAT - 1].abs() < 1e-3 && near(r.right[BEAT - 1], 0.25 * 2f32.sqrt()));
}

#[test]
fn soloing_a_bus_keeps_what_is_sent_to_it() {
    // Two tracks of 0.25 that are heard dry, the first also in `echo` at
    // half, and that in `hall`.
    let mut p = Project::new("t", 120.0);
    let [a, b] = ["a", "b"].map(|n| p.add_track(n, TrackKind::Instrument, 0.0));
    let [echo, hall, drums] = ["echo", "hall", "drums"].map(|n| p.add_track(n, TrackKind::Bus, 0.0));
    for t in [a, b] {
        p.set_instrument(t, &dc());
        p.add_notes(t, 0, PPQ, "", vec![]);
    }
    p.track_mut(b).unwrap().output = Some(drums);
    let half = |to, pre| Send { to, gain_db: -6.0206, pre };
    p.track_mut(a).unwrap().sends.push(half(echo, false));
    p.track_mut(echo).unwrap().sends.push(half(hall, true));
    let end = |p: &Project| bounce(p).left[BEAT - 1];
    let solo = |p: &mut Project, t| p.tracks.iter().map(|t| t.id).collect::<Vec<_>>().into_iter().for_each(|i| {
        p.track_mut(i).unwrap().strip.solo = i == t;
    });
    assert!(near(end(&p), 0.25 + 0.25 + 0.125 + 0.0625));
    for (soloed, heard) in [(echo, 0.1875), (hall, 0.0625), (drums, 0.25), (a, 0.4375), (b, 0.25)] {
        solo(&mut p, soloed);
        assert!(near(end(&p), heard), "{soloed}: {} instead of {heard}", end(&p));
    }
    // Muted is muted, and a send that leads elsewhere is not opened.
    solo(&mut p, drums);
    p.track_mut(a).unwrap().sends.push(half(drums, true));
    assert!(near(end(&p), 0.375), "{}", end(&p));
    p.track_mut(a).unwrap().strip.mute = true;
    assert!(near(end(&p), 0.25), "{}", end(&p));
}

#[test]
fn routing_loops_are_harmless() {
    let mut p = Project::new("t", 120.0);
    let a = p.add_track("a", TrackKind::Bus, 0.0);
    let b = p.add_track("b", TrackKind::Bus, 0.0);
    p.track_mut(a).unwrap().output = Some(b);
    assert_eq!(p.valid_outputs(b), Vec::<u64>::new());
    p.track_mut(b).unwrap().output = Some(a);
    p.track_mut(b).unwrap().sends.push(Send { to: b, gain_db: 0.0, pre: false });
    p.add_notes(a, 0, PPQ, "", vec![]);
    bounce(&p);
    // A ring that never reaches the master, and a side chain from it.
    p.track_mut(a).unwrap().output = Some(a);
    let fx = p.add_insert(a, &side_fx());
    p.device_mut(fx).unwrap().sidechain = Some(MASTER);
    assert!(side_chain_loops(&p, fx, MASTER));
    let o = RenderOptions { tail: 0.0, helpers: 0, ..Default::default() };
    render(&p, &o, |_| true);
}

#[test]
fn side_chain_hears_the_other_track() {
    let mut p = Project::new("t", 120.0);
    let a = p.add_track("a", TrackKind::Instrument, 0.0);
    let d = p.set_instrument(a, &dc());
    p.device_mut(d).unwrap().set("level", 0.4);
    p.track_mut(a).unwrap().strip.gain_db = -100.0;
    let b = p.add_track("b", TrackKind::Audio, 0.0);
    let fx = p.add_insert(b, &side_fx());
    p.add_notes(a, 0, PPQ, "", vec![]);
    assert!(bounce(&p).left[BEAT - 1].abs() < 1e-4);
    p.device_mut(fx).unwrap().sidechain = Some(a);
    assert!(near(bounce(&p).left[BEAT - 1], 0.4));
    p.device_mut(fx).unwrap().bypass = true;
    assert!(bounce(&p).left[BEAT - 1].abs() < 1e-4);
}

#[test]
fn automation_moves_faders_and_knobs() {
    let mut p = Project::new("t", 120.0);
    let a = p.add_track("a", TrackKind::Instrument, 0.0);
    let d = p.set_instrument(a, &dc());
    p.add_notes(a, 0, 4 * PPQ, "", vec![]);
    let t = p.track_mut(a).unwrap();
    let l = t.lane_mut(Target::Param { device: d, name: "level".into() });
    l.insert(Point::new(3.0, 0.8));
    l.insert(Point::new(1.0, 0.2));
    let r = bounce(&p);
    let at = |x: f64| r.left[(x * BEAT as f64) as usize];
    assert!(near(at(0.5), 0.2) && (at(2.0) - 0.5).abs() < 0.02 && near(at(3.9), 0.8), "{} {} {}", at(0.5), at(2.0), at(3.9));

    let t = p.track_mut(a).unwrap();
    t.automation.clear();
    let l = t.lane_mut(Target::Gain);
    l.insert(Point { hold: true, ..Point::new(0.0, 0.0) });
    l.insert(Point::new(2.0, -60.0));
    let r = bounce(&p);
    assert!(near(r.left[2 * BEAT - 500], 0.25) && r.left[2 * BEAT + 8000].abs() < 1e-3);
}

fn play(a: &mut AudioSide, frames: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
    a.process(&mut l, &mut r);
    l
}

#[test]
fn automation_moves_the_players_hands() {
    let hands = || {
        let mut b = PatchBuilder::new("hands");
        let (w, n, k) = (b.mod_wheel(), b.voice_note(), b.konst(0.01));
        let n = b.mul(n, k);
        let n = b.voice_sum(n);
        b.output("left", w);
        b.output("right", n);
        b.build()
    };
    let mut p = Project::new("t", 120.0);
    let a = p.add_track("a", TrackKind::Instrument, 0.0);
    p.set_instrument(a, &hands());
    p.add_notes(a, 0, 4 * PPQ, "", vec![Note::new(0.0, 4.0, 60, 1.0)]);
    let t = p.track_mut(a).unwrap();
    t.lane_mut(Target::Wheel).points = vec![Point::new(0.0, 0.0), Point::new(2.0, 1.0)];
    t.lane_mut(Target::Bend).points = vec![Point::new(0.0, 0.0), Point::new(2.0, 0.0), Point::new(3.0, 12.0)];
    let r = bounce(&p);
    let at = |x: &[f32], beat: f64| x[(beat * BEAT as f64) as usize];
    assert!((at(&r.left, 1.0) - 0.5).abs() < 0.02 && near(at(&r.left, 3.0), 1.0), "{} {}", at(&r.left, 1.0), at(&r.left, 3.0));
    let (before, after) = (at(&r.right, 1.0), at(&r.right, 3.8));
    assert!((after - before - 0.12).abs() < 1e-3, "{before} {after}");
}

#[test]
fn looping_repeats_seamlessly() {
    let (mut p, _) = song(vec![Note::new(0.0, 0.25, 60, 1.0)]);
    p.loop_on = true;
    p.loop_range = (0, PPQ);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.play();
    let x: Vec<f32> = (0..200).flat_map(|_| play(&mut a, 500)).collect();
    let got = onsets(&x);
    assert_eq!(got.len(), 5, "{got:?}");
    for (i, g) in got.iter().enumerate() {
        assert!(g.abs_diff(i * BEAT) <= 1, "{got:?}");
    }
    assert!(s.playing() && s.position() < PPQ as f64);
}

#[test]
fn seeking_into_a_note_picks_it_up_and_stop_releases_it() {
    let (p, _) = song(vec![Note::new(0.0, 4.0, 60, 1.0)]);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.seek(2 * PPQ);
    s.play();
    assert!(near(play(&mut a, 4096)[4000], 0.25));
    s.stop();
    assert!(play(&mut a, 4096)[4000].abs() < 1e-4);
    assert!(!s.playing());
}

#[test]
fn edits_while_playing_leave_other_tracks_alone() {
    let (mut p, t) = song(vec![Note::new(0.0, 4.0, 60, 1.0)]);
    let (mut s, mut a) = Studio::new(SR, 2);
    s.sync(&p);
    s.play();
    play(&mut a, 4096);
    // Add tracks, change notes, insert and remove an effect: the held note
    // must never drop out.
    type Edit = Box<dyn Fn(&mut Project)>;
    let steps: Vec<Edit> = vec![
        Box::new(|p| {
            let n = p.add_track("new", TrackKind::Instrument, 0.0);
            p.set_instrument(n, &gate());
        }),
        Box::new(move |p| {
            let c = p.track(t).unwrap().clips[0].id;
            p.clip_mut(c).unwrap().notes_mut().unwrap().push(Note::new(3.0, 1.0, 70, 0.5));
        }),
        Box::new(move |p| {
            let fx = p.add_insert(t, &gain_fx());
            p.device_mut(fx).unwrap().set("amount", 1.0);
        }),
        Box::new(move |p| {
            p.track_mut(t).unwrap().inserts.clear();
        }),
        Box::new(|p| p.tracks.truncate(1)),
    ];
    for (i, f) in steps.iter().enumerate() {
        f(&mut p);
        s.sync(&p);
        let x = play(&mut a, 2048);
        assert!(x.iter().all(|v| near(*v, 0.25)), "step {i}: {:?}", x.iter().find(|v| !near(**v, 0.25)));
    }
    s.sync(&p);
}

#[test]
fn live_notes_play_and_record() {
    let (p, t) = song(vec![]);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.set_live_target(t);
    let live = s.live_sender();
    assert!(live.send(Event::on(60, 1.0)));
    assert!(near(play(&mut a, 2048)[2000], 0.25), "plays while stopped");
    live.send(Event::off(60));
    s.record(true);
    s.play();
    play(&mut a, BEAT);
    live.send(Event::on(64, 0.5));
    play(&mut a, 64);
    let r = s.recorded();
    assert_eq!(r.len(), 1);
    assert!(r[0].track == t && (r[0].tick - PPQ as f64).abs() < 1.0, "{r:?}");
}

/// Where the metronome clicks: loud after silence.
fn clicks(x: &[f32]) -> Vec<usize> {
    (0..x.len()).filter(|&i| x[i].abs() > 0.01 && x[i.saturating_sub(400)..i].iter().all(|v| v.abs() <= 0.01)).collect()
}

#[test]
fn a_song_can_be_counted_in() {
    // From the second bar, two bars early.
    let (mut p, t) = song(vec![]);
    p.add_notes(t, 4 * PPQ, 4 * PPQ, "", vec![Note::new(0.0, 1.0, 60, 1.0)]);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.seek(4 * PPQ);
    s.play_after(8 * PPQ);
    let x = play(&mut a, 8 * BEAT);
    let at = clicks(&x);
    assert_eq!(at.len(), 8, "{at:?}");
    assert!(at.iter().enumerate().all(|(i, c)| c.abs_diff(i * BEAT) < 20), "{at:?}");
    assert!(s.playing() && s.counting().is_none());
    assert_eq!(s.position(), (4 * PPQ) as f64);
    // The song starts on the very sample, and without the metronome.
    let x = play(&mut a, BEAT);
    assert!(near(x[200], 0.25) && near(x[BEAT - 10], 0.25), "{} {}", x[200], x[BEAT - 10]);
    // Stopping in the middle of a count is the end of it.
    s.stop();
    s.seek(0);
    s.play_after(4 * PPQ);
    play(&mut a, BEAT);
    assert!((s.counting().unwrap() - 3.0 * PPQ as f64).abs() < 30.0);
    s.stop();
    let x = play(&mut a, 4 * BEAT);
    assert!(x[4096..].iter().all(|v| *v == 0.0) && s.counting().is_none() && !s.playing());
}

#[test]
fn what_is_played_a_little_early_belongs_to_the_first_beat() {
    let (p, t) = song(vec![]);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.set_live_target(t);
    let live = s.live_sender();
    s.record(true);
    s.seek(4 * PPQ);
    s.play_after(4 * PPQ);
    // For practice, in the second beat of the count.
    play(&mut a, BEAT);
    live.send(Event::on(50, 0.5));
    play(&mut a, BEAT / 2);
    live.send(Event::off(50));
    // One key a tenth of a second early and held, one short.
    play(&mut a, 2 * BEAT + BEAT / 2 - 4800);
    live.send(Event::on(60, 1.0));
    live.send(Event::on(64, 1.0));
    play(&mut a, 2400);
    live.send(Event::off(64));
    let x = play(&mut a, BEAT);
    assert!(near(x[BEAT - 10], 0.25), "a held key sounds on when the song starts: {}", x[BEAT - 10]);
    live.send(Event::off(60));
    play(&mut a, 2048);
    let struck: Vec<_> = s.recorded().into_iter().filter(|r| matches!(r.event, Event::NoteOn { .. })).collect();
    assert_eq!(struck.iter().map(|r| r.tick).collect::<Vec<_>>(), [(4 * PPQ) as f64; 2]);
    // The short one stays as long as it was.
    s.stop();
    s.seek(4 * PPQ);
    s.play_after(PPQ);
    play(&mut a, BEAT - 2048);
    live.send(Event::on(64, 1.0));
    play(&mut a, 1024);
    live.send(Event::off(64));
    play(&mut a, 1024);
    let r = s.recorded();
    let long = (1024.0 / BEAT as f64) * PPQ as f64;
    assert!((r[1].tick - r[0].tick - long).abs() < 1.0, "{r:?}");
}

#[test]
fn audio_clips_play_from_the_pool() {
    let mut p = Project::new("t", 120.0);
    let a = p.add_track("a", TrackKind::Audio, 0.0);
    let ramp: Vec<f32> = (0..48_000).map(|i| i as f32 / 48_000.0).collect();
    p.samples.insert("ramp", Arc::new(Sample::mono("ramp", SR, ramp)));
    let id = p.fresh_id();
    let content = Content::Audio(AudioClip { sample: "ramp".into(), start: 0.25, fade_in: 0.0, fade_out: 0.0, ..Default::default() });
    let c = Clip { id, start: PPQ, len: PPQ, content, ..Default::default() };
    p.track_mut(a).unwrap().clips.push(Arc::new(c));
    let r = bounce(&p);
    assert!(r.left[..BEAT - 1].iter().all(|x| *x == 0.0));
    let mid = r.left[BEAT + BEAT / 2];
    assert!(near(mid, 0.5), "{mid}");
}

#[test]
fn looped_audio_fades_only_at_the_ends_of_the_clip() {
    let mut p = Project::new("t", 120.0);
    let a = p.add_track("a", TrackKind::Audio, 0.0);
    p.samples.insert("one", Arc::new(Sample::mono("one", SR, vec![1.0; 48_000])));
    let id = p.fresh_id();
    let audio = AudioClip { sample: "one".into(), fade_in: 0.1, fade_out: 0.1, ..Default::default() };
    let content = Content::Audio(audio);
    let c = Clip { id, start: 0, len: 4 * PPQ, loop_len: Some(PPQ), content, ..Default::default() };
    p.track_mut(a).unwrap().clips.push(Arc::new(c));
    let r = bounce(&p);
    assert!(near(r.left[2400], 0.5), "fades in: {}", r.left[2400]);
    assert!(near(r.left[4 * BEAT - 2400], 0.5), "fades out: {}", r.left[4 * BEAT - 2400]);
    for seam in 1..4 {
        assert!(near(r.left[seam * BEAT - 200], 1.0) && near(r.left[seam * BEAT + 200], 1.0), "repeat {seam}");
    }
}

#[test]
fn projects_survive_saving() {
    let (mut p, t) = song(vec![Note::new(0.0, 1.0, 60, 1.0).lyric("la"), Note::new(1.0, 1.0, 62, 0.5).slide()]);
    let shared = gain_fx();
    let fx = p.add_insert(t, &shared);
    p.device_mut(fx).unwrap().set("amount", 1.5);
    let m = p.add_insert(MASTER, &shared);
    p.track_mut(t).unwrap().lane_mut(Target::Param { device: m, name: "amount".into() }).insert(Point::new(1.0, 2.0));
    p.samples.insert("my / loop", Arc::new(Sample::mono("x", 44_100.0, vec![0.5, -0.5, 0.25])));
    p.samples.insert("factory/kick", Arc::new(Sample::mono("factory/kick", SR, vec![0.1; 10])));
    let dir = std::env::temp_dir().join(format!("innards-test-{}", std::process::id()));
    file::save(&p, &dir).unwrap();
    let q = file::load(&dir, |n| p.samples.get(n).cloned()).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(file::to_text(&p).unwrap(), file::to_text(&q).unwrap());
    assert_eq!(q.samples.get("my / loop").unwrap().left(), &[0.5, -0.5, 0.25]);
    assert!(q.samples.get("factory/kick").is_some());
    let (a, b) = (bounce(&p), bounce(&q));
    assert!(a.left == b.left);
    // Two devices with the same patch still share it.
    assert!(Arc::ptr_eq(&q.track(t).unwrap().inserts[0].patch, &q.master.inserts[0].patch));
}

#[test]
fn latent_effects_stay_in_time_with_the_rest() {
    use innards_engine::dsp::Config;
    // A limiter with look-ahead on one of two identical tracks.
    let mut b = PatchBuilder::new("late");
    let (l, r) = (b.input("left"), b.input("right"));
    let k = b.kernel("limit", "limiter", Config { mode: 2, ..Default::default() }, &[("left", l), ("right", r)]);
    b.output("left", k.out("left"));
    b.output("right", k.out("right"));
    let late = b.build();

    let mut p = Project::new("t", 120.0);
    let bus = p.add_track("bus", TrackKind::Bus, 0.0);
    for i in 0..2 {
        let t = p.add_track("a", TrackKind::Instrument, 0.0);
        p.set_instrument(t, &gate());
        p.add_notes(t, 0, 2 * PPQ, "", vec![Note::new(1.0, 0.5, 60, 1.0)]);
        if i == 0 {
            p.add_insert(t, &late);
            p.track_mut(t).unwrap().output = Some(bus);
        }
    }
    let r = bounce(&p);
    // One edge, straight to the sum of both, where the note is.
    let at = onsets(&r.left);
    assert_eq!(at.len(), 1);
    assert!(at[0].abs_diff(BEAT) < 40, "{at:?}");
    assert!((r.left[BEAT + 40] - 0.5).abs() < 0.03, "{}", r.left[BEAT + 40]);
}

#[test]
fn chords_sing_one_line_together() {
    let chord = |at: f64, keys: &[u8], l: &str| -> Vec<Note> {
        keys.iter().map(|k| Note::new(at, 1.0, *k, 0.8).lyric(l)).collect()
    };
    let sung = |notes: Vec<Note>| -> Vec<u32> {
        let (p, _) = song(notes);
        let s = score::Score::build(&p, &|_, _| None);
        s.tracks[0].held.iter().map(|(_, _, e)| match e {
            Event::NoteOn { syllable, .. } => innards_dsp::singer::table::bare(*syllable),
            _ => 0,
        }).collect()
    };
    let word = innards_dsp::syllable_ids(&["hel-", "lo", "you"]);
    // Every note has the words, or only one of them has; the second chord is
    // rolled a little.
    let mut notes = [chord(0.0, &[60, 64, 67], "hel-"), chord(1.0, &[60, 65], "lo")].concat();
    notes[4].start += 20;
    assert_eq!(sung(notes), [word[0], word[0], word[0], word[1], word[1]]);
    let mut notes = [chord(0.0, &[60, 64], ""), chord(1.0, &[60, 65], "")].concat();
    (notes[1].lyric, notes[2].lyric) = ("hel-".into(), "lo".into());
    assert_eq!(sung(notes.clone()), [word[0], word[0], word[1], word[1]]);
    // One part with its own words.
    (notes[1].lyric, notes[2].lyric) = ("we".into(), "lo".into());
    notes[3].lyric = "you".into();
    assert_eq!(sung(notes)[3], word[2]);
    assert_eq!(sung(chord(0.0, &[60, 64], "")), [0, 0]);
}

#[test]
fn notes_are_spelled_by_the_key() {
    let key = |root: u8, name: &str| Key { root, scale: SCALES.iter().position(|s| s.0 == name).unwrap() as u8 };
    let spelled = |k: Key| (0..12).filter(|p| k.contains(*p)).map(|p| k.spell(p)).collect::<Vec<_>>().join(" ");
    assert_eq!(key(9, "minor").note_name(68), "G♯4");
    assert_eq!(key(0, "minor").note_name(68), "A♭4");
    assert_eq!(spelled(key(8, "minor")), "C♯ D♯ E F♯ G♯ A♯ B");
    assert_eq!(spelled(key(1, "major")), "C D♭ E♭ F G♭ A♭ B♭");
    assert_eq!(spelled(key(6, "major")), "C♯ D♯ E♯ F♯ G♯ A♯ B");
    assert_eq!(spelled(key(3, "minor")), "D♭ E♭ F G♭ A♭ B♭ C♭");
    assert_eq!(key(3, "minor").note_name(59), "C♭4");
    assert_eq!((key(8, "minor").name(), key(3, "dorian").name()), ("G♯ minor".into(), "E♭ dorian".into()));
    // Every scale of seven notes uses every letter once.
    for (i, s) in SCALES.iter().enumerate().filter(|s| s.1.1.len() == 7) {
        for root in 0..12 {
            let k = Key { root, scale: i as u8 };
            let mut letters: Vec<char> = s.1.iter().filter_map(|p| k.spell((root + p) % 12).chars().next()).collect();
            letters.sort_unstable();
            letters.dedup();
            assert!(letters.len() >= 6, "{}: {letters:?}", k.name());
        }
    }
}

/// What is automated moves together with what it moves, however far a device
/// in front of it looks ahead.
#[test]
fn automation_waits_for_what_looks_ahead() {
    use innards_engine::dsp::Config;
    let mut b = PatchBuilder::new("ahead");
    let [l, r] = ["left", "right"].map(|n| b.input(n));
    let k = b.kernel("limit", "limiter", Config { mode: 2, ..Default::default() }, &[("left", l), ("right", r)]);
    b.output("left", k.out("left"));
    b.output("right", k.out("right"));
    let ahead = b.build();
    let drop = |look: bool, knob: bool| {
        let (mut p, t) = song(vec![Note::new(0.0, 4.0, 60, 0.5)]);
        if look {
            for _ in 0..4 {
                p.add_insert(t, &ahead);
            }
        }
        let target = if knob {
            let fx = p.add_insert(t, &gain_fx());
            Target::Param { device: fx, name: "amount".into() }
        } else {
            Target::Gain
        };
        let (high, low) = if knob { (1.0, 0.0) } else { (0.0, -90.0) };
        let lane = p.track_mut(t).unwrap().lane_mut(target);
        for (at, v) in [(0.0, high), (2.0, high), (2.001, low)] {
            lane.insert(Point::new(at, v));
        }
        let x = bounce(&p).left;
        let full = x[20_000].abs();
        assert!(full > 0.05);
        x.iter().rposition(|v| v.abs() > 0.5 * full).unwrap() as i64
    };
    for knob in [false, true] {
        let (plain, late) = (drop(false, knob), drop(true, knob));
        assert!((plain - late).abs() < 200, "knob {knob}: {plain} and {late}");
    }
}

/// A player like the one in a browser, that works a second ahead.
struct Ahead {
    side: AudioSide,
    made: Vec<f32>,
    /// Frames heard so far.
    heard: usize,
}

impl Ahead {
    const PIECE: usize = 512;

    /// Make what is missing, after making up for edits.
    fn work(&mut self) -> usize {
        let spare = self.made.len().saturating_sub(self.heard + 2 * Self::PIECE);
        let dropped = self.side.revise(spare);
        self.made.truncate(self.made.len() - dropped);
        while self.made.len() < self.heard + SR as usize {
            let [mut l, mut r] = [[0.0; Self::PIECE]; 2];
            let time = |frames: usize| frames as f64 / SR as f64;
            self.side.set_clock(time(self.heard), time(self.made.len()));
            self.side.process(&mut l, &mut r);
            self.made.extend(l);
        }
        dropped
    }

    fn hear(&mut self, s: &mut Studio, seconds: f32) -> usize {
        self.heard += (seconds * SR) as usize;
        let dropped = self.work();
        s.look_at(self.heard as f64 / SR as f64);
        dropped
    }
}

#[test]
fn what_was_made_ahead_is_made_anew_after_an_edit() {
    let (mut p, t) = song(vec![Note::new(0.0, 16.0, 60, 1.0)]);
    let (mut s, side) = Studio::new(SR, 0);
    let mut a = Ahead { side, made: Vec::new(), heard: 0 };
    s.sync(&p);
    s.play();
    a.work();
    assert_eq!(a.hear(&mut s, 0.5), 0, "nothing happened");
    // The song is a second ahead; what is shown is what is heard.
    assert!((s.position() / PPQ as f64 - 1.0).abs() < 0.05, "{}", s.position());
    assert!((a.side.calm().unwrap() - 1.5).abs() < 0.02);
    assert!(near(s.meter(t).peak[0], 0.25));

    p.track_mut(t).unwrap().strip.mute = true;
    s.sync(&p);
    let dropped = a.hear(&mut s, 0.1);
    assert!(dropped > SR as usize / 2, "{dropped}");
    assert!(a.side.calm().unwrap() < 1.0);
    // The mute is heard within a few pieces, and only from there on.
    let silent = a.made.iter().rposition(|x| x.abs() > 0.01).unwrap();
    assert!(silent > a.heard && silent < a.heard + 6 * Ahead::PIECE, "{silent}, heard {}", a.heard);
    p.track_mut(t).unwrap().strip.mute = false;
    s.sync(&p);
    a.hear(&mut s, 0.1);
    // The held note is there again, and the song didn't lose time.
    assert!(near(a.made[a.made.len() - 1], 0.25));
    a.hear(&mut s, 0.4);
    assert!((s.position() / PPQ as f64 - 2.2).abs() < 0.05, "{}", s.position());

    // Moving the playhead isn't undone by going back.
    s.seek(beats(8.0));
    assert!(a.hear(&mut s, 0.1) > 0);
    a.hear(&mut s, 0.5);
    assert!((s.position() / PPQ as f64 - 9.0).abs() < 0.1, "{}", s.position() / PPQ as f64);
    s.stop();
    assert!(a.hear(&mut s, 0.05) > 0);
    let last = a.made.iter().rposition(|x| x.abs() > 0.01).unwrap();
    assert!(last < a.heard + 6 * Ahead::PIECE);
    assert!((s.position() / PPQ as f64 - 9.1).abs() < 0.15, "{}", s.position() / PPQ as f64);
}

/// Lips would move long before they are heard.
#[test]
fn telemetry_is_that_of_what_is_heard() {
    let mut b = PatchBuilder::new("slow");
    let hz = b.konst(0.1);
    let k = b.kernel("lfo", "lfo", innards_dsp::Config::default(), &[("hz", hz)]);
    b.output("left", k.first());
    let key = innards_engine::node_key(0, k.first().node);
    let (mut p, t) = song(vec![Note::new(0.0, 16.0, 60, 1.0)]);
    let d = p.add_insert(t, &b.build());
    let (mut s, side) = Studio::new(SR, 0);
    let mut a = Ahead { side, made: Vec::new(), heard: 0 };
    s.sync(&p);
    s.device_mut(d).unwrap().watch(&[key]);
    s.play();
    a.work();
    a.hear(&mut s, 0.1);
    let mut v = [0.0; 2];
    s.read_watch(d, 0, &mut v); // from now on it is remembered
    a.hear(&mut s, 1.2);
    let (mut then, mut now) = ([0.0; 2], [0.0; 2]);
    assert!(s.read_watch(d, 0, &mut then) > 0);
    s.device(d).unwrap().read_watch(0, &mut now);
    a.hear(&mut s, 0.3);
    let mut later = [0.0; 2];
    s.read_watch(d, 0, &mut later);
    // A tenth of a turn a second: the song is a second ahead.
    let turn = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]).rem_euclid(1.0);
    assert!((turn(then, now) - 0.1).abs() < 0.01, "{then:?} {now:?}");
    assert!((turn(then, later) - 0.03).abs() < 0.005, "{then:?} {later:?}");
}

/// A slow ramp on a wire: its value tells the time.
#[test]
fn waves_are_those_of_what_is_heard() {
    let mut b = PatchBuilder::new("slow");
    let hz = b.konst(0.1);
    let k = b.kernel("lfo", "lfo", innards_dsp::Config::default(), &[("hz", hz)]);
    b.output("left", k.first());
    let wire = (innards_engine::node_key(0, k.first().node), 0);
    let (mut p, t) = song(vec![Note::new(0.0, 16.0, 60, 1.0)]);
    let d = p.add_insert(t, &b.build());
    let (mut s, side) = Studio::new(SR, 0);
    let mut a = Ahead { side, made: Vec::new(), heard: 0 };
    s.sync(&p);
    s.device_mut(d).unwrap().probe(&[wire]);
    s.play();
    a.work();
    a.hear(&mut s, 0.1);
    let mut x = [0.0; 1024];
    let look = |s: &Studio, x: &mut [f32]| {
        assert!(s.read_probe(d, 0, x));
        s.device(d).unwrap().probe_end(0, s.shown())
    };
    assert!(!look(&s, &mut x).1, "it wasn't recorded");
    let first = x[1023];
    // A second later that sample is heard.
    for _ in 0..40 {
        a.hear(&mut s, 0.03);
    }
    let (end, timed) = look(&s, &mut x);
    assert!(timed);
    a.hear(&mut s, 0.02);
    let (later, _) = look(&s, &mut x);
    // In whole buffers.
    assert!((later.wrapping_sub(end) as f32 - 0.02 * SR).abs() <= 512.0);
    let mut now = [0.0; 1024];
    s.device(d).unwrap().read_probe(0, &mut now);
    assert!((x[1023] - first).abs() < (now[1023] - first).abs(), "{first} {} {}", x[1023], now[1023]);
    // One wave without gaps, whatever was made anew.
    let step = x[1] - x[0];
    assert!(step != 0.0 && x.windows(2).all(|w| (w[1] - w[0] - step).abs() < 1e-4));
    // Nobody looks any more, then at something else.
    s.device_mut(d).unwrap().probe(&[]);
    s.device_mut(d).unwrap().probe(&[wire]);
    assert!(!look(&s, &mut x).1);
}

/// Sings `x(t)` in pieces of a microphone while a song plays in other pieces.
/// Gives what came out.
fn sing(s: &Studio, a: &mut AudioSide, rate: f32, piece: usize, seconds: f32, x: impl Fn(f64) -> f32) -> Vec<f32> {
    let ear = s.ear();
    let (mut out, mut put) = (Vec::new(), 0usize);
    while out.len() < (seconds * SR) as usize {
        while (put as f64) < (out.len() + 512) as f64 / SR as f64 * rate as f64 {
            ear.put(rate, (put..put + piece).map(|i| [x(i as f64 / rate as f64); 2]));
            put += piece;
        }
        out.extend(play(a, 512));
    }
    out
}

#[test]
fn whoever_sings_is_heard_through_the_devices_of_a_track() {
    let mut p = Project::new("t", 120.0);
    let t = p.add_track("a", TrackKind::Audio, 0.0);
    let fx = p.add_insert(t, &gain_fx());
    let other = p.add_track("b", TrackKind::Audio, 0.0);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    let tone = |t: f64| 0.4 * (t * 440.0 * std::f64::consts::TAU).sin() as f32;
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    assert_eq!(rms(&sing(&s, &mut a, SR, 128, 0.3, tone)), 0.0, "nobody asked for it");
    // Also when the microphone's clock is another one, and not quite right.
    for rate in [SR, 44_100.0, 16_000.0, SR * 1.0002] {
        s.hear(t);
        let x = sing(&s, &mut a, rate, 128, 3.0, tone);
        let x = &x[SR as usize..];
        let through = rms(x) / (0.4 * 0.5f32.sqrt());
        assert!(through > 0.1, "{rate}: {through}");
        // No gaps and no clicks: neighbours differ by no more than the tone does.
        let top = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let steepest = x.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        assert!(steepest < top * 0.062, "{rate}: {steepest} of {top}");
        assert!(x.chunks(480).all(|c| rms(c) > 0.6 * rms(x)), "{rate}: a gap");
        s.hear(0);
        play(&mut a, 4096);
    }
    p.device_mut(fx).unwrap().bypass = true;
    s.sync(&p);
    s.hear(other);
    play(&mut a, 512);
    s.meter(t);
    sing(&s, &mut a, SR, 128, 0.5, tone);
    assert!(s.meter(t).peak[0] < 1e-3 && s.meter(other).peak[0] > 0.2);
}

#[test]
fn whoever_sings_hears_it_soon() {
    let mut p = Project::new("t", 120.0);
    let t = p.add_track("a", TrackKind::Audio, 0.0);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.hear(t);
    let x = sing(&s, &mut a, SR, 128, 2.0, |t| if t > 1.5 { 0.4 } else { 0.0 });
    let at = x.iter().position(|v| *v > 0.05).unwrap() as f32 / SR - 1.5;
    assert!(at.abs() < 0.012, "{at} s");
}

/// What the voices of an instrument do, from the notes of a clip: how many
/// are held, the sum of the notes they are going to, how far they slide in
/// all, and how many were struck so far.
fn strings(mode: VoiceMode, notes: Vec<Note>, from: f64, frame: usize) -> [f32; 4] {
    let mut p = Project::new("t", 120.0);
    for what in 0..4 {
        let mut b = PatchBuilder::new("strings");
        let (gate, note, slide) = (b.voice_gate(), b.voice_note(), b.voice_slide());
        let x = match what {
            0 => gate,
            1 => {
                let goal = b.add(note, slide);
                b.mul(goal, gate)
            }
            2 => {
                let far = b.abs(slide);
                b.mul(far, gate)
            }
            _ => b.voice_trigger(),
        };
        let x = b.voice_sum(x);
        let by = b.konst(0.001);
        let y = b.mul(x, by);
        b.output("left", y);
        b.output("right", y);
        b.voice_mode(mode);
        let t = p.add_track("a", TrackKind::Instrument, 0.0);
        p.set_instrument(t, &b.build());
        p.add_notes(t, 0, 16 * PPQ, "c", notes.clone());
    }
    let range = ((from * PPQ as f64) as Tick, 16 * PPQ);
    let opt = RenderOptions { tail: 0.0, range: Some(range), stems: true, ..Default::default() };
    let r = render(&p, &opt, |_| true);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let of = |i: usize| &r.stems[i].1;
    let struck = of(3)[..=frame].iter().sum::<f32>();
    [of(0)[frame], of(1)[frame], of(2)[frame], struck].map(|x| (x * 1000.0 * 10.0).round() / 10.0)
}

#[test]
fn the_notes_of_a_slid_chord_stay_on_their_strings() {
    let n = |at, len, key| Note::new(at, len, key, 1.0);
    let steel = VoiceMode { legato: true, ..VoiceMode::poly(8) };
    let two = |a: [u8; 3], b: [u8; 3]| -> Vec<Note> {
        a.map(|k| n(0.0, 2.0, k)).into_iter().chain(b.map(|k| n(2.0, 2.0, k).slide())).collect()
    };
    let chord = two([59, 67, 71], [60, 67, 72]);
    // Its strings are plucked again at each change, others are not.
    assert_eq!(strings(steel, chord.clone(), 0.0, 2 * BEAT), [3.0, 199.0, 2.0, 6.0]);
    assert_eq!(strings(VoiceMode::poly(8), chord.clone(), 0.0, 2 * BEAT), [3.0, 199.0, 2.0, 3.0]);
    assert_eq!(strings(steel, chord.clone(), 0.0, 3 * BEAT), [3.0, 199.0, 0.0, 6.0]);
    // The key next to a string may be the goal of another one: nobody
    // reaches across.
    let up = two([60, 64, 67], [65, 69, 72]);
    assert_eq!(strings(VoiceMode::poly(8), up, 0.0, 2 * BEAT), [3.0, 206.0, 15.0, 3.0]);
    // Starting in the middle there is nothing to slide from.
    for mode in [steel, VoiceMode::poly(8)] {
        assert_eq!(strings(mode, chord.clone(), 3.0, 100), [3.0, 199.0, 0.0, 3.0]);
    }
    // More notes than strings that were let go: the bass isn't touched.
    let more = vec![n(0.0, 4.0, 40), n(0.0, 2.0, 60), n(2.0, 2.0, 62).slide(), n(2.0, 2.0, 65).slide()];
    assert_eq!(strings(VoiceMode::poly(8), more, 0.0, 3 * BEAT), [3.0, 167.0, 0.0, 3.0]);
}

#[test]
fn a_slide_goes_on_from_the_note_before_in_every_mode() {
    let line = |last: u8| vec![Note::new(0.0, 1.0, 60, 1.0), Note::new(1.0, 1.0, 62, 1.0), Note::new(2.0, 1.0, last, 1.0).slide()];
    for (mode, struck) in [(VoiceMode::poly(8), 2.0), (VoiceMode::mono(0.0, false), 2.0), (VoiceMode::mono(0.0, true), 2.0)] {
        assert_eq!(strings(mode, line(64), 0.0, 2 * BEAT), [1.0, 64.0, 2.0, struck], "{mode:?}");
        // The same key again, as when a slid note was cut in two.
        assert_eq!(strings(mode, line(62), 0.0, 5 * BEAT / 2), [1.0, 62.0, 0.0, struck], "{mode:?}");
        // Overlapping, and with another key held below.
        let mut held = line(64);
        held[1].len = PPQ * 3 / 2;
        assert_eq!(strings(mode, held, 0.0, 2 * BEAT + 1000)[3], struck, "{mode:?}");
        let mut below = line(64);
        below[0].len = 4 * PPQ;
        let once = if mode.legato { 1.0 } else { 2.0 };
        assert_eq!(strings(mode, below, 0.0, 2 * BEAT)[2..], [2.0, once], "{mode:?}");
    }
}

/// Passes sound on as it is, but late: `n` times 1023 samples.
fn late_fx(n: usize) -> Arc<Patch> {
    use innards_engine::dsp::Config;
    let mut b = PatchBuilder::new("late");
    let [mut l, mut r] = ["left", "right"].map(|n| b.input(n));
    let none = b.konst(0.0);
    for i in 0..n {
        let wires = [("left", l), ("right", r), ("reduction", none)];
        let k = b.kernel(&format!("late {i}"), "spectral.gate", Config::default(), &wires);
        (l, r) = (k.out("left"), k.out("right"));
    }
    b.output("left", l);
    b.output("right", r);
    b.build()
}

/// A track that makes the whole mix late and is silent itself.
fn latecomer(p: &mut Project) -> usize {
    let t = p.add_track("late", TrackKind::Audio, 0.0);
    p.add_insert(t, &late_fx(9));
    9 * 1023
}

#[test]
fn the_metronome_keeps_time_with_a_mix_that_is_late() {
    let notes = (0..8).map(|i| Note::new(i as f64 + 0.5, 0.1, 60, 1.0)).collect();
    let (mut p, t) = song(notes);
    let late = latecomer(&mut p);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    assert_eq!(s.latency(), late);
    s.metronome(true);
    s.record(true);
    s.play_after(PPQ * 4);
    let mut x = play(&mut a, 5 * BEAT + late);
    // Struck when the click of the second beat is heard.
    s.live(t, Event::on(64, 1.0));
    s.live(t, Event::off(64));
    x.extend(play(&mut a, 4 * BEAT));
    let r = s.recorded();
    assert!((r[0].tick - PPQ as f64).abs() < 2.0, "{r:?}");
    let at = clicks(&x);
    let want = (0..4).map(|i| 2 * i).chain(8..17).map(|i| i * BEAT / 2 + late);
    assert!(at.iter().copied().zip(want).all(|(a, b)| a.abs_diff(b) < 20), "{at:?}");
    // No click comes after the music has been stopped, nor from the last
    // time in the next.
    s.stop();
    assert!(clicks(&play(&mut a, BEAT)).len() < 2);
    s.seek(PPQ / 2);
    s.play();
    let at = clicks(&play(&mut a, late + BEAT));
    assert!(at[0].abs_diff(late) < 20 && at[1].abs_diff(late + BEAT / 2) < 20, "{at:?}");
}

#[test]
fn the_metronome_counts_the_beats_of_the_bar() {
    for (signature, beat, bar) in [((7, 8), BEAT / 2, 7), ((3, 2), 2 * BEAT, 3), ((4, 4), BEAT, 4)] {
        let mut p = Project::new("t", 120.0);
        p.signature = signature;
        let (mut s, mut a) = Studio::new(SR, 0);
        s.sync(&p);
        s.metronome(true);
        s.play_after(p.bar());
        let x = play(&mut a, 2 * bar * beat + 1000);
        let at = clicks(&x);
        assert_eq!(at.len(), 2 * bar + 1, "{signature:?}: {at:?}");
        assert!(at.iter().enumerate().all(|(i, c)| c.abs_diff(i * beat) < 20), "{at:?}");
        // The first of a bar is higher.
        let turns = |i: &usize| (at[*i]..at[*i] + 900).filter(|k| x[*k] <= 0.0 && x[k + 1] > 0.0).count();
        let high: Vec<usize> = (0..at.len()).filter(|i| turns(i) > 27).collect();
        assert_eq!(high, [0, bar, 2 * bar], "{signature:?}");
    }
}

#[test]
fn a_change_of_the_wiring_empties_no_delays() {
    let (mut p, t) = song(vec![Note::new(0.0, 16.0, 60, 1.0)]);
    latecomer(&mut p);
    // This one is late by some odd number of samples, and heard in two ways.
    let bus = p.add_track("bus", TrackKind::Bus, 0.0);
    p.add_insert(bus, &late_fx(1));
    p.track_mut(t).unwrap().sends.push(Send { to: bus, gain_db: 0.0, pre: false });
    let c = p.add_track("c", TrackKind::Audio, 0.0);
    let fx = p.add_insert(c, &gain_fx());
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.play();
    play(&mut a, BEAT);
    for i in 0..6 {
        p.device_mut(fx).unwrap().bypass = i % 2 == 0;
        if i == 3 {
            p.add_track("d", TrackKind::Bus, 0.0);
        }
        s.sync(&p);
        let x = play(&mut a, 1000 + i);
        assert!(x.iter().all(|v| near(*v, 0.5)), "edit {i}: {:?}", x.iter().find(|v| !near(**v, 0.5)));
    }
}

/// Where what the side chain hears comes out, and where a note of the other
/// track does that begins with it.
fn side_and_main(key_late: usize, input_late: usize, on_bus: bool) -> (usize, usize) {
    let mut p = Project::new("t", 120.0);
    let note = || vec![Note::new(1.0, 1.0, 60, 1.0)];
    let key = p.add_track("key", TrackKind::Instrument, 0.0);
    p.set_instrument(key, &gate());
    p.add_notes(key, 0, 4 * PPQ, "", note());
    if key_late > 0 {
        p.add_insert(key, &late_fx(key_late));
    }
    p.track_mut(key).unwrap().strip.gain_db = -100.0;
    let main = p.add_track("main", TrackKind::Instrument, 0.0);
    p.set_instrument(main, &gate());
    p.add_notes(main, 0, 4 * PPQ, "", note());
    let mut on = main;
    if on_bus {
        on = p.add_track("bus", TrackKind::Bus, 0.0);
        p.track_mut(main).unwrap().output = Some(on);
    }
    if input_late > 0 {
        p.add_insert(on, &late_fx(input_late));
    }
    let fx = p.add_insert(on, &side_fx());
    let r = |p: &Project| onsets(&bounce(p).left)[0];
    p.device_mut(fx).unwrap().sidechain = Some(key);
    let side = r(&p);
    p.device_mut(fx).unwrap().bypass = true;
    (side, r(&p))
}

#[test]
fn a_side_chain_hears_what_is_heard_at_the_same_time() {
    for (key, input, on_bus) in [(0, 0, false), (3, 0, false), (0, 3, false), (3, 0, true), (0, 3, true), (1, 2, true)] {
        let (side, main) = side_and_main(key, input, on_bus);
        assert!(side.abs_diff(BEAT) < 60 && main.abs_diff(BEAT) < 60, "{key} {input} {on_bus}: {side} {main}");
    }
}

#[test]
fn live_notes_are_heard_at_once_though_the_mix_is_late() {
    let (mut p, t) = song(vec![Note::new(1.0, 1.0, 60, 1.0)]);
    let late = latecomer(&mut p);
    let bus = p.add_track("bus", TrackKind::Bus, 0.0);
    p.track_mut(t).unwrap().output = Some(bus);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    let soon = |x: &[f32]| onsets(x).first().is_some_and(|at| *at < 64);
    s.live(t, Event::on(64, 1.0));
    assert!(soon(&play(&mut a, 512)), "while stopped");
    s.live(t, Event::off(64));
    play(&mut a, 512);
    s.play();
    play(&mut a, 512);
    s.live(t, Event::on(64, 1.0));
    let x = play(&mut a, BEAT);
    assert!(soon(&x), "while playing");
    assert!(near(x[BEAT - 1], 0.25), "the start of the song, which comes to this track later, doesn't end it");
    // The song's own note comes with the rest of the mix.
    let x = play(&mut a, late);
    assert!((onsets(&x.iter().map(|x| x - 0.25).collect::<Vec<_>>())[0]).abs_diff(late - 512) < 64);
    s.live(t, Event::off(64));
    let x = play(&mut a, BEAT / 2);
    assert!(near(x[4000], 0.25), "the note of the song goes on");
    s.stop();
    let x = play(&mut a, BEAT);
    assert!(near(x[late - 100], 0.25) && x[late + 100].abs() < 1e-3);
}

#[test]
fn whoever_sings_through_a_bus_hears_it_soon_too() {
    let mut p = Project::new("t", 120.0);
    let t = p.add_track("a", TrackKind::Audio, 0.0);
    let bus = p.add_track("bus", TrackKind::Bus, 0.0);
    p.track_mut(t).unwrap().output = Some(bus);
    assert!(latecomer(&mut p) > 9000);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.hear(t);
    let x = sing(&s, &mut a, SR, 128, 2.0, |t| if t > 1.5 { 0.4 } else { 0.0 });
    let at = x.iter().position(|v| *v > 0.05).unwrap() as f32 / SR - 1.5;
    assert!(at.abs() < 0.015, "{at} s");
}

#[test]
fn late_tracks_read_the_end_of_the_loop_after_it_started_over() {
    let (mut p, t) = song(vec![Note::new(2.0, 2.0, 60, 1.0)]);
    p.add_insert(t, &late_fx(9));
    // Silent before the loop, open in it.
    let lane = p.track_mut(t).unwrap().lane_mut(Target::Gain);
    lane.insert(Point { hold: true, ..Point::new(0.0, -90.0) });
    lane.insert(Point::new(2.0, 0.0));
    (p.loop_on, p.loop_range) = (true, (2 * PPQ, 4 * PPQ));
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.seek(2 * PPQ);
    s.play();
    let x = play(&mut a, 6 * BEAT);
    let from = s.latency() + 2000;
    assert!(x[from..from + 3 * BEAT / 2].iter().all(|v| near(*v, 0.25)));
    // Only the note itself has a gap where the loop starts over.
    let low = x[from..].iter().filter(|v| **v < 0.2).count();
    assert!(low < 2 * 100, "{low}");
}

#[test]
fn a_late_song_goes_on_after_edits_that_were_made_ahead_of_time() {
    // A long note, and one that starts and ends in what is made anew.
    let (mut p, t) = song(vec![Note::new(0.0, 16.0, 60, 1.0)]);
    latecomer(&mut p);
    let (mut s, side) = Studio::new(SR, 0);
    let mut a = Ahead { side, made: Vec::new(), heard: 0 };
    s.sync(&p);
    s.play();
    a.work();
    a.hear(&mut s, 0.5);
    let c = p.track(t).unwrap().clips[0].id;
    let clip = Arc::make_mut(p.track_mut(t).unwrap().clips.iter_mut().find(|x| x.id == c).unwrap());
    let Content::Notes(n) = &mut clip.content else { panic!() };
    Arc::make_mut(n).push(Note::new(3.0, 0.5, 72, 1.0));
    s.sync(&p);
    a.hear(&mut s, 0.1);
    a.hear(&mut s, 1.0);
    let at = |beat: f64| (beat * BEAT as f64) as usize + s.latency();
    assert!(a.made[at(0.1)..at(2.9)].iter().all(|v| near(*v, 0.25)));
    assert!(near(a.made[at(3.02)], 0.5) && near(a.made[at(2.98)], 0.25) && near(a.made[at(3.48)], 0.5));
    assert!(near(a.made[at(3.52)], 0.25));
}

/// A long recording of a low tone.
fn recording(p: &mut Project) -> u64 {
    let t = p.add_track("a", TrackKind::Audio, 0.0);
    let tone = (0..8 * BEAT).map(|i| 0.5 * (i as f32 * 0.013).sin()).collect();
    p.samples.insert("tone", Arc::new(Sample::mono("tone", SR, tone)));
    let (id, content) = (p.fresh_id(), Content::Audio(AudioClip { sample: "tone".into(), ..Default::default() }));
    p.track_mut(t).unwrap().clips.push(Arc::new(Clip { id, len: 8 * PPQ, content, ..Default::default() }));
    t
}

fn steepest(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

#[test]
fn recordings_are_cut_without_a_click() {
    let mut p = Project::new("t", 120.0);
    let t = recording(&mut p);
    (p.loop_on, p.loop_range) = (true, (PPQ, 2 * PPQ + 137));
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.play();
    // Round and round, then to other places, then stopped.
    let mut x = play(&mut a, 8 * BEAT);
    for to in [333, 5000, 777] {
        s.seek(to);
        x.extend(play(&mut a, 5000));
    }
    s.stop();
    x.extend(play(&mut a, 5000));
    assert!(x[x.len() - 4000..].iter().all(|v| *v == 0.0));
    s.seek(1234);
    s.play();
    x.extend(play(&mut a, 5000));
    // And cut by an edit under the playhead.
    p.track_mut(t).unwrap().clips.clear();
    s.sync(&p);
    x.extend(play(&mut a, 5000));
    assert!(steepest(&x) < 0.02, "{}", steepest(&x));
    // A part of a song ends like that in a file, too.
    let mut p = Project::new("t", 120.0);
    recording(&mut p);
    let r = render(&p, &RenderOptions { range: Some((100, 1000)), tail: 1.0, ..Default::default() }, |_| true);
    let x: Vec<f32> = [0.0].into_iter().chain(r.left).collect();
    assert!(steepest(&x) < 0.02, "{}", steepest(&x));
}

#[test]
fn a_take_goes_on_after_a_change_of_tempo() {
    let (mut p, t) = song(vec![]);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.record(true);
    s.seek(64 * PPQ);
    s.play_after(4 * PPQ);
    play(&mut a, 12 * BEAT);
    p.tempo[0].bpm = 150.0;
    s.sync(&p);
    play(&mut a, 48_000 * 60 / 150);
    s.live(t, Event::on(60, 1.0));
    play(&mut a, 512);
    let r = s.recorded();
    assert!((r[0].tick - 73.0 * PPQ as f64).abs() < 30.0, "{r:?}");
}

#[test]
fn a_howl_with_holes_in_it_is_noticed() {
    let mut p = Project::new("t", 120.0);
    let t = p.add_track("a", TrackKind::Audio, 0.0);
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    s.hear(t);
    // Gone for a moment, three times a second.
    let hole = |t: f64| if t % 0.33 < 0.06 { 0.0 } else { 0.9 };
    sing(&s, &mut a, SR, 128, 1.6, |t| (hole(t) * (t * 700.0 * std::f64::consts::TAU).sin()) as f32);
    assert!(s.howled());
}

#[test]
fn a_howl_is_noticed_though_the_speakers_are_far_away() {
    let mut p = Project::new("t", 120.0);
    let t = p.add_track("a", TrackKind::Audio, 0.0);
    p.track_mut(t).unwrap().strip.gain_db = 15.0;
    let (mut s, mut a) = Studio::new(SR, 0);
    s.sync(&p);
    let tone = |hz: f64, level: f64, t: f64| (level * (t * hz * std::f64::consts::TAU).sin()) as f32;
    s.hear(t);
    sing(&s, &mut a, SR, 128, 1.5, |t| tone(700.0, 0.25, t));
    assert!(s.howled());
    // A voice at the same level has overtones that meet in peaks, and a hot
    // microphone is no howl either.
    let voice = |level: f64| move |t: f64| (1..8).map(|k| tone(200.0 * k as f64, level, t + 0.0012)).sum::<f32>();
    for (gain, level) in [(15.0, 0.12), (0.0, 0.26)] {
        p.track_mut(t).unwrap().strip.gain_db = gain;
        s.sync(&p);
        s.hear(t);
        let x = sing(&s, &mut a, SR, 128, 3.0, voice(level));
        assert!(!s.howled() && steepest(&x[SR as usize..]) > 0.0, "{gain} dB");
    }
    // What is only quiet is none.
    p.track_mut(t).unwrap().strip.gain_db = 0.0;
    s.sync(&p);
    sing(&s, &mut a, SR, 128, 2.0, |t| tone(700.0, 0.3, t));
    assert!(!s.howled());
}
