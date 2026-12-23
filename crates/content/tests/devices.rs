//! Drum machines and samplers with the real factory samples: the acceptance
//! test for every preset, and what makes each of them special.

use innards_content::factory;
use innards_devices::{Preset, check, drums, find, patch, samplers};
use innards_dsp::testkit::{pitch, rms};
use innards_dsp::{SamplePool, math};
use innards_engine::{Clock, CompileOptions, Event, Host, Patch, Timed};

const SR: f32 = 48_000.0;
const N: usize = 480;

/// Everything the patches play.
fn pool(patches: &[&Patch]) -> SamplePool {
    let mut names = Vec::new();
    patches.iter().for_each(|p| factory::mentioned(p, &mut names));
    names.retain(|n| !n.is_empty());
    names.sort();
    names.dedup();
    let mut pool = SamplePool::default();
    for n in names {
        let s = factory::get(&n).unwrap_or_else(|| panic!("no recipe for `{n}`"));
        pool.insert(n, s);
    }
    pool
}

fn check_ids(ids: &[&str]) {
    let family: Vec<_> = ids.iter().map(|id| *find(id).expect("a stock device")).collect();
    let patches: Vec<_> = ids.iter().map(|id| patch(id).expect("a stock device")).collect();
    let refs: Vec<&Patch> = patches.iter().map(|p| &**p).collect();
    check::check(&family, &pool(&refs));
}

#[test]
fn kits_pass() {
    check_ids(&["kit", "kit.tight", "kit.room", "kit.dusty", "kit.eight"]);
}
#[test]
fn more_kits_pass() {
    check_ids(&["kit.nine", "kit.break", "kit.metal", "kit.glitch", "kit.perc"]);
}
#[test]
fn thump_passes() {
    check::check(drums::MACHINES, &SamplePool::default());
}
#[test]
fn held_samplers_pass() {
    check_ids(&["sampler", "sampler.choir", "sampler.strings", "sampler.brass", "sampler.flute"]);
}
#[test]
fn short_samplers_pass() {
    check_ids(&["sampler.stabs", "sampler.upright", "sampler.guitar", "sampler.hits", "sampler.chops"]);
}
#[test]
fn players_pass() {
    check_ids(&["slices", "grains", "deck"]);
}

// ---- playing ---------------------------------------------------------------------------

struct Take {
    l: Vec<f32>,
    r: Vec<f32>,
}

impl Take {
    fn mono(&self) -> Vec<f32> {
        self.l.iter().zip(&self.r).map(|(l, r)| 0.5 * (l + r)).collect()
    }
}

/// Play `events` (seconds, event) for `seconds` and record.
fn play(p: &Patch, knobs: &[(&'static str, f32)], events: &[(f32, Event)], seconds: f32) -> Take {
    let mut opts = CompileOptions::new(SR, 1);
    opts.samples = pool(&[p]);
    let (host, mut e) = Host::new(p, opts, p.meta.voice.unwrap_or_default()).expect("compiles");
    for (k, v) in &Preset::new("", &[], knobs).params {
        assert!(host.set_param(k, *v), "no knob {k}");
    }
    let mut out = Take { l: Vec::new(), r: Vec::new() };
    for step in 0..(seconds * SR) as usize / N {
        let from = step * N;
        let mut now: Vec<Timed> = events
            .iter()
            .map(|(t, e)| ((t * SR) as usize, *e))
            .filter(|(t, _)| (from..from + N).contains(t))
            .map(|(t, event)| Timed { frame: (t - from) as u32 as _, event })
            .collect();
        now.sort_by_key(|t| t.frame);
        let (mut l, mut r) = (vec![0.0; N], vec![0.0; N]);
        let clock = Clock { bpm: 120.0, beat: from as f64 / SR as f64 * 2.0, playing: true };
        e.process(&clock, &[], &now, &mut [&mut l, &mut r]);
        out.l.extend(l);
        out.r.extend(r);
    }
    out
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// Share of the energy above `hz`, in dB.
fn treble(x: &[f32], hz: f32) -> f32 {
    let (bin, s) = innards_dsp::testkit::spectrum(x, SR);
    let p = |from: usize, to: usize| s[from..to].iter().map(|a| a * a).sum::<f32>();
    let k = (hz / bin) as usize;
    10.0 * (p(k, s.len()) / p(1, s.len())).max(1e-12).log10()
}

fn span(x: &[f32], from: f32, to: f32) -> &[f32] {
    &x[(from * SR) as usize..(to * SR) as usize]
}

/// Knobs that keep the bus out of the way of a measurement.
const DRY: &[(&str, f32)] = &[("drive", 0.0), ("glue", 0.0), ("room", 0.0)];

#[test]
fn every_kit_key_makes_a_sound() {
    for id in ["kit.tight", "kit.perc"] {
        let p = patch(id).expect("kit");
        let keys: Vec<u8> = (35..=77).chain(80..=82).collect();
        let events: Vec<_> = keys.iter().enumerate().map(|(i, k)| (i as f32 * 0.5, Event::on(*k, 0.9))).collect();
        let x = play(&p, DRY, &events, keys.len() as f32 * 0.5);
        for (i, k) in keys.iter().enumerate() {
            let t = i as f32 * 0.5;
            let level = db(rms(span(&x.l, t, t + 0.06)).max(rms(span(&x.r, t, t + 0.06))));
            assert!(level > -45.0, "{id} key {k}: {level:.1} dB");
        }
    }
}

#[test]
fn hats_choke_and_groups_have_their_own_knobs() {
    let thump = patch("thump").expect("thump");
    let tight = patch("kit.tight").expect("kit");
    for (p, fade) in [(&tight, 0.02), (&thump, 0.05)] {
        let open = play(p, DRY, &[(0.0, Event::on(46, 0.9))], 0.6);
        let shut = play(p, DRY, &[(0.0, Event::on(46, 0.9)), (0.1, Event::on(42, 0.02))], 0.6);
        let at = |x: &Take| db(rms(span(&x.mono(), 0.1 + fade + 0.08, 0.35)));
        assert!(at(&open) > at(&shut) + 12.0, "{}: open {:.1}, choked {:.1}", p.name, at(&open), at(&shut));
    }
    // Turning the snare group down leaves the kick alone.
    let loud = |key: u8, knobs: &[(&'static str, f32)]| {
        let knobs = [DRY, knobs].concat();
        db(rms(&play(&tight, &knobs, &[(0.0, Event::on(key, 0.9))], 0.4).mono()))
    };
    for (key, group) in [(36, "kick"), (38, "snare"), (42, "hats"), (46, "hats"), (41, "toms"), (50, "toms"), (49, "cymbals"), (51, "cymbals"), (56, "percussion"), (64, "percussion")] {
        for g in ["kick", "snare", "hats", "toms", "cymbals", "percussion"] {
            let change = loud(key, &[(g, -12.0)]) - loud(key, &[]);
            let want = if g == group { -12.0 } else { 0.0 };
            assert!((change - want).abs() < 0.5, "key {key}, {g} down 12 dB: {change:.1} dB");
        }
    }
    let tail = |knobs: &[(&'static str, f32)]| {
        let knobs = [DRY, knobs].concat();
        db(rms(span(&play(&tight, &knobs, &[(0.0, Event::on(46, 0.9))], 0.4).mono(), 0.2, 0.4)))
    };
    assert!(tail(&[("hats decay", 0.2)]) < tail(&[]) - 20.0);
}

#[test]
fn hard_hits_are_brighter() {
    for (id, keys, hz) in [
        ("kit.tight", [36u8, 38, 42, 48], 3000.0),
        ("kit.eight", [36, 38, 42, 48], 3000.0),
        ("thump", [36, 38, 42, 48], 3000.0),
        ("sampler", [48, 60, 64, 72], 1500.0),
        ("sampler.brass", [48, 60, 64, 72], 1500.0),
        ("sampler.upright", [28, 36, 43, 50], 800.0),
        ("slices", [36, 37, 38, 39], 3000.0),
    ] {
        let p = patch(id).expect("a device");
        for key in keys {
            let hit = |v: f32| play(&p, &[], &[(0.0, Event::on(key, v))], 0.4).mono();
            let (soft, hard) = (hit(0.3), hit(1.0));
            // Hats are all treble; ask higher up. High notes start higher up.
            let hz = match key {
                42 if hz == 3000.0 => 9000.0,
                k if id.starts_with("sampler") => (4.5 * math::note_to_hz(k as f32)).max(hz),
                _ => hz,
            };
            let (a, b) = (treble(&soft, hz), treble(&hard, hz));
            println!("{id:<16} {key}: soft {:>6.1} dB, treble {a:>6.1}; hard {:>6.1} dB, treble {b:>6.1}", db(rms(&soft)), db(rms(&hard)));
            assert!(db(rms(&hard)) > db(rms(&soft)) + 4.0, "{id} key {key} ignores velocity");
            assert!(b > a + 1.0, "{id} key {key}: treble {a:.1} soft, {b:.1} hard");
        }
    }
}

#[test]
fn layers_join_without_a_jump() {
    let p = patch("kit.tight").expect("kit");
    for id in ["tight", "room", "dusty", "eight", "nine", "break", "metal", "glitch"] {
        let p = patch(&format!("kit.{id}")).unwrap_or_else(|| p.clone());
        for key in [36, 38, 42] {
            let hit = |v: f32| db(rms(&play(&p, DRY, &[(0.0, Event::on(key, v))], 0.3).mono()));
            let (below, above) = (hit(0.54), hit(0.56));
            println!("{id:<7} {key}: {below:.1} → {above:.1} dB");
            assert!((above - below).abs() < 4.5, "{id} key {key}: {below:.1} to {above:.1} dB");
        }
    }
}

#[test]
fn thump_is_tuned_and_shaped() {
    let p = patch("thump").expect("thump");
    let bare = |more: &[(&'static str, f32)]| [DRY, more].concat();
    for hz in [41.0, 49.0, 62.0] {
        let x = play(&p, &bare(&[("kick tune", hz), ("kick decay", 1.5)]), &[(0.0, Event::on(36, 0.8))], 1.0).mono();
        let got = pitch(span(&x, 0.35, 0.85), SR, 30.0, 100.0);
        assert!((got / hz - 1.0).abs() < 0.02, "kick at {got:.1} Hz instead of {hz}");
    }
    // It starts higher and falls.
    let x = play(&p, &bare(&[]), &[(0.0, Event::on(36, 1.0))], 0.5).mono();
    let early = span(&x, 0.0, 0.04).windows(2).filter(|w| w[0] * w[1] < 0.0).count() as f32 / 0.08;
    assert!(early > 75.0, "the kick starts at {early:.0} Hz");
    // Toms climb with the keys.
    let toms: Vec<f32> = [41u8, 43, 45, 47, 48, 50]
        .iter()
        .map(|k| pitch(span(&play(&p, &bare(&[("tom decay", 1.5)]), &[(0.0, Event::on(*k, 0.8))], 0.8).mono(), 0.3, 0.7), SR, 50.0, 400.0))
        .collect();
    assert!(toms.windows(2).all(|w| w[1] > w[0] * 1.03), "toms at {toms:.0?} Hz");
    // Skin between 170 and 210 Hz, wires above, hats at the top.
    let snare = play(&p, &bare(&[]), &[(0.0, Event::on(38, 0.9))], 0.3).mono();
    let (bin, s) = innards_dsp::testkit::spectrum(&snare, SR);
    let peak = (1..(1000.0 / bin) as usize).max_by(|a, b| s[*a].total_cmp(&s[*b])).unwrap_or(0) as f32 * bin;
    assert!((165.0..230.0).contains(&peak), "snare body at {peak:.0} Hz");
    assert!(treble(&snare, 2500.0) > -14.0);
    let hat = play(&p, &bare(&[]), &[(0.0, Event::on(42, 0.9))], 0.3).mono();
    assert!(treble(&hat, 6000.0) > -3.0, "hat: {:.1} dB above 6 kHz", treble(&hat, 6000.0));
}

#[test]
fn samplers_are_in_tune_between_the_samples() {
    for (id, keys) in [("sampler", vec![45u8, 57, 70]), ("sampler.strings", vec![42, 56, 69]), ("sampler.upright", vec![31, 40]), ("sampler.flute", vec![67, 77])] {
        let p = patch(id).expect("a sampler");
        for key in keys {
            let knobs = [("chorus", 0.0), ("hall", 0.0), ("vibrato", 0.0)];
            let x = play(&p, &knobs, &[(0.0, Event::on(key, 0.8))], 1.6).mono();
            let hz = math::note_to_hz(key as f32);
            let cents = 1200.0 * (pitch(span(&x, 0.4, 1.5), SR, hz * 0.7, hz * 1.5) / hz).log2();
            println!("{id} key {key}: {cents:+.1} cents");
            assert!(cents.abs() < 16.0, "{id} key {key} is {cents:+.1} cents off");
        }
    }
}

#[test]
fn held_notes_hold_and_released_ones_stop() {
    for id in ["sampler.choir", "sampler.strings", "sampler.brass", "sampler.flute"] {
        let p = patch(id).expect("a sampler");
        let knobs = [("hall", 0.0), ("release", 0.2)];
        let x = play(&p, &knobs, &[(0.0, Event::on(66, 0.8)), (8.0, Event::off(66))], 9.5).mono();
        let (early, late, gone) = (db(rms(span(&x, 1.0, 2.0))), db(rms(span(&x, 7.0, 8.0))), db(rms(span(&x, 9.0, 9.4))));
        assert!((early - late).abs() < 3.0, "{id}: {early:.1} dB, later {late:.1} dB");
        assert!(gone < early - 50.0, "{id}: {gone:.1} dB after the release");
    }
}

#[test]
fn slices_cut_each_other_and_play_the_loop_back() {
    let p = samplers::slices("test", "factory/loops/break/brickwork 96");
    let s = factory::get("factory/loops/break/brickwork 96").expect("the loop");
    // Every slice at its own time gives the loop again.
    let events: Vec<_> = s.slices.iter().enumerate().map(|(i, at)| (*at as f32 / SR + 1e-5, Event::on(36 + i as u8, 1.0))).collect();
    let knobs = [("drive", 0.0), ("press", 0.0)];
    let x = play(&p, &knobs, &events, 4.9).mono();
    let want: Vec<f32> = s.channels[0].iter().zip(&s.channels[1]).map(|(l, r)| 0.5 * (l + r)).collect();
    // The desk may delay it all by a few samples.
    let like = |lag: usize| {
        let n = 200_000;
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| (a * b) as f64).sum::<f64>();
        let (a, b) = (&x[lag..lag + n], &want[..n]);
        dot(a, b) / (dot(a, a) * dot(b, b)).sqrt()
    };
    let best = (0..600).map(like).fold(0.0, f64::max);
    assert!(best > 0.97, "the slices only resemble the loop: {best:.3}");
    // A later slice silences an earlier, longer one.
    let long = play(&p, &knobs, &[(0.0, Event::on(36, 1.0))], 0.4).mono();
    let cut = play(&p, &knobs, &[(0.0, Event::on(36, 1.0)), (0.05, Event::on(40, 0.02))], 0.4).mono();
    assert!(db(rms(span(&cut, 0.08, 0.14))) < db(rms(span(&long, 0.08, 0.14))) - 15.0);
}

#[test]
fn deck_follows_the_keys_and_runs_down() {
    // A steady choir note stands in for the tape.
    let p = samplers::deck("test", "factory/tones/choir/oo d4");
    let knobs = [("wear", 0.0), ("wow", 0.0), ("hall", 0.0), ("fade out", 2.0), ("inertia", 0.1), ("splice", 0.05)];
    let hz = math::note_to_hz(62.0);
    for (key, times) in [(60u8, 1.0), (67, 1.4983), (48, 0.5)] {
        let x = play(&p, &knobs, &[(0.0, Event::on(key, 0.8))], 1.6).mono();
        let got = pitch(span(&x, 0.8, 1.5), SR, 80.0, 700.0) / hz;
        assert!((got / times - 1.0).abs() < 0.03, "key {key} plays at {got:.3}×");
    }
    let x = play(&p, &knobs, &[(0.0, Event::on(60, 0.8)), (1.0, Event::off(60))], 2.2).mono();
    let after = treble(span(&x, 1.05, 1.2), 200.0);
    let before = treble(span(&x, 0.7, 0.9), 200.0);
    assert!(before > after + 3.0, "the motor doesn't stop: {before:.1} then {after:.1} dB");
}

#[test]
fn grains_keep_the_pitch_at_any_place() {
    let p = samplers::grains("test", "factory/tones/choir/oo d4");
    for (key, place) in [(62u8, 0.2), (69, 0.5), (57, 0.8)] {
        let knobs = [("position", place), ("shimmer", 0.0), ("hall", 0.0), ("echo", 0.0), ("drift", 0.0)];
        let x = play(&p, &knobs, &[(0.0, Event::on(key, 0.8))], 2.0).mono();
        let hz = math::note_to_hz(key as f32);
        let got = pitch(span(&x, 0.8, 1.9), SR, hz * 0.7, hz * 1.4);
        assert!((1200.0 * (got / hz).log2()).abs() < 25.0, "key {key} at {got:.1} Hz instead of {hz:.1}");
    }
}
