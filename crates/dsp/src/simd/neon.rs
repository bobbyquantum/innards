//! NEON.
//!
//! SAFETY, for every intrinsic here: NEON is part of the architecture, and
//! the two transmutes are between 16 bytes of floats in the same order.

use std::arch::aarch64::*;

pub type Floats = float32x4_t;
pub type Lanes = uint32x4_t;

macro_rules! all {
    ($($name:ident($($x:ident: $t:ty),+) -> $out:ty = $f:ident;)*) => {$(
        #[inline(always)]
        pub fn $name($($x: $t),+) -> $out {
            unsafe { $f($($x),+) }
        }
    )*};
}

all! {
    splat(x: f32) -> Floats = vdupq_n_f32;
    add(a: Floats, b: Floats) -> Floats = vaddq_f32;
    sub(a: Floats, b: Floats) -> Floats = vsubq_f32;
    mul(a: Floats, b: Floats) -> Floats = vmulq_f32;
    div(a: Floats, b: Floats) -> Floats = vdivq_f32;
    max(a: Floats, b: Floats) -> Floats = vmaxnmq_f32;
    min(a: Floats, b: Floats) -> Floats = vminnmq_f32;
    neg(a: Floats) -> Floats = vnegq_f32;
    abs(a: Floats) -> Floats = vabsq_f32;
    sqrt(a: Floats) -> Floats = vsqrtq_f32;
    floor(a: Floats) -> Floats = vrndmq_f32;
    trunc(a: Floats) -> Floats = vrndq_f32;
    gt(a: Floats, b: Floats) -> Lanes = vcgtq_f32;
    lt(a: Floats, b: Floats) -> Lanes = vcltq_f32;
    ge(a: Floats, b: Floats) -> Lanes = vcgeq_f32;
    and(a: Lanes, b: Lanes) -> Lanes = vandq_u32;
    pick(m: Lanes, a: Floats, b: Floats) -> Floats = vbslq_f32;
}

#[inline(always)]
pub const fn new(x: [f32; 4]) -> Floats {
    unsafe { std::mem::transmute::<[f32; 4], Floats>(x) }
}
#[inline(always)]
pub fn array(x: Floats) -> [f32; 4] {
    unsafe { std::mem::transmute::<Floats, [f32; 4]>(x) }
}
#[inline(always)]
pub fn any(m: Lanes) -> bool {
    unsafe { vmaxvq_u32(m) != 0 }
}
#[inline(always)]
pub fn all(m: Lanes) -> bool {
    unsafe { vminvq_u32(m) != 0 }
}

#[inline(always)]
pub fn turn(x: [Floats; 4]) -> [Floats; 4] {
    unsafe {
        let (p, q) = (vtrnq_f32(x[0], x[1]), vtrnq_f32(x[2], x[3]));
        let lo = |a, b| vreinterpretq_f32_f64(vtrn1q_f64(vreinterpretq_f64_f32(a), vreinterpretq_f64_f32(b)));
        let hi = |a, b| vreinterpretq_f32_f64(vtrn2q_f64(vreinterpretq_f64_f32(a), vreinterpretq_f64_f32(b)));
        [lo(p.0, q.0), lo(p.1, q.1), hi(p.0, q.0), hi(p.1, q.1)]
    }
}
