//! Four floats at once.
//!
//! LLVM vectorises simple loops by itself, but gives up on recursive filters
//! and on anything with many small steps. The hot kernels therefore say what
//! they mean with [`F4`]. Every operation gives exactly what the scalar one
//! gives, lane by lane, so a kernel can be moved over without changing a bit
//! of its output. Architectures other than AArch64 get plain arrays, which
//! compile to something decent.

use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::*;

#[cfg(target_arch = "aarch64")]
#[derive(Clone, Copy)]
pub struct F4(float32x4_t);
#[cfg(not(target_arch = "aarch64"))]
#[derive(Clone, Copy)]
pub struct F4([f32; 4]);

/// The outcome of a comparison, per lane.
#[cfg(target_arch = "aarch64")]
#[derive(Clone, Copy)]
pub struct Mask(uint32x4_t);
#[cfg(not(target_arch = "aarch64"))]
#[derive(Clone, Copy)]
pub struct Mask([bool; 4]);

// SAFETY, for every intrinsic below: NEON is part of the architecture, and
// loads and stores go through references to arrays of the right size.
macro_rules! two {
    ($name:ident, $neon:ident, $scalar:expr) => {
        #[inline(always)]
        pub fn $name(self, o: Self) -> Self {
            #[cfg(target_arch = "aarch64")]
            return F4(unsafe { $neon(self.0, o.0) });
            #[cfg(not(target_arch = "aarch64"))]
            return F4(std::array::from_fn(|i| $scalar(self.0[i], o.0[i])));
        }
    };
}
macro_rules! one {
    ($name:ident, $neon:ident, $scalar:expr) => {
        #[inline(always)]
        pub fn $name(self) -> Self {
            #[cfg(target_arch = "aarch64")]
            return F4(unsafe { $neon(self.0) });
            #[cfg(not(target_arch = "aarch64"))]
            return F4(std::array::from_fn(|i| $scalar(self.0[i])));
        }
    };
}
macro_rules! compare {
    ($name:ident, $neon:ident, $scalar:expr) => {
        #[inline(always)]
        pub fn $name(self, o: Self) -> Mask {
            #[cfg(target_arch = "aarch64")]
            return Mask(unsafe { $neon(self.0, o.0) });
            #[cfg(not(target_arch = "aarch64"))]
            return Mask(std::array::from_fn(|i| $scalar(&self.0[i], &o.0[i])));
        }
    };
}

impl F4 {
    pub const ZERO: Self = Self::new([0.0; 4]);

    #[inline(always)]
    pub const fn new(x: [f32; 4]) -> Self {
        // SAFETY: both are 16 bytes of floats in the same order.
        #[cfg(target_arch = "aarch64")]
        return F4(unsafe { std::mem::transmute::<[f32; 4], float32x4_t>(x) });
        #[cfg(not(target_arch = "aarch64"))]
        return F4(x);
    }
    #[inline(always)]
    pub fn splat(x: f32) -> Self {
        #[cfg(target_arch = "aarch64")]
        return F4(unsafe { vdupq_n_f32(x) });
        #[cfg(not(target_arch = "aarch64"))]
        return F4([x; 4]);
    }
    #[inline(always)]
    pub fn array(self) -> [f32; 4] {
        #[cfg(target_arch = "aarch64")]
        return unsafe { std::mem::transmute::<float32x4_t, [f32; 4]>(self.0) };
        #[cfg(not(target_arch = "aarch64"))]
        return self.0;
    }
    /// The first four of a slice.
    #[inline(always)]
    pub fn load(x: &[f32]) -> Self {
        let x: &[f32; 4] = x[..4].try_into().expect("four");
        Self::new(*x)
    }
    /// Into the first four of a slice.
    #[inline(always)]
    pub fn store(self, x: &mut [f32]) {
        x[..4].copy_from_slice(&self.array());
    }

    two!(div, vdivq_f32, |a: f32, b: f32| a / b);
    // Like `f32::max` and `min`: a NaN loses against a number.
    two!(max, vmaxnmq_f32, f32::max);
    two!(min, vminnmq_f32, f32::min);
    one!(abs, vabsq_f32, f32::abs);
    one!(sqrt, vsqrtq_f32, f32::sqrt);
    one!(floor, vrndmq_f32, f32::floor);
    one!(trunc, vrndq_f32, f32::trunc);
    compare!(gt, vcgtq_f32, f32::gt);
    compare!(lt, vcltq_f32, f32::lt);
    compare!(ge, vcgeq_f32, f32::ge);

    /// `lim` of the filters: NaN becomes `lo`.
    #[inline(always)]
    pub fn lim(self, lo: f32, hi: f32) -> Self {
        self.max(Self::splat(lo)).min(Self::splat(hi))
    }
    /// [`crate::math::clean`].
    #[inline(always)]
    pub fn clean(self) -> Self {
        let a = self.abs();
        (a.gt(Self::splat(1e-20)) & a.lt(Self::splat(f32::INFINITY))).keep(self)
    }
    #[inline(always)]
    pub fn sum(self) -> f32 {
        let [a, b, c, d] = self.array();
        (a + b) + (c + d)
    }
    /// 2ⁿ for whole n in −126..=127.
    #[inline(always)]
    fn power(self) -> Self {
        #[cfg(target_arch = "aarch64")]
        return F4(unsafe {
            vreinterpretq_f32_s32(vshlq_n_s32::<23>(vaddq_s32(vcvtq_s32_f32(self.0), vdupq_n_s32(127))))
        });
        #[cfg(not(target_arch = "aarch64"))]
        return F4(self.0.map(|i| f32::from_bits((((i as i32) + 127) << 23) as u32)));
    }
    /// [`crate::math::exp2`].
    #[inline(always)]
    pub fn exp2(self) -> Self {
        let s = Self::splat;
        // `clamp` keeps NaN; so do the arithmetic versions of max and min.
        let x = self.clamp(-126.0, 126.0);
        let i = (x + s(0.5)).floor();
        let f = x - i;
        let p = s(1.0)
            + f * (s(0.693_147_2)
                + f * (s(0.240_226_48)
                    + f * (s(0.055_503_324)
                        + f * (s(0.009_618_437) + f * (s(0.001_339_887_4) + f * s(0.000_153_533_62))))));
        i.power() * p
    }
    /// `f32::clamp`.
    #[inline(always)]
    pub fn clamp(self, lo: f32, hi: f32) -> Self {
        let (lo, hi) = (Self::splat(lo), Self::splat(hi));
        let x = self.lt(lo).pick(lo, self);
        x.gt(hi).pick(hi, x)
    }
    /// [`crate::math::sin2pi`].
    #[inline(always)]
    pub fn sin2pi(self) -> Self {
        let s = Self::splat;
        let x = self - (self + s(0.5)).floor();
        let a = x.abs();
        let folded = a.gt(s(0.25)).pick(s(0.5) - a, a);
        let y = x.lt(Self::ZERO).pick(-folded, folded);
        let z = y * y;
        y * (s(6.283_185_3)
            + z * (s(-41.341_702)
                + z * (s(81.605_23) + z * (s(-76.704_4) + z * (s(42.011_79) + z * s(-14.406_17))))))
    }
}

impl Mask {
    /// `a` where true, else `b`.
    #[inline(always)]
    pub fn pick(self, a: F4, b: F4) -> F4 {
        #[cfg(target_arch = "aarch64")]
        return F4(unsafe { vbslq_f32(self.0, a.0, b.0) });
        #[cfg(not(target_arch = "aarch64"))]
        return F4(std::array::from_fn(|i| if self.0[i] { a.0[i] } else { b.0[i] }));
    }
    /// `x` where true, else 0.
    #[inline(always)]
    pub fn keep(self, x: F4) -> F4 {
        self.pick(x, F4::ZERO)
    }
    #[inline(always)]
    pub fn any(self) -> bool {
        #[cfg(target_arch = "aarch64")]
        return unsafe { vmaxvq_u32(self.0) } != 0;
        #[cfg(not(target_arch = "aarch64"))]
        return self.0.iter().any(|x| *x);
    }
}

impl std::ops::BitAnd for Mask {
    type Output = Mask;
    #[inline(always)]
    fn bitand(self, o: Mask) -> Mask {
        #[cfg(target_arch = "aarch64")]
        return Mask(unsafe { vandq_u32(self.0, o.0) });
        #[cfg(not(target_arch = "aarch64"))]
        return Mask(std::array::from_fn(|i| self.0[i] && o.0[i]));
    }
}

macro_rules! operator {
    ($op:ident, $f:ident, $neon:ident, $e:expr) => {
        impl $op for F4 {
            type Output = F4;
            #[inline(always)]
            fn $f(self, o: F4) -> F4 {
                #[cfg(target_arch = "aarch64")]
                return F4(unsafe { $neon(self.0, o.0) });
                #[cfg(not(target_arch = "aarch64"))]
                return F4(std::array::from_fn(|i| $e(self.0[i], o.0[i])));
            }
        }
    };
}
operator!(Add, add, vaddq_f32, |a, b| a + b);
operator!(Sub, sub, vsubq_f32, |a, b| a - b);
operator!(Mul, mul, vmulq_f32, |a, b| a * b);

impl Neg for F4 {
    type Output = F4;
    #[inline(always)]
    fn neg(self) -> F4 {
        #[cfg(target_arch = "aarch64")]
        return F4(unsafe { vnegq_f32(self.0) });
        #[cfg(not(target_arch = "aarch64"))]
        return F4(self.0.map(|x| -x));
    }
}
impl AddAssign for F4 {
    #[inline(always)]
    fn add_assign(&mut self, o: F4) {
        *self = *self + o;
    }
}
impl SubAssign for F4 {
    #[inline(always)]
    fn sub_assign(&mut self, o: F4) {
        *self = *self - o;
    }
}

/// Swap rows and columns.
#[inline(always)]
pub fn turn(x: [F4; 4]) -> [F4; 4] {
    #[cfg(target_arch = "aarch64")]
    unsafe {
        let (p, q) = (vtrnq_f32(x[0].0, x[1].0), vtrnq_f32(x[2].0, x[3].0));
        let lo = |a, b| F4(vreinterpretq_f32_f64(vtrn1q_f64(vreinterpretq_f64_f32(a), vreinterpretq_f64_f32(b))));
        let hi = |a, b| F4(vreinterpretq_f32_f64(vtrn2q_f64(vreinterpretq_f64_f32(a), vreinterpretq_f64_f32(b))));
        [lo(p.0, q.0), lo(p.1, q.1), hi(p.0, q.0), hi(p.1, q.1)]
    }
    #[cfg(not(target_arch = "aarch64"))]
    std::array::from_fn(|r| F4(std::array::from_fn(|c| x[c].0[r])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math;

    #[test]
    fn functions_equal_their_scalar_twins() {
        let odd = [0.0, -0.0, 1e-30, f32::INFINITY, f32::NEG_INFINITY, 1e30, -1e30, 0.25];
        let xs: Vec<f32> = (-4000..4000).map(|i| i as f32 * 0.037_1).chain(odd).collect();
        for x in xs.chunks_exact(4) {
            let v = F4::load(x);
            for (i, x) in x.iter().enumerate() {
                let same = |a: f32, b: f32| assert!(a.to_bits() == b.to_bits() || a.is_nan() && b.is_nan(), "{x}: {a} {b}");
                same(v.exp2().array()[i], math::exp2(*x));
                same(v.clean().array()[i], math::clean(*x));
                same(v.clamp(-1.0, 2.0).array()[i], x.clamp(-1.0, 2.0));
                same(v.sin2pi().array()[i], math::sin2pi(*x));
            }
        }
        let bad = F4::splat(f32::NAN);
        assert_eq!(bad.clean().array(), [0.0; 4]);
        assert_eq!(bad.lim(1.0, 2.0).array(), [1.0; 4]);
        assert!(bad.clamp(1.0, 2.0).array()[0].is_nan());
    }

    #[test]
    fn turning_swaps_rows_and_columns() {
        let r = |a: f32| F4::new([a, a + 1.0, a + 2.0, a + 3.0]);
        let t = turn([r(0.0), r(4.0), r(8.0), r(12.0)]).map(F4::array);
        assert_eq!(t[1], [1.0, 5.0, 9.0, 13.0]);
        assert_eq!(t[3], [3.0, 7.0, 11.0, 15.0]);
    }
}
