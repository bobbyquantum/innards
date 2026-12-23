//! A singer whose movements are known, listened to and compared.

use super::truth::{Take, sing};
use crate::kernel::{BLOCK, Config, Kernel, SamplePool};
use crate::singer::mouth;
use crate::singer::preset;
use crate::testkit::make;

const SR: f32 = 48_000.0;
const OUTS: usize = 11;
const NOTE: usize = 0;
const VOICE: usize = 1;
const BREATH: usize = 3;
const JAW: usize = 4;
const NOSE: usize = 7;
const SHUT: usize = 8;
const HISS: usize = 9;
const GATE: usize = 10;

fn ear() -> Box<dyn Kernel> {
    make("mimic", &Config::default(), SR, &SamplePool::default())
}

/// All outputs for a sound, the kernel's delay taken out.
fn listen(k: &mut dyn Kernel, x: &[f32], size: f32, learn: f32) -> Vec<Vec<f32>> {
    let knobs = [size, learn, 0.5, 0.0].map(|v| [v; BLOCK]);
    let late = k.latency();
    let mut all = vec![Vec::new(); OUTS];
    let mut padded = x.to_vec();
    padded.resize((x.len() + late).next_multiple_of(BLOCK), 0.0);
    for x in padded.chunks(BLOCK) {
        let mut o = vec![[0.0; BLOCK]; OUTS];
        let ins: Vec<&[f32]> = std::iter::once(x).chain(knobs.iter().map(|k| k.as_slice())).collect();
        k.process(&ins, &mut o.iter_mut().map(|v| v.as_mut_slice()).collect::<Vec<_>>());
        for (all, o) in all.iter_mut().zip(&o) {
            all.extend(o);
        }
    }
    all.iter_mut().for_each(|a| drop(a.drain(..late)));
    all
}

fn song(who: &str, low: f32) -> (Take, f32) {
    let who = preset(who).expect("a voice");
    let words = ["ver", "moon", "light", "on", "the", "wa-", "ter", "sing", "for", "me", "now", "good", "boys", "see", "too", "far", "bed", "man"];
    let notes: Vec<_> =
        words.iter().enumerate().map(|(i, w)| (0.2 + 0.4 * i as f64, 0.4, low + [0.0, 2.0, 4.0, 5.0][i % 4], *w)).collect();
    (sing(&notes, who, &[], SR), who.get("gender").expect("a size"))
}

/// Moments of open, sounding vowels.
fn vowels(t: &Take) -> impl Iterator<Item = (usize, usize)> + '_ {
    (0..t.phone.len()).map(|b| (b, b * BLOCK + BLOCK - 1)).filter(|(_, at)| {
        let w = |i: usize| t.wires[i][*at];
        w(VOICE) > 0.25 && w(NOSE) < 0.2 && w(SHUT) < 0.1
    })
}

/// Mean error of the first three formants in percent.
fn formant_error(t: &Take, o: &[Vec<f32>], size: f32) -> [f32; 3] {
    let (mut sum, mut n) = ([0.0; 3], 0.0);
    for (b, at) in vowels(t).filter(|v| o[VOICE][v.1] > 0.05) {
        let f = mouth::formants(std::array::from_fn(|i| o[JAW + i][at]), size);
        for i in 0..3 {
            sum[i] += 100.0 * (f[i].exp2() / t.formants[b][i] - 1.0).abs();
        }
        n += 1.0;
    }
    assert!(n > 500.0, "hardly anything heard");
    sum.map(|s| s / n)
}

#[test]
fn sees_the_mouth_move() {
    for (who, low, most) in [("Bram", 43.0, [8.0, 5.0, 4.0]), ("Milo", 52.0, [8.0, 5.0, 4.0]), ("Ada", 60.0, [9.0, 5.0, 4.0]), ("Sprite", 70.0, [16.0, 6.0, 5.0])] {
        let (t, size) = song(who, low);
        let o = listen(ear().as_mut(), &t.audio, size, 0.0);
        let e = formant_error(&t, &o, size);
        println!("{who}: {e:.1?} %");
        assert!(e.iter().zip(most).all(|(e, m)| *e < m), "{who}: {e:?} %");
    }
}

#[test]
fn hears_the_note_and_when_there_is_one() {
    let (t, size) = song("Milo", 52.0);
    let o = listen(ear().as_mut(), &t.audio, size, 0.0);
    let mut cents: Vec<f32> = vowels(&t).map(|(_, at)| 100.0 * (o[NOTE][at] - t.wires[NOTE][at]).abs()).collect();
    cents.sort_by(f32::total_cmp);
    assert!(cents[cents.len() / 2] < 10.0, "{} cents off", cents[cents.len() / 2]);
    let missed = vowels(&t).filter(|(_, at)| o[VOICE][*at] < 0.05).count() as f32 / vowels(&t).count() as f32;
    assert!(missed < 0.05, "missed {missed}");
    assert!(o[VOICE][..SR as usize / 10].iter().all(|v| *v < 0.01), "a voice before anybody sang");
}

#[test]
fn finds_out_how_large_somebody_is() {
    for (who, low) in [("Bram", 43.0), ("Milo", 52.0), ("Ada", 60.0), ("Sprite", 68.0)] {
        let (t, size) = song(who, low);
        let mut k = ear();
        listen(k.as_mut(), &t.audio, 0.0, 1.0);
        let mut seen = [0.0; 16];
        k.telemetry(&mut seen);
        println!("{who}: {size} heard as {}", seen[7]);
        assert!((seen[7] - size).abs() < 0.4, "{who} is {size}, not {}", seen[7]);
    }
}

#[test]
fn hiss_comes_at_the_right_moment() {
    let (t, size) = song("Milo", 52.0);
    let o = listen(ear().as_mut(), &t.audio, size, 0.0);
    // Loudness of the hiss in steps of 2 ms, shifted against the truth.
    let loud = |x: &[f32]| -> Vec<f32> { x.chunks(96).map(|c| c.iter().map(|v| v * v).sum::<f32>().sqrt()).collect() };
    let (want, got) = (loud(&t.wires[HISS]), loud(&o[HISS]));
    let alike = |by: i64| -> f32 {
        want.iter().enumerate().map(|(i, w)| w * got.get((i as i64 + by) as usize).copied().unwrap_or(0.0)).sum()
    };
    let best = (-15..=15).max_by(|a, b| alike(*a).total_cmp(&alike(*b))).unwrap_or(99);
    assert!(best.abs() <= 1, "hiss is {} ms late", best * 2);
}

#[test]
fn a_nose_is_told_from_a_mouth() {
    let (t, size) = song("Milo", 48.0);
    let o = listen(ear().as_mut(), &t.audio, size, 0.0);
    let share = |hum: bool| {
        let at = |b: usize| b * BLOCK + BLOCK - 1;
        let of: Vec<usize> = (0..t.phone.len())
            .map(at)
            .filter(|a| t.wires[VOICE][*a] > 0.2 && if hum { t.wires[NOSE][*a] > 0.9 } else { t.wires[NOSE][*a] < 0.1 })
            .collect();
        of.iter().filter(|a| o[NOSE][**a] > 0.5).count() as f32 / of.len() as f32
    };
    let (right, wrong) = (share(true), share(false));
    println!("m, n and ng found {right:.2}, imagined {wrong:.2}");
    assert!(right > 0.6 && wrong < 0.05, "found {right}, imagined {wrong}");
}

#[test]
fn a_quiet_microphone_is_learnt() {
    let (t, size) = song("Milo", 52.0);
    let soft: Vec<f32> = t.audio.iter().map(|x| 0.2 * x).collect();
    let mean = |x: &[f32]| {
        let o = listen(ear().as_mut(), x, size, 1.0);
        // The second half: by then it knows.
        let half = o[VOICE].len() / 2;
        o[VOICE][half..].iter().sum::<f32>() / half as f32
    };
    let (loud, soft) = (mean(&t.audio), mean(&soft));
    assert!((soft / loud).log2().abs() < 0.5, "{loud} {soft}");
}

#[test]
fn silence_is_silence_and_reset_forgets() {
    let mut k = ear();
    let quiet = listen(k.as_mut(), &vec![0.0; 24_000], 0.0, 1.0);
    for i in [VOICE, BREATH, HISS, GATE] {
        assert!(quiet[i].iter().all(|v| v.abs() < 1e-6), "output {i} is not silent");
    }
    let (t, _) = song("Ada", 60.0);
    k.reset();
    let first = listen(k.as_mut(), &t.audio[..96_000], 0.0, 1.0);
    k.reset();
    let again = listen(k.as_mut(), &t.audio[..96_000], 0.0, 1.0);
    assert!(first == again, "something survived the reset");
}

#[test]
fn is_quick_enough_to_sing_along() {
    for (mode, most) in [(0, 0.030), (1, 0.0215)] {
        for sr in [22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            let k = make("mimic", &Config { mode, ..Config::default() }, sr, &SamplePool::default());
            let late = k.latency() as f32 / sr;
            println!("mode {mode} at {sr}: {:.1} ms", 1000.0 * late);
            assert!(late < most, "{late} s at {sr} Hz");
        }
    }
}
