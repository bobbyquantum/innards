//! Fast, branch-free scalar maths that autovectorises. These are *the*
//! definitions used by the patch engine (including constant folding), so
//! results are identical everywhere.

/// sin(2π·x), x in cycles. Max error ≈ 5e-7 for |x| < 1.
#[inline(always)]
pub fn sin2pi(x: f32) -> f32 {
    // Reduce to [-0.5, 0.5], fold to [-0.25, 0.25], odd minimax polynomial.
    let x = x - round_fast(x);
    let a = x.abs();
    let folded = if a > 0.25 { 0.5 - a } else { a };
    let y = if x < 0.0 { -folded } else { folded };
    let z = y * y;
    y * (6.283_185_3
        + z * (-41.341_702 + z * (81.605_23 + z * (-76.704_4 + z * (42.011_79 + z * -14.406_17)))))
}

#[inline(always)]
fn round_fast(x: f32) -> f32 {
    (x + 0.5).floor()
}

/// 2^x. Relative error ≈ 2e-7 over the useful range; clamps to ±126.
#[inline(always)]
pub fn exp2(x: f32) -> f32 {
    let x = x.clamp(-126.0, 126.0);
    let i = round_fast(x);
    let f = x - i; // -0.5..=0.5, Cephes expf2 polynomial
    let p = 1.0
        + f * (0.693_147_2
            + f * (0.240_226_48
                + f * (0.055_503_324
                    + f * (0.009_618_437 + f * (0.001_339_887_4 + f * 0.000_153_533_62)))));
    f32::from_bits((((i as i32) + 127) << 23) as u32) * p
}

/// log2(x) for x > 0; −126 for anything else.
#[inline(always)]
pub fn log2(x: f32) -> f32 {
    if x > 1.2e-38 { x.log2() } else { -126.0 }
}

/// Smooth saturator: a rational tanh, exact slope 1 at 0, reaches ±1 and
/// stays there. Max absolute error against tanh ≈ 3e-4.
#[inline(always)]
pub fn tanh(x: f32) -> f32 {
    let x = x.clamp(-4.97, 4.97);
    let x2 = x * x;
    let a = x * (135_135.0 + x2 * (17_325.0 + x2 * (378.0 + x2)));
    let b = 135_135.0 + x2 * (62_370.0 + x2 * (3_150.0 + x2 * 28.0));
    (a / b).clamp(-1.0, 1.0)
}

#[inline(always)]
pub fn db_to_gain(db: f32) -> f32 {
    exp2(db * 0.166_096_4)
}
#[inline(always)]
pub fn gain_to_db(g: f32) -> f32 {
    log2(g.max(1e-9)) * 6.020_6
}
/// MIDI note → Hz.
#[inline(always)]
pub fn note_to_hz(n: f32) -> f32 {
    440.0 * exp2((n - 69.0) * (1.0 / 12.0))
}
#[inline(always)]
pub fn hz_to_note(hz: f32) -> f32 {
    69.0 + 12.0 * log2(hz * (1.0 / 440.0))
}
/// One-pole coefficient that covers 63% of a step in `seconds`.
#[inline(always)]
pub fn smooth_coef(seconds: f32, sr: f32) -> f32 {
    1.0 - (-1.0 / (seconds.max(1e-5) * sr)).exp()
}
/// Zero out denormals, infinities and NaN.
#[inline(always)]
pub fn clean(x: f32) -> f32 {
    if x.is_finite() && x.abs() > 1e-20 { x } else { 0.0 }
}
/// 4-point, 3rd-order Hermite interpolation; `t` in 0..1 between b and c.
#[inline(always)]
pub fn hermite(a: f32, b: f32, c: f32, d: f32, t: f32) -> f32 {
    let c1 = 0.5 * (c - a);
    let c2 = a - 2.5 * b + 2.0 * c - 0.5 * d;
    let c3 = 0.5 * (d - a) + 1.5 * (b - c);
    ((c3 * t + c2) * t + c1) * t + b
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn close_to_libm() {
        for i in -4000..4000 {
            let x = i as f32 * 0.003_7;
            let s = (x as f64 * std::f64::consts::TAU).sin() as f32;
            assert!((sin2pi(x) - s).abs() < 1e-4, "sin {x}: {} vs {s}", sin2pi(x));
            assert!((tanh(x) - x.tanh()).abs() < 5e-4, "tanh {x}");
            let e = (x as f64).exp2() as f32;
            assert!((exp2(x) / e - 1.0).abs() < 3e-6, "exp2 {x}: {} vs {e}", exp2(x));
        }
        assert_eq!(sin2pi(0.0), 0.0);
        assert_eq!(exp2(3.0), 8.0);
    }
}
