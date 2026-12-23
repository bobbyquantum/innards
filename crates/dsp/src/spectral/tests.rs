use crate::pitch::sing::{AH, EE, Sound, sing};
use crate::testkit::*;
use crate::{Config, SamplePool};

const SR: f32 = 48_000.0;

fn go(kind: &str, inputs: &[(&str, &[f32])], n: usize) -> (Vec<Vec<f32>>, usize) {
    let mut k = make(kind, &Config::default(), SR, &SamplePool::default());
    let out = run(kind, k.as_mut(), inputs, n);
    (out, k.latency())
}

#[test]
fn looks() {
    let n = 96_000;
    let v = sing(SR, 2.0, AH, |t| if t < 1.4 { Sound::Voice(57.0) } else if t < 1.7 { Sound::Hiss } else { Sound::Silence }).audio;
    let saw: Vec<f32> = (0..n).map(|i| 0.3 * (2.0 * (i as f32 * 110.0 / SR).fract() - 1.0)).collect();
    let show = |name: &str, y: &[f32]| {
        println!("{name}: vowel {:.4} hiss {:.4} tail {:.5} peak {:.3}", rms(&y[20_000..60_000]), rms(&y[72_000..79_000]), rms(&y[92_000..]), peak(y));
    };
    show("voice", &v);
    show("vocoder", &go("vocoder", &[("voice", &v), ("carrier l", &saw), ("carrier r", &saw)], n).0[0]);
    show("robot", &go("robot", &[("in", &v)], n).0[0]);
    show("whisper", &go("robot", &[("in", &v), ("whisper", &[1.0])], n).0[0]);
    show("blur", &go("spectral.blur", &[("left", &v), ("right", &v), ("mix", &[1.0])], n).0[0]);
    show("gate", &go("spectral.gate", &[("left", &v), ("right", &v)], n).0[0]);
    show("shift", &go("spectral.shift", &[("left", &v), ("right", &v)], n).0[0]);
    let e = sing(SR, 2.0, EE, |_| Sound::Voice(50.0)).audio;
    for (p, b) in [(0.0, 0.0), (0.0, 1.0), (0.5, 0.5), (1.0, 1.0)] {
        show(&format!("morph {p} {b}"), &go("morph", &[("a left", &v), ("a right", &v), ("b left", &e), ("b right", &e), ("partials", &[p]), ("body", &[b])], n).0[0]);
    }
    show("e", &e);
    let gate: Vec<f32> = (0..n).map(|i| (i > 30_000) as u8 as f32).collect();
    show("freeze", &go("spectral.freeze", &[("left", &v), ("right", &v), ("freeze", &gate), ("dry", &[0.0])], n).0[0]);
}
