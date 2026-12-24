//! A singing head cut in half: what jaw, tongue, lips, palate and vocal
//! cords are doing.

use innards_dsp::singer::phone::{Manner, Phone};
use innards_ui::theme::{self, Hue};
use innards_ui::{Paint, Painter, Rect, Vec2, rect, vec2};

/// Where everything is, 0..1.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub jaw: f32,
    pub tongue: f32,
    /// 0 pursed, 1 spread.
    pub lips: f32,
    pub nose: f32,
    pub shut: f32,
    /// How loud it sounds.
    pub level: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Self { jaw: 0.25, tongue: 0.55, lips: 0.6, nose: 0.0, shut: 0.0, level: 0.0 }
    }
}

impl Pose {
    /// From what the `throat` kernel tells.
    pub fn read(t: &[f32]) -> Option<Self> {
        let [jaw, tongue, lips, nose, shut, loud] = *t.get(5..11)? else { return None };
        let level = loud * 4.0;
        let ok = [jaw, tongue, lips, nose, shut, level].iter().all(|v| v.is_finite());
        ok.then(|| Self { jaw, tongue, lips, nose, shut, level }.clamped())
    }

    /// From what the `singer` kernel tells: it knows the sound, and the
    /// resonances say what the mouth does for it.
    pub fn sung(t: &[f32]) -> Option<Self> {
        let [phone, _, f1, f2, _, _, _, voice, breath, hiss, stage] = *t.get(..11)? else { return None };
        if ![phone, f1, f2, voice, breath, hiss].iter().all(|v| v.is_finite()) || stage < 0.5 {
            return None;
        }
        let phone = Phone::from_index(phone.max(0.0) as usize);
        let round = matches!(phone, Phone::UW | Phone::OW | Phone::UH | Phone::AO | Phone::OY | Phone::W | Phone::R | Phone::SH | Phone::CH);
        let mut pose = Self {
            jaw: (f1 - 250.0) / 600.0,
            tongue: (f2 - 700.0) / 1700.0,
            lips: if round { 0.1 } else { 0.8 },
            nose: 0.0,
            shut: 0.0,
            level: voice.max(breath).max(hiss),
        };
        match phone.manner() {
            Manner::Nasal => (pose.nose, pose.shut) = (1.0, 0.9),
            Manner::Stop => pose.shut = 1.0,
            Manner::Fricative | Manner::Affricate => pose.shut = 0.6,
            _ => {}
        }
        Some(pose.clamped())
    }

    fn clamped(self) -> Self {
        let c = |v: f32| v.clamp(0.0, 1.0);
        let wide = |v: f32| v.clamp(-0.1, 1.15);
        Self { jaw: wide(self.jaw), tongue: wide(self.tongue), lips: c(self.lips), nose: c(self.nose), shut: c(self.shut), level: c(self.level) }
    }

    /// Go some of the way to another one.
    pub fn follow(&mut self, to: Self, k: f32) {
        for (v, to) in [
            (&mut self.jaw, to.jaw),
            (&mut self.tongue, to.tongue),
            (&mut self.lips, to.lips),
            (&mut self.nose, to.nose),
            (&mut self.shut, to.shut),
            (&mut self.level, to.level),
        ] {
            *v += (to - *v) * k;
        }
    }

    /// How far the jaw hangs, in radians.
    fn drop(&self) -> f32 {
        0.30 * self.jaw * (1.0 - 0.85 * self.shut)
    }

    /// Top of the tongue, in head coordinates.
    fn hump(&self) -> Vec2 {
        vec2(0.505 + 0.175 * self.tongue, 0.648 + 0.115 * self.jaw - 0.03 * self.tongue * (1.0 - self.jaw))
    }
}

/// Width of the head for a height of one.
const WIDTH: f32 = 0.98;

/// Head coordinates (x to the face, y down, about one unit each way) to the
/// screen.
#[derive(Clone, Copy)]
struct Place {
    at: Vec2,
    k: f32,
    /// Looks to the left.
    turned: bool,
}

impl Place {
    fn new(r: Rect) -> Self {
        let k = (r.h / 1.08).min(r.w / WIDTH);
        Self { at: vec2(r.center().x - 0.5 * WIDTH * k, r.center().y - 0.54 * k), k, turned: false }
    }
    fn map(&self, q: Vec2) -> Vec2 {
        self.at + vec2(if self.turned { WIDTH - q.x } else { q.x }, q.y) * self.k
    }
    /// Enough for a soft line at this size.
    fn steps(&self) -> usize {
        (self.k / 26.0).clamp(6.0, 20.0) as usize
    }
    fn all(&self, q: &[Vec2]) -> Vec<Vec2> {
        q.iter().map(|q| self.map(*q)).collect()
    }
}

fn points<const N: usize>(q: [(f32, f32); N]) -> Vec<Vec2> {
    q.iter().map(|q| vec2(q.0, q.1)).collect()
}

/// A soft line through all points, with `n` steps from each to the next.
fn soft(q: &[Vec2], n: usize) -> Vec<Vec2> {
    let at = |i: isize| q[i.clamp(0, q.len() as isize - 1) as usize];
    let mut out = Vec::with_capacity(q.len() * n);
    for i in 0..q.len().saturating_sub(1) as isize {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for j in 0..n {
            let t = j as f32 / n as f32;
            let (t2, t3) = (t * t, t * t * t);
            out.push((b * 2.0 + (c - a) * t + (a * 2.0 - b * 5.0 + c * 4.0 - d) * t2 + (b * 3.0 - a - c * 3.0 + d) * t3) * 0.5);
        }
    }
    out.extend(q.last());
    out
}

/// Around the joint of the jaw.
fn swing(q: Vec2, angle: f32) -> Vec2 {
    let joint = vec2(0.36, 0.55);
    let (d, (s, c)) = (q - joint, angle.sin_cos());
    joint + vec2(d.x * c - d.y * s, d.x * s + d.y * c)
}

/// Where the tongue is on the screen: something to take hold of.
pub fn tongue_at(r: Rect, pose: &Pose) -> Vec2 {
    Place::new(r).map(pose.hump())
}

/// What a head on a stage has besides a mouth.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    /// Looks to the left.
    pub turned: bool,
    /// How far the eye is open.
    pub lids: f32,
    /// How far the brow is up.
    pub brow: f32,
}

/// Draw the head into `r`. `time` moves the vocal cords.
pub fn draw(p: &mut Painter, r: Rect, pose: &Pose, hue: Hue, time: f32) {
    draw_at(p, Place::new(r), pose, hue, time);
}

/// The head with an eye.
pub fn draw_face(p: &mut Painter, r: Rect, pose: &Pose, face: &Face, hue: Hue, time: f32) {
    let to = Place { turned: face.turned, ..Place::new(r) };
    let behind = to.all(&soft(&points([(0.24, 1.08), (0.23, 0.9), (0.13, 0.7), (0.07, 0.45), (0.13, 0.2), (0.32, 0.05), (0.55, 0.03), (0.73, 0.15), (0.775, 0.40), (0.86, 0.60), (0.80, 0.86), (0.54, 0.93), (0.525, 1.08)]), 6));
    p.polygon(&behind, theme::FILM.alpha(0.72));
    draw_at(p, to, pose, hue, time);
    let (n, line) = (to.steps(), (to.k / 210.0).clamp(1.0, 2.4));
    let ink = hue.base.alpha(0.85);
    // Seen from the side: two lids that meet behind, and a lens in front.
    let open = face.lids.clamp(0.0, 1.0);
    let q = |x: f32, y: f32| vec2(x, 0.432 + y);
    let upper = [q(0.652, 0.004), q(0.688, 0.002 - 0.026 * open), q(0.742, 0.004 - 0.026 * open)];
    let lower = [q(0.652, 0.004), q(0.695, 0.006 + 0.012 * open), q(0.738, 0.006 + 0.013 * open)];
    p.polyline(&to.all(&soft(&upper, n)), (line * 1.15, ink));
    p.polyline(&to.all(&soft(&lower, n)), (line * 0.8, hue.base.alpha(0.5)));
    if open > 0.3 {
        // The ball bulges between the lids, with the iris seen edge-on.
        let turn = |i: usize, of: f32, from: f32| ((i as f32 / 12.0) * of + from).sin_cos();
        let bulge: Vec<Vec2> = (0..=12).map(|i| turn(i, 3.0, -1.5)).map(|(s, c)| q(0.735 + 0.008 * c, -0.004 + 0.019 * open * s)).collect();
        p.polyline(&to.all(&bulge), (line * 0.8, ink));
        let iris: Vec<Vec2> = (0..12).map(|i| turn(i, std::f32::consts::TAU, 0.0)).map(|(s, c)| q(0.728 + 0.0065 * c, -0.004 + 0.016 * open * s)).collect();
        p.with_glow(0.6 * open, |p| p.polygon(&to.all(&iris), hue.bright.alpha(open)));
    }
    let up = -0.026 * face.brow;
    let brow = [vec2(0.642, 0.372 + up * 0.5), vec2(0.695, 0.350 + up), vec2(0.755, 0.358 + up * 0.8)];
    p.polyline(&to.all(&soft(&brow, n)), (line * 1.2, ink));
    if to.k > 90.0 {
        let ear = points([(0.352, 0.485), (0.345, 0.44), (0.305, 0.425), (0.280, 0.46), (0.292, 0.515), (0.315, 0.56), (0.338, 0.572), (0.350, 0.545)]);
        let inner = points([(0.330, 0.465), (0.308, 0.458), (0.302, 0.490), (0.322, 0.520)]);
        p.polyline(&to.all(&soft(&ear, n)), (line * 0.8, hue.base.alpha(0.45)));
        p.polyline(&to.all(&soft(&inner, n)), (line * 0.6, hue.base.alpha(0.3)));
    }
    // It ends in the dark.
    let (x, y) = (to.at.x + if to.turned { WIDTH - 0.54 } else { 0.225 } * to.k, to.at.y + 0.93 * to.k);
    let dark = theme::FILM;
    p.fill(rect(x, y, to.k * 0.315, to.k * 0.165), 0.0, Paint::vertical(dark.alpha(0.0), dark));
}

fn draw_at(p: &mut Painter, to: Place, pose: &Pose, hue: Hue, time: f32) {
    let a = pose.drop();
    let small = to.k < 70.0;
    let n = to.steps();
    let line = if small { 1.0 } else { (to.k / 210.0).clamp(1.25, 2.4) };
    let level = pose.level;
    let purse = 0.035 * (1.0 - pose.lips);
    // Lips meet where nothing gets out.
    let meet = 0.02 * pose.shut;

    let skull = points([(0.24, 1.08), (0.23, 0.9), (0.13, 0.7), (0.07, 0.45), (0.13, 0.2), (0.32, 0.05), (0.55, 0.03), (0.73, 0.15), (0.785, 0.32), (0.775, 0.40), (0.83, 0.50), (0.885, 0.575), (0.86, 0.615), (0.81, 0.625)]);
    let mut upper = points([(0.81, 0.625), (0.83, 0.655), (0.862, 0.69), (0.835, 0.712)]);
    for q in &mut upper[2..] {
        q.x += purse;
        q.y += meet;
    }
    let below = |x: f32, y: f32| swing(vec2(x, y), a);
    let mut lower = vec![below(0.832, 0.716), below(0.856, 0.745), below(0.805, 0.79), below(0.812, 0.85), below(0.765, 0.905), below(0.64, 0.905)];
    for q in &mut lower[..2] {
        q.x += purse;
        q.y -= meet;
    }
    let throat = points([(0.535, 0.93), (0.525, 1.08)]);

    let mut outline = soft(&skull, n);
    outline.extend(soft(&upper, n));
    let mut jaw = lower.clone();
    jaw.extend(throat);
    let jaw = soft(&jaw, n);
    let (outline, jaw) = (to.all(&outline), to.all(&jaw));
    let mut body = outline.clone();
    body.extend(jaw.iter().copied());
    p.polygon(&body, hue.base.alpha(0.07 + 0.05 * level));

    // The way of the air: back of the throat, palate, teeth.
    let palate = points([(0.795, 0.705), (0.785, 0.655), (0.74, 0.61), (0.66, 0.585), (0.56, 0.585)]);
    let wall = points([(0.40, 0.50), (0.385, 0.62), (0.38, 0.8), (0.375, 1.08)]);
    // Open to the nose it hangs, else it touches the wall.
    let open = pose.nose;
    let veil = points([(0.56, 0.585), (0.49, 0.585 + 0.02 * open), (0.402 + 0.055 * open, 0.60 + 0.085 * open)]);
    let ink = hue.base.alpha(0.55);
    if !small {
        // The nose, brighter when the air goes through it.
        let hollow = points([(0.41, 0.53), (0.52, 0.50), (0.68, 0.50), (0.80, 0.54), (0.845, 0.60)]);
        let c = hue.base.alpha(0.22 + 0.7 * open);
        p.with_glow(open * (0.3 + level), |p| p.polyline(&to.all(&soft(&hollow, n)), (1.0, c)));
    }
    p.polyline(&to.all(&soft(&palate, n)), (1.0, ink));
    p.polyline(&to.all(&soft(&wall, n)), (1.0, ink));
    p.polyline(&to.all(&soft(&veil, n)), (line, hue.base));

    let hump = pose.hump();
    let tip = {
        let rest = below(0.765, 0.735);
        // The tip closes the mouth for some consonants.
        rest + (vec2(0.775, 0.665) - rest) * (0.5 * pose.shut)
    };
    let mut top = vec![vec2(0.455, 0.95), vec2(0.445, 0.84), vec2(hump.x - 0.075, hump.y + 0.055), hump, vec2(hump.x + (tip.x - hump.x) * 0.55, hump.y + (tip.y - hump.y) * 0.3), tip];
    // Rooted in the chin.
    let under = [below(0.725, 0.79), below(0.68, 0.845), below(0.60, 0.89), below(0.52, 0.95)];
    top.extend(under);
    let tongue = to.all(&soft(&top, n));
    p.polygon(&tongue, hue.base.alpha(0.22 + 0.35 * level));
    let over = &tongue[..=(5 * n).min(tongue.len() - 1)];
    p.with_glow(0.3 + level, |p| p.polyline(over, (line + 0.25, hue.bright)));

    // Teeth.
    if !small {
        let tooth = |p: &mut Painter, a: Vec2, b: Vec2| p.line(to.map(a), to.map(b), (1.5, theme::BONE.alpha(0.8)));
        tooth(p, vec2(0.797, 0.67), vec2(0.80, 0.703));
        tooth(p, below(0.795, 0.722), below(0.79, 0.755));
    }

    // The cords clap, slowed down to be seen.
    let clap = 0.012 * level * (0.5 + 0.5 * (time * 21.0).sin());
    for side in [-1.0, 1.0] {
        let y = 1.005 + side * (0.006 + clap);
        p.with_glow(level, |p| p.line(to.map(vec2(0.388, y)), to.map(vec2(0.452, y)), (line, hue.bright)));
    }

    p.with_glow(0.15 + 0.3 * level, |p| {
        p.polyline(&outline, (line, hue.base.alpha(0.85)));
        p.polyline(&jaw, (line, hue.base.alpha(0.85)));
    });

    // And out it comes.
    let gap = 1.0 - pose.shut;
    if level > 0.02 && !small {
        let from = to.map((upper[3] + lower[0]) * 0.5);
        for i in 0..3 {
            let far = (time * 0.9 + i as f32 / 3.0).fract();
            let c = hue.base.alpha(level * gap * (1.0 - far) * 0.8);
            let ahead = if to.turned { std::f32::consts::PI } else { 0.0 };
            p.arc(from, to.k * (0.05 + 0.17 * far), ahead - 0.5, ahead + 0.5, (1.0, c));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tongue_stays_in_the_mouth() {
        for jaw in 0..=10 {
            for tongue in 0..=10 {
                let q = Pose { jaw: jaw as f32 / 10.0, tongue: tongue as f32 / 10.0, ..Default::default() }.hump();
                assert!(q.y > 0.59 && q.y < 0.80 && q.x > 0.45 && q.x < 0.76, "{q:?}");
            }
        }
    }

    #[test]
    fn a_singer_hums_through_the_nose() {
        let tell = |p: Phone| [p as u8 as f32, 60.0, 700.0, 1200.0, 2500.0, 0.0, 0.0, 1.0, 0.0, 0.0, 2.0];
        let [hum, ah] = [Phone::M, Phone::AA].map(|p| Pose::sung(&tell(p)).expect("sings"));
        assert!(hum.nose > 0.9 && hum.shut > 0.8 && ah.nose == 0.0 && ah.shut == 0.0 && ah.jaw > 0.6);
        let mut quiet = tell(Phone::AA);
        quiet[10] = 0.0;
        assert!(Pose::sung(&quiet).is_none() && Pose::sung(&quiet[..5]).is_none());
    }

    #[test]
    fn nonsense_is_no_pose() {
        assert!(Pose::read(&[0.0; 8]).is_none());
        assert!(Pose::read(&[f32::NAN; 11]).is_none());
        assert_eq!(Pose::read(&[9.0; 11]).map(|p| p.nose), Some(1.0));
    }
}
