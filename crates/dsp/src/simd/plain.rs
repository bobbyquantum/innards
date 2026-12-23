//! Four floats beside each other, for machines without a file of their own.

use std::array::from_fn;

pub type Floats = [f32; 4];
pub type Lanes = [bool; 4];

macro_rules! each {
    ($($name:ident($($x:ident),+) -> $out:ty = $e:expr;)*) => {$(
        #[inline(always)]
        pub fn $name($($x: Floats),+) -> $out {
            from_fn(|i| $e($($x[i]),+))
        }
    )*};
}

each! {
    add(a, b) -> Floats = |a, b| a + b;
    sub(a, b) -> Floats = |a, b| a - b;
    mul(a, b) -> Floats = |a, b| a * b;
    div(a, b) -> Floats = |a, b| a / b;
    max(a, b) -> Floats = f32::max;
    min(a, b) -> Floats = f32::min;
    neg(a) -> Floats = |a: f32| -a;
    abs(a) -> Floats = f32::abs;
    sqrt(a) -> Floats = f32::sqrt;
    floor(a) -> Floats = f32::floor;
    trunc(a) -> Floats = f32::trunc;
    gt(a, b) -> Lanes = |a, b| a > b;
    lt(a, b) -> Lanes = |a, b| a < b;
    ge(a, b) -> Lanes = |a, b| a >= b;
}

#[inline(always)]
pub const fn new(x: [f32; 4]) -> Floats {
    x
}
#[inline(always)]
pub fn splat(x: f32) -> Floats {
    [x; 4]
}
#[inline(always)]
pub fn array(x: Floats) -> [f32; 4] {
    x
}
#[inline(always)]
pub fn and(a: Lanes, b: Lanes) -> Lanes {
    from_fn(|i| a[i] && b[i])
}
#[inline(always)]
pub fn pick(m: Lanes, a: Floats, b: Floats) -> Floats {
    from_fn(|i| if m[i] { a[i] } else { b[i] })
}
#[inline(always)]
pub fn any(m: Lanes) -> bool {
    m.contains(&true)
}
#[inline(always)]
pub fn all(m: Lanes) -> bool {
    !m.contains(&false)
}
#[inline(always)]
pub fn turn(x: [Floats; 4]) -> [Floats; 4] {
    from_fn(|r| from_fn(|c| x[c][r]))
}
