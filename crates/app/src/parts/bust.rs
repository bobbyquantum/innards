//! A head in space, as a scanner sees it: slices of light from the crown to
//! the chin. It can look anywhere, and what its mouth does is the [`Pose`]
//! that also moves the cut through a head in `head.rs`; from the side that cut
//! shines through.
//!
//! In its own space x goes to the face, y down and z to the side, all in
//! units of about its height; the middle plane is that of `head.rs`.

use std::sync::OnceLock;

use innards_ui::theme::{self, Hue};
use innards_ui::{Color, Paint, Painter, Rect, Vec2, rect, smoothstep, vec2};

use super::head::{Pose, insides, points, soft, steps, swing, width};

/// How a head is held, and what its eyes do. Angles in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// 0 looks at us, a quarter turn to the right.
    pub turn: f32,
    /// Up.
    pub lift: f32,
    /// How far the eyes are open.
    pub lids: f32,
    /// How far the brows are up.
    pub brow: f32,
}

/// We look at the heads from a little above, as at the floor they are on.
const ABOVE: f32 = 0.24;
/// The neck, around which it turns.
const AXIS: f32 = 0.44;
/// Where the mouth is.
const MOUTH: f32 = 0.714;

/// A soft curve through (y, value).
fn curve(q: &[(f32, f32)], y: f32) -> f32 {
    let last = q.len() - 1;
    let i = q.partition_point(|p| p.0 <= y).clamp(1, last) - 1;
    let slope = |i: usize| {
        let (a, b) = (q[i.saturating_sub(1)], q[(i + 1).min(last)]);
        (b.1 - a.1) / (b.0 - a.0)
    };
    let (a, b) = (q[i], q[i + 1]);
    let h = b.0 - a.0;
    let t = ((y - a.0) / h).clamp(0.0, 1.0);
    let (t2, t3) = (t * t, t * t * t);
    a.1 * (2.0 * t3 - 3.0 * t2 + 1.0) + slope(i) * h * (t3 - 2.0 * t2 + t) + b.1 * (3.0 * t2 - 2.0 * t3) + slope(i + 1) * h * (t3 - t2)
}

fn bell(x: f32, wide: f32) -> f32 {
    (-(x / wide).powi(2)).exp()
}

const TOP: f32 = 0.032;
const CHIN: f32 = 0.916;

/// The face without its features, the back, half the width, and how flat the
/// front is, by height.
const FRONT: [(f32, f32); 15] = [(0.03, 0.47), (0.045, 0.60), (0.07, 0.66), (0.15, 0.735), (0.25, 0.772), (0.32, 0.782), (0.40, 0.772), (0.50, 0.79), (0.60, 0.80), (0.66, 0.812), (0.72, 0.818), (0.79, 0.802), (0.85, 0.812), (0.89, 0.79), (0.918, 0.715)];
const BACK: [(f32, f32); 14] = [(0.03, 0.44), (0.045, 0.34), (0.07, 0.265), (0.12, 0.19), (0.20, 0.13), (0.30, 0.088), (0.45, 0.07), (0.58, 0.09), (0.68, 0.13), (0.74, 0.20), (0.80, 0.315), (0.86, 0.44), (0.90, 0.56), (0.918, 0.66)];
const WIDE: [(f32, f32); 15] = [(0.03, 0.0), (0.045, 0.098), (0.07, 0.155), (0.12, 0.222), (0.20, 0.280), (0.30, 0.314), (0.42, 0.322), (0.52, 0.312), (0.60, 0.298), (0.68, 0.281), (0.76, 0.253), (0.82, 0.217), (0.87, 0.165), (0.90, 0.112), (0.918, 0.0)];
const FLAT: [(f32, f32); 5] = [(0.03, 2.0), (0.30, 2.7), (0.55, 2.5), (0.72, 2.1), (0.918, 1.9)];
const NOSE: [(f32, f32); 8] = [(0.34, 0.0), (0.40, 0.006), (0.46, 0.026), (0.52, 0.058), (0.578, 0.090), (0.604, 0.074), (0.628, 0.012), (0.645, 0.0)];
const NOSE_WIDE: [(f32, f32); 5] = [(0.34, 0.030), (0.48, 0.028), (0.56, 0.042), (0.60, 0.056), (0.645, 0.050)];

/// A point on the head.
#[derive(Clone, Copy)]
struct P3 {
    x: f32,
    y: f32,
    z: f32,
}

/// What stands out of the plain face at a place.
fn features(y: f32, z: f32) -> f32 {
    let side = z.abs();
    let nose = if (0.34..0.645).contains(&y) { curve(&NOSE, y) * bell(z, curve(&NOSE_WIDE, y)) } else { 0.0 };
    let lips = 0.040 * (bell(y - 0.688, 0.022) + bell(y - 0.745, 0.024)) * bell(z, 0.085);
    let eyes = 0.034 * bell(y - 0.430, 0.036) * bell(side - 0.128, 0.055);
    let ridge = 0.014 * bell(y - 0.352, 0.028) * bell(side - 0.110, 0.085);
    let cheek = 0.016 * bell(y - 0.545, 0.060) * bell(side - 0.170, 0.060);
    let chin = 0.010 * bell(y - 0.855, 0.030) * bell(z, 0.05);
    nose + lips + ridge + cheek + chin - eyes
}

/// The front of the head at a height and a place to the side.
fn face(y: f32, z: f32) -> P3 {
    let (f, b, w) = (curve(&FRONT, y), curve(&BACK, y), curve(&WIDE, y).max(1e-3));
    let e = curve(&FLAT, y);
    let u = (z.abs() / w).min(1.0);
    let mid = middle(f, b);
    P3 { x: mid + (f - mid) * (1.0 - u.powf(e)).powf(1.0 / e) + features(y, z), y, z }
}

/// How far the front is out at a height and a place to the side, for what is
/// drawn on it: from a table, as this is asked for hundreds of times.
fn skin(y: f32, z: f32) -> f32 {
    const ROWS: usize = 78;
    const COLUMNS: usize = 53;
    const STEP: f32 = 0.005;
    const FROM: f32 = 0.32;
    static TABLE: OnceLock<Vec<f32>> = OnceLock::new();
    let table = TABLE.get_or_init(|| (0..ROWS * COLUMNS).map(|i| face(FROM + (i / COLUMNS) as f32 * STEP, (i % COLUMNS) as f32 * STEP).x).collect());
    let (row, column) = (((y - FROM) / STEP).clamp(0.0, ROWS as f32 - 1.01), (z.abs() / STEP).clamp(0.0, COLUMNS as f32 - 1.01));
    let i = row as usize * COLUMNS + column as usize;
    let (t, u) = (row.fract(), column.fract());
    let along = |i: usize| table[i] + (table[i + 1] - table[i]) * u;
    along(i) + (along(i + COLUMNS) - along(i)) * t
}

/// The widest place of a slice: more to the back where there is a jaw.
fn middle(f: f32, b: f32) -> f32 {
    b + (f - b) * 0.47
}

/// Around the head at a height; `angle` 0 is the face.
fn around(y: f32, angle: f32) -> P3 {
    let (s, c) = angle.sin_cos();
    let w = curve(&WIDE, y);
    if c >= 0.0 {
        let e = curve(&FLAT, y);
        return face(y, w * s.signum() * s.abs().powf(2.0 / e));
    }
    let (f, b) = (curve(&FRONT, y), curve(&BACK, y));
    let mid = middle(f, b);
    P3 { x: mid + (mid - b) * c, y, z: w * s }
}

/// The slices at rest. Only the jaw and the way it looks ever change, so this
/// is worked out once.
struct Shape {
    /// All around, from the back over the left side and the face.
    angles: Vec<f32>,
    /// Height, and the points at `angles`.
    slices: Vec<(f32, Vec<P3>)>,
    crown: Vec<P3>,
}

impl Shape {
    fn new(count: usize, fine: bool) -> Self {
        let around_it = if fine { 60 } else { 36 };
        let turn = std::f32::consts::TAU / around_it as f32;
        let mut angles: Vec<f32> = (0..around_it).map(|i| (i as f32 - around_it as f32 / 2.0) * turn).collect();
        // The nose is narrow.
        let close: &[f32] = if fine { &[0.03, 0.06, 0.14, 0.17, 0.25] } else { &[0.06, 0.12] };
        angles.extend(close.iter().flat_map(|a| [-a, *a]));
        angles.sort_by(f32::total_cmp);
        let slices = (0..=count)
            .map(|i| {
                let t = i as f32 / count as f32;
                // Closer at the ends, where it is round.
                let t = t + (0.5 - 0.5 * (t * std::f32::consts::PI).cos() - t) * 0.55;
                let y = TOP + (CHIN - TOP) * t;
                (y, angles.iter().map(|a| around(y, *a)).collect())
            })
            .collect();
        let tops = [TOP, 0.036, 0.042, 0.055, 0.075, 0.10];
        let crown = tops.iter().flat_map(|y| (0..28).map(|i| around(*y, i as f32 / 28.0 * std::f32::consts::TAU))).collect();
        Self { angles, slices, crown }
    }

    /// For a head that is `k` high.
    fn of(k: f32) -> &'static Self {
        static SIZES: [OnceLock<Shape>; 4] = [const { OnceLock::new() }; 4];
        let i = [110.0, 190.0, 330.0].iter().filter(|least| k > **least).count();
        SIZES[i].get_or_init(|| Self::new([16, 22, 34, 52][i], i > 1))
    }
}

/// What moves with the jaw, which `drop`s by an angle: all below the mouth,
/// and the cheeks some of the way.
fn hang(q: P3, drop: f32, mouth: f32) -> P3 {
    if q.y < 0.57 || q.x < 0.34 {
        return q;
    }
    let lower = if q.y > MOUTH { 1.0 } else { 0.0 };
    let cheek = smoothstep(0.57, 0.84, q.y);
    let part = lower + (cheek - lower) * smoothstep(mouth * 0.75, mouth * 1.35, q.z.abs());
    let part = part * smoothstep(0.34, 0.52, q.x);
    if part <= 0.0 {
        return q;
    }
    let to = swing(vec2(q.x, q.y), drop * part);
    P3 { x: to.x, y: to.y, z: q.z }
}

/// From the head to the screen.
#[derive(Clone, Copy)]
struct View {
    at: Vec2,
    k: f32,
    turn: (f32, f32),
    lift: (f32, f32),
}

impl View {
    fn new(r: Rect, look: &Look) -> Self {
        let k = (r.h / 1.08).min(r.w / 0.98);
        Self { at: vec2(r.center().x, r.center().y - 0.54 * k), k, turn: look.turn.sin_cos(), lift: look.lift.sin_cos() }
    }

    /// Right, down, and towards us.
    fn turned(&self, q: P3) -> P3 {
        let (s, c) = self.lift;
        let (x, y) = (q.x - AXIS, q.y - 0.86);
        // The neck stays where it is.
        let loose = if q.y < 0.86 { 1.0 } else { 1.0 - smoothstep(0.86, 1.0, q.y) };
        let (x, y) = (x + (x * c + y * -s - x) * loose, y + (y * c - x * s - y) * loose);
        let (s, c) = self.turn;
        P3 { x: x * s + q.z * c, y: y + 0.86, z: x * c - q.z * s }
    }

    fn see(&self, q: P3) -> Vec2 {
        let q = self.turned(q);
        // What is near is larger, and lower as we look down on it.
        let near = 1.0 + 0.16 * q.z;
        let (x, y) = (q.x * near, 0.5 + (q.y - 0.5) * near + (q.z - 0.12) * ABOVE);
        self.at + vec2(x, y) * self.k
    }

    /// How much of something that faces that way can be seen.
    fn faces(&self, angle: f32) -> f32 {
        let (s, c) = self.turn;
        c * angle.cos() - s * angle.sin()
    }
}

/// Draw it into `r`. `time` moves the vocal cords.
pub fn draw(p: &mut Painter, r: Rect, pose: &Pose, look: &Look, hue: Hue, time: f32) {
    let v = View::new(r, look);
    let (n, line, level) = (steps(v.k), width(v.k), pose.level);
    let drop = pose.drop() * 1.15;
    let mouth = 0.082 + 0.040 * pose.lips - 0.012 * pose.jaw.clamp(0.0, 1.0);
    let dark = theme::FILM;
    // How much we look from the side, and into it.
    let side = v.turn.0.abs();
    let through = smoothstep(0.78, 0.97, side);

    neck(p, &v, line, hue);

    // Of the slices, only what is on our side.
    let shape = Shape::of(v.k);
    let half = std::f32::consts::PI;
    let wrap = |a: f32| (a + half).rem_euclid(2.0 * half) - half;
    let from = shape.angles.partition_point(|a| *a < wrap(-look.turn - 1.75));
    let some = shape.angles.iter().filter(|a| wrap(*a + look.turn).abs() <= 1.75).count();
    let ours = |q: &[P3]| -> Vec<Vec2> { (0..some).map(|i| v.see(hang(q[(from + i) % q.len()], drop, mouth))).collect() };
    let count = shape.slices.len() - 1;
    let heights: Vec<f32> = shape.slices.iter().map(|s| s.0).collect();
    let slices: Vec<Vec<Vec2>> = shape.slices.iter().map(|s| ours(&s.1)).collect();
    let ends = |s: &Vec<Vec2>| {
        let least = s.iter().copied().fold(s[0], |m, q| if q.x < m.x { q } else { m });
        let most = s.iter().copied().fold(s[0], |m, q| if q.x > m.x { q } else { m });
        (least, most)
    };
    let edge: Vec<(Vec2, Vec2)> = slices.iter().map(ends).collect();
    // Between the round ends the widest places are the edge. There it is what
    // encloses the slices.
    let first = heights.partition_point(|y| *y < 0.13);
    let last = heights.partition_point(|y| *y < 0.80).min(count);
    let (left, right): (Vec<Vec2>, Vec<Vec2>) = edge[first..=last].iter().copied().unzip();
    let mut crown: Vec<Vec2> = vec![edge[first].0, edge[first].1];
    crown.extend(shape.crown.iter().map(|q| v.see(*q)));
    let mut chin: Vec<Vec2> = slices[last..].iter().flat_map(|s| s.iter().step_by(2)).copied().collect();
    chin.extend([edge[last].0, edge[last].1]);
    let (crown, chin) = (enclose(crown, -1.0), enclose(chin, 1.0));
    // Clockwise from the left end of the crown.
    let outline: Vec<Vec2> = crown.iter().copied().chain(right.iter().copied()).chain(chin.iter().rev().copied()).chain(left.iter().rev().copied()).collect();
    p.polygon(&outline, dark.alpha(0.95 - 0.15 * through));
    p.polygon(&outline, hue.base.alpha(0.055 + 0.05 * level));

    if through > 0.0 {
        let to = |q: Vec2| v.see(P3 { x: q.x, y: q.y, z: 0.0 });
        p.with_opacity(through, |p| insides(p, &to, v.k, pose, hue, time));
    }

    // Light falls from above, and out of the mouth.
    let mut colors: Vec<Color> = Vec::with_capacity(some);
    let faint = 1.0 - 0.55 * through;
    let (mut few, mut tints) = (Vec::with_capacity(some), Vec::with_capacity(some));
    for ((s, y), (a, b)) in slices.iter().zip(&heights).zip(&edge) {
        let wide = (b.x - a.x).max(1.0);
        colors.clear();
        let heard = level * 0.42 * bell(y - 0.73, 0.13);
        for (i, q) in s.iter().enumerate() {
            let next = s[(i + 1).min(s.len() - 1)];
            let last = s[i.saturating_sub(1)];
            // Seen from the back it runs the other way.
            let on = if next.x - last.x > 0.0 { 1.0 } else { 0.0 };
            let across = ((q.x - a.x) / wide * 2.0 - 1.0).abs();
            let voice = heard * (1.0 - across * across);
            let c = hue.base.mix(hue.bright, voice).alpha(on * faint * (0.17 + 0.26 * across.powi(4) + voice));
            colors.push(c);
        }
        thin(s, &colors, &mut few, &mut tints);
        p.polyline_colored(&few, &tints, if v.k > 150.0 { 1.1 } else { 0.9 });
    }

    ears(p, &v, line, hue, n);
    p.with_glow(0.15 + 0.3 * level, |p| {
        // Once around. From the side the lips part, and so does the line.
        let below = heights.partition_point(|y| *y <= MOUTH) - first;
        let at = if v.turn.0 > 0.0 { crown.len() + below } else { outline.len() - below };
        let open = through > 0.3 && right[below].distance(right[below - 1]).max(left[below].distance(left[below - 1])) > 0.05 * v.k;
        let mut once: Vec<Vec2> = outline[at..].iter().chain(&outline[..at]).copied().collect();
        if !open {
            once.push(outline[at]);
        }
        p.polyline(&once, (line, hue.base.alpha(0.85)));
    });
    nose(p, &v, line, hue, n);
    for z in [-1.0, 1.0] {
        eye(p, &v, z, look, line, hue, n);
    }
    lips(p, &v, pose, drop, mouth, line, hue);
}

/// Leave out what one would not see: points on an almost straight stretch, and
/// the unlit ends. Every piece of a line costs, and there are many.
fn thin(q: &[Vec2], colors: &[Color], few: &mut Vec<Vec2>, tints: &mut Vec<Color>) {
    few.clear();
    tints.clear();
    let lit = |c: &Color| c.a > 0.004;
    let (Some(first), Some(last)) = (colors.iter().position(lit), colors.iter().rposition(lit)) else { return };
    let (first, last) = (first.saturating_sub(1), (last + 1).min(q.len() - 1));
    let mut i = first;
    loop {
        few.push(q[i]);
        tints.push(colors[i]);
        if i == last {
            return;
        }
        // As far as all between is close to the straight line.
        let near = |j: &usize| {
            let (way, tint) = (q[*j] - q[i], colors[*j].a - colors[i].a);
            let long = (way.x * way.x + way.y * way.y).max(1e-6);
            (i + 1..*j).all(|m| {
                let d = q[m] - q[i];
                let t = (d.x * way.x + d.y * way.y) / long;
                let off = (d.x * way.y - d.y * way.x).powi(2) / long;
                off < 0.22 * 0.22 && (0.0..=1.0).contains(&t) && (colors[m].a - colors[i].a - tint * t).abs() < 0.025
            })
        };
        i = (i + 2..=(i + 7).min(last)).take_while(near).last().unwrap_or(i + 1);
    }
}

/// The upper (`way` −1) or lower (1) half of what encloses all points, from
/// left to right.
fn enclose(mut q: Vec<Vec2>, way: f32) -> Vec<Vec2> {
    q.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut out: Vec<Vec2> = Vec::new();
    for c in q {
        while let [.., a, b] = out[..]
            && ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)) * way >= 0.0
        {
            out.pop();
        }
        out.push(c);
    }
    out
}

/// It ends in the dark.
fn neck(p: &mut Painter, v: &View, line: f32, hue: Hue) {
    let dark = theme::FILM;
    let ring = |y: f32, a: f32| {
        let (s, c) = a.sin_cos();
        let back = 0.20 + 0.035 * smoothstep(0.72, 0.95, y);
        let front = 0.565 - 0.035 * smoothstep(0.78, 0.95, y);
        let wide = 0.158 + 0.02 * smoothstep(0.90, 1.08, y);
        v.see(P3 { x: (back + front) * 0.5 + (front - back) * 0.5 * c, y, z: wide * s })
    };
    let rows = 12;
    let at = |i: usize| 0.72 + 0.38 * i as f32 / rows as f32;
    let from = v.turn.0.atan2(v.turn.1);
    let arc = |y: f32| -> Vec<Vec2> { (0..=16).map(|k| ring(y, -from + (k as f32 / 16.0 - 0.5) * std::f32::consts::PI)).collect() };
    let lines: Vec<Vec<Vec2>> = (0..=rows).map(|i| arc(at(i))).collect();
    let left: Vec<Vec2> = lines.iter().map(|l| l[0]).collect();
    let right: Vec<Vec2> = lines.iter().map(|l| l[16]).collect();
    let mut body: Vec<Vec2> = left.iter().rev().copied().collect();
    body.extend(right.iter().copied());
    p.polygon(&body, dark.alpha(0.8));
    let gone = |i: usize| 1.0 - smoothstep(0.35, 1.0, i as f32 / rows as f32);
    for (i, l) in lines.iter().enumerate() {
        p.polyline(l, (0.9, hue.base.alpha(0.13 * gone(i))));
    }
    let c: Vec<Color> = (0..=rows).map(|i| hue.base.alpha(0.6 * gone(i))).collect();
    p.polyline_colored(&left, &c, line);
    p.polyline_colored(&right, &c, line);
}

fn ears(p: &mut Painter, v: &View, line: f32, hue: Hue, n: usize) {
    if v.k < 60.0 {
        return;
    }
    let rim = points([(0.372, 0.500), (0.366, 0.448), (0.325, 0.420), (0.286, 0.450), (0.288, 0.515), (0.315, 0.568), (0.345, 0.588), (0.366, 0.560)]);
    let inner = points([(0.348, 0.465), (0.320, 0.455), (0.308, 0.492), (0.334, 0.535)]);
    for z in [-1.0f32, 1.0] {
        let seen = smoothstep(-0.30, 0.25, -z * v.turn.0);
        if seen <= 0.0 {
            continue;
        }
        // It stands off to the back.
        let on = |q: &[Vec2]| -> Vec<Vec2> { soft(q, n).iter().map(|q| v.see(P3 { x: q.x, y: q.y, z: z * (0.32 + (0.372 - q.x) * 0.55) })).collect() };
        let rim = on(&rim);
        p.polygon(&rim, theme::FILM.alpha(0.7 * seen));
        p.polyline(&rim, (line * 0.8, hue.base.alpha(0.6 * seen)));
        p.polyline(&on(&inner), (line * 0.6, hue.base.alpha(0.35 * seen)));
    }
}

fn nose(p: &mut Painter, v: &View, line: f32, hue: Hue, n: usize) {
    let front = v.faces(0.0);
    let seen = smoothstep(-0.05, 0.35, front);
    if seen <= 0.0 {
        return;
    }
    let on = |q: &[(f32, f32)], out: f32| -> Vec<Vec2> {
        let flat: Vec<Vec2> = q.iter().map(|q| vec2(q.0, q.1)).collect();
        let lift = |q: &Vec2| P3 { x: skin(q.y, q.x) + out, y: q.y, z: q.x };
        soft(&flat, n.min(8)).iter().map(|q| v.see(lift(q))).collect()
    };
    let ink = |k: f32| (line * 0.9, hue.base.alpha(k * seen));
    // The edge between light and shade, on the side that is turned away.
    let away = if v.turn.0 >= 0.0 { 1.0 } else { -1.0 };
    let slope = [(0.050 * away, 0.375), (0.026 * away, 0.43), (0.024 * away, 0.50), (0.034 * away, 0.555)];
    p.polyline(&on(&slope, 0.004), ink(0.30 + 0.35 * v.turn.0.abs()));
    // Its wings and the holes.
    for z in [-1.0, 1.0] {
        let shown = smoothstep(-0.55, 0.15, v.faces(z * 0.8));
        let wing = [(z * 0.050, 0.560), (z * 0.066, 0.585), (z * 0.060, 0.612), (z * 0.040, 0.616)];
        p.polyline(&on(&wing, 0.006), ink(0.75 * shown));
        let hole = [(z * 0.040, 0.616), (z * 0.026, 0.606), (z * 0.012, 0.618)];
        p.polyline(&on(&hole, 0.004), ink(0.9 * shown));
    }
}

fn eye(p: &mut Painter, v: &View, z: f32, look: &Look, line: f32, hue: Hue, n: usize) {
    let seen = smoothstep(0.08, 0.42, v.faces(z * 0.62));
    if seen <= 0.0 {
        return;
    }
    let open = look.lids.clamp(0.0, 1.0);
    let at = |u: f32, y: f32, out: f32| {
        // From the inner corner to the outer one.
        let side = 0.068 + 0.118 * u;
        P3 { x: skin(0.43, z * side) + 0.012 + out, y, z: z * side }
    };
    // The lids by the way from corner to corner.
    let round = |u: f32| (1.0 - (2.0 * u - 1.0).powi(2)).max(0.0).powf(0.7);
    let upper = |u: f32| 0.438 - 0.006 * u + round(u) * (0.012 - 0.046 * open);
    let lower = |u: f32| 0.438 - 0.006 * u + round(u) * (0.012 + 0.010 * open);
    let steps = if v.k > 150.0 { 14 } else { 8 };
    let along = |f: &dyn Fn(f32) -> f32, out: f32| -> Vec<Vec2> { (0..=steps).map(|i| i as f32 / steps as f32).map(|u| v.see(at(u, f(u), out))).collect() };
    let (over, under) = (along(&upper, 0.004), along(&lower, 0.0));
    let mut ball = over.clone();
    ball.extend(under.iter().rev());
    p.polygon(&ball, theme::FILM.alpha(0.85 * seen));
    p.polygon(&ball, hue.bright.alpha(0.10 * open * seen));
    if open > 0.15 {
        // It keeps looking at us, as far as it can.
        let gaze = (0.5 - z * v.turn.0.clamp(-0.7, 0.7) * 0.42 * v.turn.1.max(0.0)).clamp(0.22, 0.78);
        let middle = 0.427;
        let disc = |size: f32| -> Vec<Vec2> {
            let q = |i: usize| (i as f32 / 20.0 * std::f32::consts::TAU).sin_cos();
            (0..20)
                .map(q)
                .map(|(s, c)| {
                    let u = (gaze + c * size / 0.118).clamp(0.0, 1.0);
                    v.see(at(u, (middle + s * size).clamp(upper(u), lower(u).max(upper(u))), 0.002))
                })
                .collect()
        };
        p.with_glow(0.55 * open * seen, |p| p.polygon(&disc(0.0225), hue.base.alpha(0.85 * seen)));
        p.polygon(&disc(0.0115), theme::FILM.alpha(0.95 * seen));
        if v.k > 110.0 {
            let glint = v.see(at((gaze + 0.07).min(1.0), middle - 0.009, 0.004));
            p.circle(glint, (v.k * 0.0052).max(0.8), hue.bright.alpha(open * seen));
        }
    }
    p.polyline(&over, (line * 1.25, hue.base.mix(hue.bright, 0.3).alpha(0.95 * seen)));
    p.polyline(&under, (line * 0.7, hue.base.alpha(0.5 * seen)));
    if v.k > 110.0 {
        let fold = |u: f32| upper(u) - 0.016 - 0.004 * open;
        p.polyline(&along(&fold, 0.0)[1..steps], (line * 0.6, hue.base.alpha(0.35 * seen)));
    }
    let up = 0.024 * look.brow;
    let brow = [vec2(0.050, 0.372 - up * 0.7), vec2(0.105, 0.349 - up), vec2(0.165, 0.345 - up), vec2(0.215, 0.368 - up * 0.6)];
    let brow: Vec<Vec2> = soft(&brow, n.min(8)).iter().map(|q| v.see(P3 { x: skin(q.y, q.x) + 0.008, y: q.y, z: z * q.x })).collect();
    p.polyline(&brow, (line * 1.7, hue.base.alpha(0.8 * seen)));
}

/// Lips, teeth and tongue, from the front.
fn lips(p: &mut Painter, v: &View, pose: &Pose, drop: f32, mouth: f32, line: f32, hue: Hue) {
    let seen = smoothstep(0.16, 0.42, v.faces(0.0));
    if seen <= 0.0 {
        return;
    }
    let level = pose.level;
    let purse = 0.030 * (1.0 - pose.lips);
    let n = if v.k > 150.0 { 20 } else { 10 };
    let round = |u: f32| (1.0 - u * u).max(0.0);
    // `down`: how far this place goes with the jaw.
    let at = |u: f32, y: f32, down: f32, out: f32| {
        let side = u * mouth;
        let to = swing(vec2(skin(MOUTH - 0.022, side) + purse * round(u) + out, y), drop * down);
        v.see(P3 { x: to.x, y: to.y, z: side })
    };
    // Turned away, one corner is behind the middle.
    let place = |i: usize| i as f32 / 20.0 * 2.0 - 1.0;
    let far = |way: f32| (0..=20).map(place).max_by(|a, b| (at(*a, MOUTH, 0.0, 0.0).x * way).total_cmp(&(at(*b, MOUTH, 0.0, 0.0).x * way))).unwrap_or(way);
    let (from, to) = (far(-1.0), far(1.0));
    if to - from < 0.2 {
        return;
    }
    let to_u = |i: usize| from + (to - from) * i as f32 / n as f32;
    let along = |f: &dyn Fn(f32) -> Vec2| -> Vec<Vec2> { (0..=n).map(|i| f(to_u(i))).collect() };
    // Corners go half the way.
    let half = 0.42;
    let bow = |u: f32| 0.010 * bell(u, 0.16);
    let inner_up = |u: f32| at(u, MOUTH - 0.002, half * (1.0 - round(u).sqrt()), 0.0);
    let inner_low = |u: f32| at(u, MOUTH + 0.002, half + (1.0 - half) * round(u).sqrt(), 0.0);
    let full = 0.030 - 0.010 * pose.shut;
    let outer_up = |u: f32| at(u, MOUTH - 0.002 - full * round(u).powf(0.75) + bow(u), half * (1.0 - round(u).sqrt()), -0.010 * round(u));
    let outer_low = |u: f32| at(u, MOUTH + 0.002 + (full + 0.008) * round(u).powf(0.7), half + (1.0 - half) * round(u).sqrt(), -0.008 * round(u));
    let (iu, il, ou, ol) = (along(&inner_up), along(&inner_low), along(&outer_up), along(&outer_low));
    let ring = |a: &[Vec2], b: &[Vec2]| -> Vec<Vec2> { a.iter().copied().chain(b.iter().rev().copied()).collect() };

    let cave = ring(&iu, &il);
    p.polygon(&cave, theme::FILM.alpha(0.96 * seen));
    let gap = (inner_low(0.0).y - inner_up(0.0).y) / v.k;
    if gap > 0.014 {
        p.polygon(&cave, hue.base.alpha(0.10 * level * seen));
        let mix = |a: &[Vec2], b: &[Vec2], t: &dyn Fn(f32) -> f32| -> Vec<Vec2> { a.iter().zip(b).enumerate().map(|(i, (a, b))| a.lerp(*b, t(to_u(i)))).collect() };
        // The tongue lies behind the lower teeth, or rises.
        let high = 0.30 + 0.34 * pose.tongue.clamp(0.0, 1.0) * (1.0 - 0.5 * pose.jaw.clamp(0.0, 1.0));
        let top = mix(&il, &iu, &|u| (high * round(u / 0.86).powf(0.5) - 0.07 * bell(u, 0.10)).max(0.0));
        p.polygon(&ring(&top, &il), hue.base.alpha((0.32 + 0.30 * level) * seen));
        p.with_glow(0.4 * level, |p| p.polyline(&top[2..n - 1], (line * 0.7, hue.bright.alpha(0.7 * seen))));
        // Teeth hang from above by the same length, however open it is.
        let tooth = (0.021 / gap).min(0.42);
        let row = mix(&iu, &il, &|u| tooth * round(u / 0.94).powf(0.35));
        p.polygon(&ring(&iu, &row), theme::BONE.alpha(0.80 * seen));
        if v.k > 150.0 {
            for i in (3..n - 2).step_by(2) {
                p.line(iu[i], row[i], (0.8, theme::FILM.alpha(0.55 * seen)));
            }
        }
    }
    p.polygon(&ring(&ou, &iu), theme::FILM.alpha(0.6 * seen));
    p.polygon(&ring(&il, &ol), theme::FILM.alpha(0.6 * seen));
    let flesh = hue.base.alpha((0.34 + 0.22 * level) * seen);
    p.polygon(&ring(&ou, &iu), flesh);
    p.polygon(&ring(&il, &ol), flesh);
    p.with_glow(0.25 + 0.8 * level, |p| {
        for (l, w, a) in [(&ou, 1.0, 0.8), (&ol, 1.0, 0.8), (&iu, 0.8, 0.95), (&il, 0.8, 0.95)] {
            p.polyline(l, (line * w, hue.base.mix(hue.bright, 0.35 + 0.4 * level).alpha(a * seen)));
        }
    });
}

/// A pool of light around it, brighter the louder it sings.
pub fn shine(p: &mut Painter, r: Rect, hue: Hue, level: f32) {
    let glow = r.w * 0.62;
    let c = r.center();
    p.fill(rect(c.x - glow, c.y - glow, glow * 2.0, glow * 2.0), glow, Paint::radial(hue.base.alpha(0.05 + 0.13 * level), hue.base.alpha(0.0), glow));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_head_of_the_cut_and_as_wide_on_both_sides() {
        // From the side it is as long as the cut through it.
        for (y, front, back) in [(0.15, 0.73, 0.165), (0.45, 0.80, 0.07), (0.575, 0.885, 0.09)] {
            assert!((around(y, 0.0).x - front).abs() < 0.03, "{y}: {}", around(y, 0.0).x);
            assert!((around(y, std::f32::consts::PI).x - back).abs() < 0.03, "{y}: {}", around(y, std::f32::consts::PI).x);
        }
        let v = View::new(rect(0.0, 0.0, 400.0, 400.0), &Look::default());
        for y in [0.2, 0.5, 0.8] {
            let (l, r) = (v.see(around(y, -1.2)), v.see(around(y, 1.2)));
            assert!((l.x + r.x - 400.0).abs() < 0.01 && (l.y - r.y).abs() < 0.01 && r.x > l.x);
        }
        // Turned to the right, the nose is on the right.
        let v = View::new(rect(0.0, 0.0, 400.0, 400.0), &Look { turn: 1.0, ..Look::default() });
        assert!(v.see(around(0.575, 0.0)).x > 250.0);
    }

    #[test]
    fn the_table_is_the_skin() {
        for i in 0..400 {
            let (y, z) = (0.33 + 0.36 * (i % 20) as f32 / 20.0, 0.22 * (i / 20) as f32 / 20.0);
            assert!((skin(y, -z) - face(y, z).x).abs() < 0.003, "{y} {z}: {} {}", skin(y, -z), face(y, z).x);
        }
    }

    #[test]
    fn the_jaw_takes_only_what_hangs_on_it() {
        let q = |y: f32, z: f32| {
            let a = face(y, z);
            let b = hang(a, 0.3, 0.1);
            b.y - a.y
        };
        assert_eq!((q(0.40, 0.0), q(0.70, 0.0)), (0.0, 0.0));
        assert!(q(0.75, 0.0) > 0.08, "{}", q(0.75, 0.0));
        // The cheek gives way a little.
        assert!((0.005..0.08).contains(&q(0.70, 0.2)), "{}", q(0.70, 0.2));
    }

    #[test]
    fn it_can_look_anywhere_at_any_size() {
        struct All;
        impl innards_ui::App for All {
            fn frame(&mut self, ui: &mut innards_ui::Ui) {
                let r = ui.window();
                for (i, k) in [24.0, 90.0, 200.0, 420.0].into_iter().enumerate() {
                    for turn in -8..=8 {
                        for jaw in [-0.1, 0.5, 1.15] {
                            let pose = Pose { jaw, tongue: jaw, lips: 0.5, nose: 0.5, shut: 0.0, level: 1.0 };
                            let look = Look { turn: turn as f32 * 0.4, lift: 0.1, lids: 1.0 - i as f32 / 3.0, brow: 1.0 };
                            draw(&mut ui.p, rect(r.x, r.y, k, k), &pose, &look, theme::hue(0.3), 0.0);
                        }
                    }
                }
            }
        }
        innards_ui::Headless::new(440, 440, 1.0).expect("headless").frame(&mut All);
    }
}
