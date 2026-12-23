//! The four lanes of WebAssembly.

use std::arch::wasm32::*;

pub type Floats = v128;
pub type Lanes = v128;

pub use std::arch::wasm32::{
    f32x4_abs as abs, f32x4_add as add, f32x4_div as div, f32x4_floor as floor, f32x4_ge as ge, f32x4_gt as gt, f32x4_lt as lt,
    f32x4_mul as mul, f32x4_neg as neg, f32x4_splat as splat, f32x4_sqrt as sqrt, f32x4_sub as sub, f32x4_trunc as trunc,
    i32x4_all_true as all, v128_and as and, v128_any_true as any,
};

#[inline(always)]
pub const fn new([a, b, c, d]: [f32; 4]) -> Floats {
    f32x4(a, b, c, d)
}
#[inline(always)]
pub fn array(x: Floats) -> [f32; 4] {
    // SAFETY: both are 16 bytes, and floats may be any bits.
    unsafe { std::mem::transmute::<Floats, [f32; 4]>(x) }
}
#[inline(always)]
pub fn pick(m: Lanes, a: Floats, b: Floats) -> Floats {
    v128_bitselect(a, b, m)
}
// The machine's own give NaN if either is one. These keep `a` unless `b` is
// beyond it, which leaves the case that `a` is no number.
#[inline(always)]
pub fn max(a: Floats, b: Floats) -> Floats {
    pick(f32x4_ne(a, a), b, f32x4_pmax(a, b))
}
#[inline(always)]
pub fn min(a: Floats, b: Floats) -> Floats {
    pick(f32x4_ne(a, a), b, f32x4_pmin(a, b))
}

#[inline(always)]
pub fn turn(x: [Floats; 4]) -> [Floats; 4] {
    let (p, q) = (i32x4_shuffle::<0, 4, 1, 5>(x[0], x[1]), i32x4_shuffle::<0, 4, 1, 5>(x[2], x[3]));
    let (r, s) = (i32x4_shuffle::<2, 6, 3, 7>(x[0], x[1]), i32x4_shuffle::<2, 6, 3, 7>(x[2], x[3]));
    [i64x2_shuffle::<0, 2>(p, q), i64x2_shuffle::<1, 3>(p, q), i64x2_shuffle::<0, 2>(r, s), i64x2_shuffle::<1, 3>(r, s)]
}
