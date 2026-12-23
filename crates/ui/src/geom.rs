//! Points, rectangles, transforms and the rect-cutting layout helpers.
//!
//! Everything is in logical pixels, y down.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// A point or an offset.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

/// Shorthand for [`Vec2`].
pub const fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

impl Vec2 {
    pub const ZERO: Self = vec2(0.0, 0.0);

    pub fn len(self) -> f32 {
        self.x.hypot(self.y)
    }
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y
    }
    /// Rotated by 90° (clockwise on screen).
    pub fn perp(self) -> Self {
        vec2(-self.y, self.x)
    }
    /// Unit vector, or zero for a zero vector.
    pub fn normalized(self) -> Self {
        let l = self.len();
        if l > 1e-6 { self / l } else { Self::ZERO }
    }
    pub fn lerp(self, o: Self, t: f32) -> Self {
        self + (o - self) * t
    }
    pub fn distance(self, o: Self) -> f32 {
        (self - o).len()
    }
    /// The point at `angle` (radians, 0 = right, clockwise on screen) and
    /// distance `r` from the origin.
    pub fn polar(angle: f32, r: f32) -> Self {
        vec2(angle.cos() * r, angle.sin() * r)
    }
}

impl From<(f32, f32)> for Vec2 {
    fn from((x, y): (f32, f32)) -> Self {
        vec2(x, y)
    }
}
impl From<[f32; 2]> for Vec2 {
    fn from([x, y]: [f32; 2]) -> Self {
        vec2(x, y)
    }
}
impl Add for Vec2 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        vec2(self.x + o.x, self.y + o.y)
    }
}
impl Sub for Vec2 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        vec2(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f32> for Vec2 {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        vec2(self.x * k, self.y * k)
    }
}
impl Div<f32> for Vec2 {
    type Output = Self;
    fn div(self, k: f32) -> Self {
        vec2(self.x / k, self.y / k)
    }
}
impl Neg for Vec2 {
    type Output = Self;
    fn neg(self) -> Self {
        vec2(-self.x, -self.y)
    }
}
impl AddAssign for Vec2 {
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}
impl SubAssign for Vec2 {
    fn sub_assign(&mut self, o: Self) {
        *self = *self - o;
    }
}

/// An axis-aligned rectangle.
///
/// Layout is done by *cutting*: `take_*` removes a slice from an edge and
/// returns it, so a panel reads top to bottom like the screen does.
///
/// ```
/// # use innards_ui::Rect;
/// let mut r = Rect::new(0.0, 0.0, 400.0, 300.0);
/// let header = r.take_top(40.0);
/// let side = r.take_left(120.0);
/// assert_eq!(header, Rect::new(0.0, 0.0, 400.0, 40.0));
/// assert_eq!(side, Rect::new(0.0, 40.0, 120.0, 260.0));
/// assert_eq!(r, Rect::new(120.0, 40.0, 280.0, 260.0));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Shorthand for [`Rect::new`].
pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub const ZERO: Self = rect(0.0, 0.0, 0.0, 0.0);
    /// A rectangle that contains everything.
    pub const EVERYTHING: Self = rect(-1e7, -1e7, 2e7, 2e7);

    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    /// The rectangle spanned by two corners, in any order.
    pub fn from_points(a: Vec2, b: Vec2) -> Self {
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        rect(x0, y0, x1 - x0, y1 - y0)
    }
    pub fn from_center(c: Vec2, w: f32, h: f32) -> Self {
        rect(c.x - w * 0.5, c.y - h * 0.5, w, h)
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn center(&self) -> Vec2 {
        vec2(self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
    pub fn min(&self) -> Vec2 {
        vec2(self.x, self.y)
    }
    pub fn max(&self) -> Vec2 {
        vec2(self.right(), self.bottom())
    }
    pub fn size(&self) -> Vec2 {
        vec2(self.w, self.h)
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }
    pub fn intersects(&self, o: Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    /// The common part; empty (zero size) when there is none.
    pub fn intersect(&self, o: Rect) -> Rect {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        rect(
            x,
            y,
            (self.right().min(o.right()) - x).max(0.0),
            (self.bottom().min(o.bottom()) - y).max(0.0),
        )
    }
    pub fn union(&self, o: Rect) -> Rect {
        Rect::from_points(
            vec2(self.x.min(o.x), self.y.min(o.y)),
            vec2(self.right().max(o.right()), self.bottom().max(o.bottom())),
        )
    }
    pub fn translate(&self, d: Vec2) -> Rect {
        rect(self.x + d.x, self.y + d.y, self.w, self.h)
    }
    /// Shrunk by `d` on every side (grown if negative).
    pub fn inset(&self, d: f32) -> Rect {
        self.inset_xy(d, d)
    }
    /// Shrunk by `dx` left and right and `dy` top and bottom.
    pub fn inset_xy(&self, dx: f32, dy: f32) -> Rect {
        rect(
            self.x + dx,
            self.y + dy,
            (self.w - 2.0 * dx).max(0.0),
            (self.h - 2.0 * dy).max(0.0),
        )
    }
    /// A `w`×`h` rectangle with the same centre.
    pub fn centered(&self, w: f32, h: f32) -> Rect {
        Rect::from_center(self.center(), w, h)
    }
    pub fn lerp(&self, o: Rect, t: f32) -> Rect {
        let l = |a: f32, b: f32| a + (b - a) * t;
        rect(
            l(self.x, o.x),
            l(self.y, o.y),
            l(self.w, o.w),
            l(self.h, o.h),
        )
    }
    /// The point at relative position (0..1, 0..1).
    pub fn at(&self, u: f32, v: f32) -> Vec2 {
        vec2(self.x + self.w * u, self.y + self.h * v)
    }

    // --- cutting -------------------------------------------------------

    pub fn take_left(&mut self, w: f32) -> Rect {
        let w = w.clamp(0.0, self.w.max(0.0));
        let r = rect(self.x, self.y, w, self.h);
        self.x += w;
        self.w -= w;
        r
    }
    pub fn take_right(&mut self, w: f32) -> Rect {
        let w = w.clamp(0.0, self.w.max(0.0));
        self.w -= w;
        rect(self.x + self.w, self.y, w, self.h)
    }
    pub fn take_top(&mut self, h: f32) -> Rect {
        let h = h.clamp(0.0, self.h.max(0.0));
        let r = rect(self.x, self.y, self.w, h);
        self.y += h;
        self.h -= h;
        r
    }
    pub fn take_bottom(&mut self, h: f32) -> Rect {
        let h = h.clamp(0.0, self.h.max(0.0));
        self.h -= h;
        rect(self.x, self.y + self.h, self.w, h)
    }
    /// Throw away a slice at the left / top: a gap.
    pub fn skip_left(&mut self, w: f32) -> &mut Self {
        self.take_left(w);
        self
    }
    pub fn skip_top(&mut self, h: f32) -> &mut Self {
        self.take_top(h);
        self
    }
    /// Left and right parts, `t` = share of the left one, `gap` between.
    pub fn split_x(&self, t: f32, gap: f32) -> (Rect, Rect) {
        let mut r = *self;
        let a = r.take_left(((self.w - gap) * t).max(0.0));
        r.take_left(gap);
        (a, r)
    }
    /// Top and bottom parts.
    pub fn split_y(&self, t: f32, gap: f32) -> (Rect, Rect) {
        let mut r = *self;
        let a = r.take_top(((self.h - gap) * t).max(0.0));
        r.take_top(gap);
        (a, r)
    }
    /// The `i`-th of `n` equal columns.
    pub fn col(&self, i: usize, n: usize, gap: f32) -> Rect {
        let n = n.max(1) as f32;
        let w = (self.w - gap * (n - 1.0)) / n;
        rect(self.x + (w + gap) * i as f32, self.y, w, self.h)
    }
    /// The `i`-th of `n` equal rows.
    pub fn row(&self, i: usize, n: usize, gap: f32) -> Rect {
        let n = n.max(1) as f32;
        let h = (self.h - gap * (n - 1.0)) / n;
        rect(self.x, self.y + (h + gap) * i as f32, self.w, h)
    }
    /// Cell `i` (reading order) of a `cols`×`rows` grid.
    pub fn grid(&self, cols: usize, rows: usize, gap: f32, i: usize) -> Rect {
        self.row(i / cols.max(1), rows, gap)
            .col(i % cols.max(1), cols, gap)
    }
    /// Place items one after another from left to right.
    pub fn flow_x(&self, gap: f32) -> Flow {
        Flow::new(*self, gap, true)
    }
    /// Place items one after another from top to bottom.
    pub fn flow_y(&self, gap: f32) -> Flow {
        Flow::new(*self, gap, false)
    }
}

/// Places items one after another along an axis; see [`Rect::flow_x`].
#[derive(Clone, Copy, Debug)]
pub struct Flow {
    rest: Rect,
    gap: f32,
    horizontal: bool,
    first: bool,
}

impl Flow {
    fn new(rest: Rect, gap: f32, horizontal: bool) -> Self {
        Self {
            rest,
            gap,
            horizontal,
            first: true,
        }
    }
    /// The next item, `size` long along the axis and filling the cross axis.
    pub fn next(&mut self, size: f32) -> Rect {
        if !self.first {
            self.skip(self.gap);
        }
        self.first = false;
        if self.horizontal {
            self.rest.take_left(size)
        } else {
            self.rest.take_top(size)
        }
    }
    /// Like [`Flow::next`], centred on the cross axis with that thickness.
    pub fn next_centered(&mut self, size: f32, cross: f32) -> Rect {
        let r = self.next(size);
        if self.horizontal {
            r.centered(r.w, cross)
        } else {
            r.centered(cross, r.h)
        }
    }
    pub fn skip(&mut self, d: f32) {
        if self.horizontal {
            self.rest.take_left(d);
        } else {
            self.rest.take_top(d);
        }
    }
    /// What is left, after a gap.
    pub fn rest(mut self) -> Rect {
        if !self.first {
            self.skip(self.gap);
        }
        self.rest
    }
}

/// Uniform scale, then translation: `p * scale + offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub offset: Vec2,
    pub scale: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    pub const IDENTITY: Self = Self {
        offset: Vec2::ZERO,
        scale: 1.0,
    };
    pub fn translate(d: Vec2) -> Self {
        Self {
            offset: d,
            scale: 1.0,
        }
    }
    pub fn scale(k: f32) -> Self {
        Self {
            offset: Vec2::ZERO,
            scale: k,
        }
    }
    /// Scale about a fixed point.
    pub fn scale_at(k: f32, fixed: Vec2) -> Self {
        Self {
            offset: fixed - fixed * k,
            scale: k,
        }
    }
    /// The transform that maps `from` onto `to`. The scale follows the
    /// widths; the centre is kept when the aspect ratios differ.
    pub fn map_rect(from: Rect, to: Rect) -> Self {
        let k = to.w / from.w.max(1e-6);
        Self {
            offset: to.center() - from.center() * k,
            scale: k,
        }
    }
    pub fn apply(&self, p: Vec2) -> Vec2 {
        p * self.scale + self.offset
    }
    pub fn apply_rect(&self, r: Rect) -> Rect {
        let p = self.apply(r.min());
        rect(p.x, p.y, r.w * self.scale, r.h * self.scale)
    }
    pub fn invert(&self) -> Self {
        let k = 1.0 / self.scale;
        Self {
            offset: -self.offset * k,
            scale: k,
        }
    }
    /// The transform that applies `inner` first and `self` after.
    pub fn then_inner(&self, inner: Transform) -> Self {
        Self {
            offset: self.apply(inner.offset),
            scale: self.scale * inner.scale,
        }
    }
}

/// `t` in 0..1 mapped with a fast start and a long soft landing.
pub fn ease_out_expo(t: f32) -> f32 {
    if t >= 1.0 {
        1.0
    } else {
        // Normalised so that it really reaches 1.
        (1.0 - (-9.0 * t.max(0.0)).exp()) / (1.0 - (-9.0f32).exp())
    }
}

/// Hermite step from 0 at `a` to 1 at `b`.
pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
