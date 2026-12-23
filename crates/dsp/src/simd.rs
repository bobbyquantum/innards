//! Four floats at once.
//!
//! LLVM vectorises simple loops by itself, but gives up on recursive filters
//! and on anything with many small steps. The hot kernels therefore say what
//! they mean with [`F4`]. Every operation gives exactly what the scalar one
//! gives, lane by lane, so a kernel can be moved over without changing a bit
//! of its output. Each architecture says in its own file what the operations
//! are; those without one get plain arrays, which compile to something decent.

use std::ops::{Add, AddAssign, BitAnd, Mul, Neg, Sub, SubAssign};

#[cfg_attr(target_arch = "aarch64", path = "simd/neon.rs")]
#[cfg_attr(all(target_arch = "wasm32", target_feature = "simd128"), path = "simd/wasm.rs")]
#[cfg_attr(not(any(target_arch = "aarch64", all(target_arch = "wasm32", target_feature = "simd128"))), path = "simd/plain.rs")]
mod raw;

#[derive(Clone, Copy)]
pub struct F4(raw::Floats);

/// The outcome of a comparison, per lane.
#[derive(Clone, Copy)]
pub struct Mask(raw::Lanes);

macro_rules! two {
    ($($name:ident)*) => {$(
        #[inline(always)]
        pub fn $name(self, o: Self) -> Self {
            F4(raw::$name(self.0, o.0))
        }
    )*};
}
macro_rules! one {
    ($($name:ident)*) => {$(
        #[inline(always)]
        pub fn $name(self) -> Self {
            F4(raw::$name(self.0))
        }
    )*};
}
macro_rules! compare {
    ($($name:ident)*) => {$(
        #[inline(always)]
        pub fn $name(self, o: Self) -> Mask {
            Mask(raw::$name(self.0, o.0))
        }
    )*};
}

impl F4 {
    pub const ZERO: Self = Self::new([0.0; 4]);

    #[inline(always)]
    pub const fn new(x: [f32; 4]) -> Self {
        F4(raw::new(x))
    }
    #[inline(always)]
    pub fn splat(x: f32) -> Self {
        F4(raw::splat(x))
    }
    #[inline(always)]
    pub fn array(self) -> [f32; 4] {
        raw::array(self.0)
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

    two!(div);
    // Like `f32::max` and `min`: a NaN loses against a number.
    two!(max min);
    one!(abs sqrt floor trunc);
    compare!(gt lt ge);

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
    /// `osc::util::sine`.
    #[inline(always)]
    pub fn sine(self) -> Self {
        let s = Self::splat;
        let x = self - (self + s(0.5)).floor();
        let a = x.abs();
        let folded = a.gt(s(0.25)).pick(s(0.5) - a, a);
        let y = x.lt(Self::ZERO).pick(-folded, folded);
        let z = y * y;
        let z2 = z * z;
        let lo = s(6.283_185_3) - s(41.341_702) * z;
        let mid = s(81.605_23) - s(76.704_4) * z;
        let hi = s(42.011_79) - s(14.406_17) * z;
        y * (lo + z2 * (mid + z2 * hi))
    }
}

impl Mask {
    /// `a` where true, else `b`.
    #[inline(always)]
    pub fn pick(self, a: F4, b: F4) -> F4 {
        F4(raw::pick(self.0, a.0, b.0))
    }
    /// `x` where true, else 0.
    #[inline(always)]
    pub fn keep(self, x: F4) -> F4 {
        self.pick(x, F4::ZERO)
    }
    #[inline(always)]
    pub fn any(self) -> bool {
        raw::any(self.0)
    }
    #[inline(always)]
    pub fn all(self) -> bool {
        raw::all(self.0)
    }
}

impl BitAnd for Mask {
    type Output = Mask;
    #[inline(always)]
    fn bitand(self, o: Mask) -> Mask {
        Mask(raw::and(self.0, o.0))
    }
}

macro_rules! operator {
    ($op:ident, $f:ident) => {
        impl $op for F4 {
            type Output = F4;
            #[inline(always)]
            fn $f(self, o: F4) -> F4 {
                F4(raw::$f(self.0, o.0))
            }
        }
    };
}
operator!(Add, add);
operator!(Sub, sub);
operator!(Mul, mul);

impl Neg for F4 {
    type Output = F4;
    #[inline(always)]
    fn neg(self) -> F4 {
        F4(raw::neg(self.0))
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
    raw::turn(x.map(|x| x.0)).map(F4)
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
                same(v.clean().array()[i], math::clean(*x));
                same(v.sine().array()[i], crate::osc::util::sine(*x));
            }
        }
        let bad = F4::splat(f32::NAN);
        assert_eq!(bad.clean().array(), [0.0; 4]);
        assert_eq!(bad.lim(1.0, 2.0).array(), [1.0; 4]);
    }

    #[test]
    fn turning_swaps_rows_and_columns() {
        let r = |a: f32| F4::new([a, a + 1.0, a + 2.0, a + 3.0]);
        let t = turn([r(0.0), r(4.0), r(8.0), r(12.0)]).map(F4::array);
        assert_eq!(t[1], [1.0, 5.0, 9.0, 13.0]);
        assert_eq!(t[3], [3.0, 7.0, 11.0, 15.0]);
    }
}
