//! Does every factory circuit do its job across its pots?

mod support;

use support::*;

fn tone_of(key: &str, set: &[(&str, f32)], hz: f32, amp: f32) -> Vec<f32> {
    let mut b = Bench::stock(key, 2);
    for (pot, v) in set {
        b.set(pot, *v);
    }
    b.tone(hz, amp, 0.4, 0.3)
}

fn thd_of(key: &str, set: &[(&str, f32)], amp: f32) -> f32 {
    thd(&tone_of(key, set, 220.0, amp), 220.0, SR)
}

fn gains(key: &str, set: &[(&str, f32)], out: usize, amp: f32, freqs: &[f32]) -> Vec<f32> {
    let mut b = Bench::stock(key, 2);
    for (pot, v) in set {
        b.set(pot, *v);
    }
    b.response(out, amp, freqs)
}

/// Frequency and height of the tallest peak between two frequencies.
fn summit(key: &str, set: &[(&str, f32)], lo: f32, hi: f32) -> (f32, f32) {
    let f = log_freqs(lo, hi, 60);
    let g = gains(key, set, 0, 0.02, &f);
    let (i, top) = g.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap();
    (f[i], *top)
}

/// Where a low-pass has lost 3 dB per pole against its level at 20 Hz.
fn corner(key: &str, cutoff: f32, poles: f32) -> f32 {
    let f = log_freqs(20.0, 20_000.0, 60);
    let g = gains(key, &[("Cutoff", cutoff), ("Resonance", 0.0)], 0, 0.02, &f);
    let want = g[0] - 3.0 * poles;
    let below = g.iter().position(|v| *v < want);
    below.map_or(20_000.0, |i| {
        let t = (g[i - 1] - want) / (g[i - 1] - g[i]);
        f[i - 1] * (f[i] / f[i - 1]).powf(t)
    })
}

/// Pitch the filter sings at with full resonance after a nudge, and how loud.
fn song(key: &str, cutoff: f32) -> (f32, f32) {
    let mut b = Bench::stock(key, 2);
    b.set("Cutoff", cutoff).set("Resonance", 1.0);
    let n = 2 * SR as usize;
    let y = b.run(&[&hits(SR, n, &[0.0], 0.004)], n).swap_remove(0);
    let end = &y[n - 24_000..];
    (pitch(end, SR), peak(end))
}

#[test]
fn drive_pots_add_distortion() {
    for (key, pot, clean, dirty) in [
        ("diode-clipper", "Drive", 0.02, 0.3),
        ("overdrive", "Drive", 0.01, 0.12),
        ("distortion", "Drive", 0.30, 0.38),
        ("inverter-drive", "Drive", 0.01, 0.25),
        ("triode-preamp", "Drive", 0.01, 0.15),
        ("valve-preamp", "Gain", 0.05, 0.3),
        ("power-stage", "Drive", 0.01, 0.04),
    ] {
        let sweep = [0.0, 0.4, 0.7, 1.0].map(|v| thd_of(key, &[(pot, v)], 0.5));
        println!("{key}: THD {sweep:.3?}");
        assert!(sweep[0] < clean, "{key} is dirty at rest: {sweep:?}");
        assert!(sweep[3] > dirty, "{key} stays clean: {sweep:?}");
        assert!(sweep.windows(2).all(|w| w[1] > 0.95 * w[0]), "{key}: {sweep:?}");
    }
}

#[test]
fn harmonics_have_the_right_character() {
    // Symmetrical clippers make odd harmonics only.
    for key in ["diode-clipper", "overdrive", "distortion", "power-stage"] {
        let h = harmonics(&tone_of(key, &[("Drive", 0.9)], 220.0, 0.5), 220.0, SR, 6);
        println!("{key}: {h:.1?}");
        assert!(h[1] < h[2] - 8.0 && h[3] < h[4] - 5.0, "{key}: {h:?}");
    }
    // Triodes and JFETs lean to one side: the second harmonic leads.
    for (key, pot) in [("triode-preamp", "Drive"), ("jfet-boost", "Boost")] {
        let h = harmonics(&tone_of(key, &[(pot, 0.6)], 220.0, 0.5), 220.0, SR, 6);
        println!("{key}: {h:.1?}");
        assert!(h[1] > h[2] + 12.0 && h[2] > h[3], "{key}: {h:?}");
    }
    // Hard clipping is richer up high than soft clipping.
    let ninth = |key: &str| {
        let y = tone_of(key, &[("Drive", 1.0)], 220.0, 0.5);
        harmonics(&y, 220.0, SR, 9)[8]
    };
    assert!(ninth("distortion") > ninth("overdrive") + 6.0);
}

#[test]
fn fuzzes_are_lopsided_and_bias_starves_them() {
    for key in ["fuzz-germanium", "fuzz-silicon"] {
        let y = tone_of(key, &[], 220.0, 0.5);
        let h = harmonics(&y, 220.0, SR, 6);
        println!("{key}: THD {:.2}, {h:.1?}", thd(&y, 220.0, SR));
        assert!(thd(&y, 220.0, SR) > 0.35);
        assert!(h[1] > -35.0 && h[2] > -25.0, "{key}: {h:?}");
        let level = |bias: f32| rms(&tone_of(key, &[("Bias", bias)], 220.0, 0.5));
        assert!(level(1.0) < 0.3 * level(0.0));
    }
}

#[test]
fn octave_fuzz_doubles_the_note() {
    let h = |octave: f32| harmonics(&tone_of("octave-fuzz", &[("Octave", octave)], 220.0, 0.5), 220.0, SR, 4);
    let (off, on) = (h(0.0), h(1.0));
    println!("second harmonic: {:.1} dB off, {:.1} dB on", off[1], on[1]);
    assert!(off[1] < 0.0 && on[1] > 20.0);
}

#[test]
fn cutoffs_sweep_the_musical_range_evenly() {
    for (key, poles) in [
        ("transistor-ladder", 4.0),
        ("diode-ladder", 4.0),
        ("screaming-filter", 2.0),
        ("ota-filter", 2.0),
        ("state-variable", 2.0),
    ] {
        let f = [0.0, 0.25, 0.5, 0.75, 1.0].map(|c| corner(key, c, poles));
        println!("{key}: {f:.0?} Hz");
        assert!((20.0..80.0).contains(&f[0]), "{key}: {f:?}");
        assert!(f[4] > 5_000.0, "{key}: {f:?}");
        // Roughly one to four octaves per quarter turn.
        assert!(f.windows(2).all(|w| (1.8..16.0).contains(&(w[1] / w[0]))), "{key}: {f:?}");
    }
}

#[test]
fn filter_slopes() {
    for (key, cutoff, per_octave) in
        [("transistor-ladder", 0.4, 24.0), ("screaming-filter", 0.4, 12.0), ("ota-filter", 0.2, 12.0)]
    {
        let g = gains(key, &[("Cutoff", cutoff), ("Resonance", 0.0)], 0, 0.2, &[4_000.0, 8_000.0]);
        println!("{key}: {:.1} dB per octave", g[0] - g[1]);
        assert!((g[0] - g[1] - per_octave).abs() < 1.5, "{key}: {g:?}");
    }
    // The diode ladder's rungs lean on each other: softer to begin with.
    let slope = |key: &str| {
        let f = corner(key, 0.5, 1.0);
        let g = gains(key, &[("Cutoff", 0.5), ("Resonance", 0.0)], 0, 0.02, &[f, 4.0 * f]);
        g[0] - g[1]
    };
    assert!(slope("diode-ladder") < slope("transistor-ladder") - 6.0);
}

#[test]
fn ladders_sing_in_tune() {
    for key in ["transistor-ladder", "diode-ladder", "screaming-filter"] {
        let songs = [0.25, 0.5, 0.75].map(|c| song(key, c));
        println!("{key}: {songs:.2?}");
        assert!(songs.iter().all(|s| s.1 > 0.05), "{key} is silent: {songs:?}");
        // Equal turns make equal intervals, within a third.
        let steps = [songs[1].0 / songs[0].0, songs[2].0 / songs[1].0];
        assert!((steps[0] / steps[1]).log2().abs() < 0.35, "{key}: {songs:?}");
    }
    // Theory: a four-pole ladder oscillates where each pole is 45° down.
    let f = corner("transistor-ladder", 0.5, 4.0);
    let (sung, _) = song("transistor-ladder", 0.5);
    println!("transistor-ladder: -12 dB at {f:.0} Hz, sings at {sung:.0} Hz");
    assert!((sung / f).log2().abs() < 0.12);
}

#[test]
fn resonance_makes_a_peak() {
    for key in ["transistor-ladder", "screaming-filter", "ota-filter", "state-variable"] {
        let at = |q: f32| {
            let set = [("Cutoff", 0.5), ("Resonance", q)];
            summit(key, &set, 200.0, 4_000.0).1 - gains(key, &set, 0, 0.02, &[40.0])[0]
        };
        let peaks = [0.0, 0.5, 0.75].map(at);
        println!("{key}: peaks {peaks:.1?} dB over the bass");
        assert!(peaks[0] < 1.0 && peaks[1] > peaks[0] + 1.0 && peaks[2] > peaks[1] + 2.0);
    }
}

#[test]
fn screaming_filter_is_caught_by_its_diodes() {
    let loud = |amp: f32| {
        let mut b = Bench::stock("screaming-filter", 2);
        b.set("Resonance", 1.0).set("Cutoff", 0.5);
        peak(&b.tone(110.0, amp, 0.5, 0.3))
    };
    assert!(loud(0.0) > 0.5 && loud(1.0) < 3.0);
}

#[test]
fn state_variable_outputs_add_up() {
    let f = [100.0, 430.0, 6_000.0];
    let set = [("Cutoff", 0.5), ("Resonance", 0.3)];
    let [low, band, high] = [0, 1, 2].map(|o| gains("state-variable", &set, o, 0.05, &f));
    assert!(low[0] > low[2] + 30.0 && high[2] > high[0] + 20.0);
    assert!(band[1] > band[0] + 5.0 && band[1] > band[2] + 10.0);
}

#[test]
fn wah_glides() {
    let peaks = [0.0, 0.5, 1.0].map(|w| summit("wah", &[("Wah", w)], 200.0, 4_000.0));
    println!("wah: {peaks:.1?}");
    assert!((350.0..500.0).contains(&peaks[0].0) && (1_800.0..2_800.0).contains(&peaks[2].0));
    let set = [("Wah", 0.5)];
    let g = gains("wah", &set, 0, 0.02, &[peaks[1].0, 3.0 * peaks[1].0]);
    assert!(g[0] > g[1] + 12.0);
}

#[test]
fn tone_controls_work() {
    for (key, pot, hz, range) in [
        ("tone-stack", "Treble", 5_000.0, 10.0),
        ("tone-stack", "Bass", 60.0, 12.0),
        ("tone-stack", "Mid", 500.0, 6.0),
        ("overdrive", "Tone", 3_000.0, 15.0),
        ("distortion", "Filter", 5_000.0, 15.0),
        ("inverter-drive", "Tone", 5_000.0, 12.0),
        ("valve-preamp", "Treble", 5_000.0, 10.0),
        ("valve-preamp", "Bass", 60.0, 10.0),
        ("valve-preamp", "Middle", 500.0, 6.0),
    ] {
        let g = [0.0, 1.0].map(|v| gains(key, &[(pot, v)], 0, 0.005, &[hz])[0]);
        println!("{key}: {pot} moves {hz} Hz by {:.1} dB", g[1] - g[0]);
        assert!(g[1] - g[0] > range, "{key} {pot}: {g:?}");
    }
}

#[test]
fn ring_modulator_makes_sums_and_differences() {
    let n = SR as usize;
    let mut b = Bench::stock("ring-modulator", 2);
    let y = &b.run(&[&sine(300.0, 0.5, SR, n), &sine(1_000.0, 1.0, SR, n)], n)[0][n / 2..];
    let at = |hz| db(level_at(y, hz, SR));
    println!("sidebands {:.1} {:.1}, signal {:.1}, carrier {:.1}", at(700.0), at(1_300.0), at(300.0), at(1_000.0));
    assert!(at(700.0) > -15.0 && at(1_300.0) > -15.0);
    assert!(at(300.0) < at(700.0) - 40.0 && at(1_000.0) < at(700.0) - 40.0);
}

#[test]
fn phaser_has_two_gliding_notches() {
    let f = log_freqs(30.0, 15_000.0, 120);
    let mut last = 0.0;
    for sweep in [0.25, 0.5, 0.75] {
        let g = gains("jfet-phaser", &[("Sweep", sweep), ("Feedback", 0.0)], 0, 0.1, &f);
        let notches: Vec<f32> = (1..f.len() - 1)
            .filter(|i| g[*i] < g[i - 1] && g[*i] <= g[i + 1] && g[*i] < -6.0)
            .map(|i| f[i])
            .collect();
        println!("phaser at {sweep}: notches {notches:.0?}");
        assert_eq!(notches.len(), 2, "{g:?}");
        assert!(notches[0] > 1.5 * last);
        // Theory for four equal stages: tan(22.5°) and tan(67.5°), 5.83 apart.
        assert!((notches[1] / notches[0] / 5.83).log2().abs() < 0.3);
        last = notches[0];
    }
}

#[test]
fn compressor_compresses() {
    let level = |amp: f32| {
        let mut b = Bench::stock("fet-compressor", 2);
        b.set("Input", 1.0);
        db(peak(&b.tone(220.0, amp, 1.0, 0.2)))
    };
    let soft = level(0.02) - level(0.01);
    let hard = level(1.0) - level(0.1);
    println!("6 dB more in: {soft:.1} dB quiet; 20 dB more in: {hard:.1} dB loud");
    assert!(soft > 5.5 && hard < 3.0);
    // Release: gain comes back sooner when turned down.
    let recovered = |release: f32| {
        let mut b = Bench::stock("fet-compressor", 2);
        b.set("Release", release).set("Input", 1.0);
        let n = SR as usize;
        let x: Vec<f32> = sine(440.0, 1.0, SR, n).iter().enumerate()
            .map(|(i, v)| if i < n / 2 { *v } else { 0.01 * v }).collect();
        let y = b.run(&[&x], n).swap_remove(0);
        peak(&y[n / 2 + 9_600..n / 2 + 12_000])
    };
    assert!(recovered(0.0) > 2.0 * recovered(1.0));
}

/// Pitch and level of a drum over time after one trigger at 20 ms.
fn strike(key: &str, set: &[(&str, f32)]) -> Vec<f32> {
    let mut b = Bench::stock(key, 2);
    for (pot, v) in set {
        b.set(pot, *v);
    }
    let n = 2 * SR as usize;
    b.run(&[&hits(SR, n, &[0.02], 0.002), &noise(n)], n)[0][960..].to_vec()
}

/// Seconds until a hit has died down by 20 dB.
fn length(y: &[f32]) -> f32 {
    let top = peak(y);
    let last = y.chunks(480).rposition(|c| peak(c) > 0.1 * top).unwrap_or(0);
    (last + 1) as f32 * 0.01
}

#[test]
fn kick_pitch_decay_and_punch() {
    // Theory: f = 1 / (2π·C·√(R1·R2)), R2 with the trigger's 220 kΩ across it.
    for pitch_pot in [0.0, 0.5, 1.0] {
        let r2 = 3.3e3 + 10e3 * (1.0 - pitch_pot);
        let r2 = 1.0 / (1.0 / r2 + 1.0 / 230e3);
        let r1 = 330e3 + 1e6 * (1.0 - pitch_pot);
        let want = 1.0 / (std::f32::consts::TAU * 33e-9 * f32::sqrt(r1 * r2));
        let y = strike("kick", &[("Pitch", pitch_pot), ("Punch", 0.0), ("Decay", 0.8)]);
        let got = pitch(&y[4_800..12_000], SR);
        println!("kick: {got:.1} Hz, theory {want:.1} Hz");
        assert!((got / want - 1.0).abs() < 0.03);
    }
    let lengths = [0.0, 0.5, 1.0].map(|d| length(&strike("kick", &[("Decay", d)])));
    println!("kick: lasts {lengths:.2?} s");
    assert!(lengths[0] < 0.15 && lengths[1] > 0.3 && lengths[2] > 0.6 && lengths[2] < 1.9);
    let y = strike("kick", &[("Punch", 0.7)]);
    let (start, end) = (pitch(&y[..1_800], SR), pitch(&y[9_600..19_200], SR));
    println!("kick: starts at {start:.0} Hz, ends at {end:.0} Hz");
    assert!(start > 1.4 * end);
}

#[test]
fn a_trigger_of_any_length_will_do() {
    for key in ["kick", "tom", "snare", "cowbell"] {
        let level = |len: f32| {
            let n = SR as usize / 2;
            peak(&Bench::stock(key, 2).run(&[&hits(SR, n, &[0.02], len)], n)[0])
        };
        let (short, long) = (level(0.001), level(0.05));
        assert!(short > 0.6 * long && short > 0.3, "{key}: {short} {long}");
    }
}

#[test]
fn toms_ring_and_bend() {
    let y = strike("tom", &[("Bend", 1.0), ("Decay", 1.0), ("Pitch", 0.0)]);
    let (start, end) = (pitch(&y[..3_600], SR), pitch(&y[24_000..40_000], SR));
    println!("tom: {start:.1} Hz sinks to {end:.1} Hz, lasts {:.2} s", length(&y));
    assert!(start > 1.04 * end);
    assert!(peak(&y[80_000..]) < 0.01, "it must die away");
    let tuned = [0.0, 1.0].map(|p| pitch(&strike("tom", &[("Pitch", p)])[2_400..6_000], SR));
    assert!(tuned[1] > 3.0 * tuned[0]);
}

#[test]
fn snare_has_a_shell_and_wires() {
    let shell = strike("snare", &[("Wires", 0.0)]);
    let both = strike("snare", &[("Wires", 1.0)]);
    let bright = |y: &[f32]| {
        // Energy of the difference between samples: high frequencies.
        rms(&y[2_400..4_800].windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>())
    };
    assert!(bright(&both) > 10.0 * bright(&shell));
    assert!((150.0..230.0).contains(&pitch(&shell[2_400..4_800], SR)));
    let snap = [0.0, 1.0].map(|v| length(&strike("snare", &[("Snap", v), ("Wires", 1.0)])));
    println!("snare: noise lasts {snap:.2?} s");
    assert!(snap[1] > 1.5 * snap[0]);
}

#[test]
fn cowbell_is_two_square_waves() {
    let y = strike("cowbell", &[("Decay", 1.0)]);
    let y = &y[960..12_000];
    // Theory: a symmetrical Schmitt oscillator runs at 1 / (2·ln 3·R·C); an
    // output that sags a little just before it flips makes it faster.
    for r in [39e3 * 1.5, 27e3 * 1.5] {
        let f = 1.0 / (2.0 * 3f32.ln() * r * 15e-9);
        let best = log_freqs(0.9 * f, 1.1 * f, 80)
            .into_iter()
            .max_by(|a, b| level_at(y, *a, SR).total_cmp(&level_at(y, *b, SR)))
            .unwrap();
        println!("cowbell: {best:.0} Hz, theory {f:.0} Hz");
        assert!((1.0..1.08).contains(&(best / f)));
    }
}

/// The clocked cowbell sounds what it is fed, as loud as the one with its
/// own oscillators, and only when struck.
#[test]
fn clocked_cowbell_chops_what_it_is_fed() {
    let n = 24_000;
    let square = |hz: f32| (0..n).map(|i| if (i as f32 * hz / SR).fract() < 0.5 { 1.0 } else { -1.0 }).collect::<Vec<f32>>();
    let (low, high) = (square(545.0), square(815.0));
    let play = |trigger: &[f32]| Bench::stock("cowbell-gate", 2).run(&[trigger, &low, &high], n).swap_remove(0);
    let y = play(&hits(SR, n, &[0.0], 0.002));
    let own = peak(&strike("cowbell", &[]));
    let still = peak(&play(&vec![0.0; n]));
    println!("clocked cowbell: peak {:.2}, with oscillators {own:.2}, untouched {still:.4}", peak(&y));
    assert!((0.7..1.4).contains(&(peak(&y) / own)));
    assert!(still < 0.01 * peak(&y));
    for f in [545.0, 815.0] {
        assert!(level_at(&y[..9600], f, SR) > 4.0 * level_at(&y[..9600], f * 1.12, SR));
    }
    let (early, late) = (rms(&y[..2400]), rms(&y[n - 2400..]));
    assert!(late < 0.05 * early, "still ringing after half a second");
}
