//! The [`Painter`] records shapes for one frame.

use std::collections::BTreeMap;

use anyhow::Result;
use bytemuck::{Pod, Zeroable};

use crate::color::Color;
use crate::geom::{Rect, Transform, Vec2, rect, vec2};
use crate::gfx::paint::{Align, Paint, Path, Radii, Stroke, cubic, cubic_steps};
use crate::gfx::text::{ATLAS, Fonts, PHASES, TextStyle};
use crate::theme;

/// One shape as the shader sees it. Coordinates are physical pixels.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Inst {
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub col0: [u16; 4],
    pub col1: [u16; 4],
    pub col2: [u16; 4],
    pub kind: u32,
    pub clip: u32,
    pub glow: f32,
    pub flags: u32,
    pub pad: [u32; 2],
}

pub(crate) mod kind {
    pub const RECT: u32 = 0;
    pub const GLYPH: u32 = 1;
    pub const SEGMENT: u32 = 2;
    pub const ARC: u32 = 3;
    pub const WAVE: u32 = 4;
    pub const POLYGON: u32 = 5;
    pub const IMAGE: u32 = 6;
    pub const HEAT: u32 = 7;
    pub const BACKDROP: u32 = 8;
    pub const FILM: u32 = 9;
}

mod flag {
    pub const ADDITIVE: u32 = 1;
    pub const LINEAR: u32 = 2;
    pub const RADIAL: u32 = 4;
    pub const BUTT_START: u32 = 8;
    pub const BUTT_END: u32 = 16;
    pub const JOIN_START: u32 = 32;
    pub const JOIN_END: u32 = 64;
    pub const AREA: u32 = 128;
    /// A segment whose width at the far end is in `c[3]`.
    pub const TAPER: u32 = 256;
}

/// Intersection of a rectangle and a rounded rectangle, physical pixels.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct ClipGpu {
    /// min x, min y, max x, max y
    pub bounds: [f32; 4],
    pub round: [f32; 4],
    pub radius: f32,
    pub pad: [f32; 3],
}

/// A run of instances that share an image.
#[derive(Clone, Copy)]
pub(crate) struct Batch {
    pub start: u32,
    pub end: u32,
    pub texture: Option<TextureId>,
    /// Blur what has been drawn so far before drawing this batch.
    pub snapshot: bool,
}

#[derive(Default)]
pub(crate) struct Layer {
    pub insts: Vec<Inst>,
    pub batches: Vec<Batch>,
    has_snapshot: bool,
}

/// Handle to an image made with [`Painter::create_texture`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureId(pub(crate) u32);

/// Texel layout of a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureKind {
    /// 4 bytes per texel, sRGB with straight alpha; for [`Painter::image`].
    Rgba,
    /// 1 byte per texel; for [`Painter::heatmap`].
    Value,
}

pub(crate) enum TextureOp {
    Create {
        id: TextureId,
        w: u32,
        h: u32,
        kind: TextureKind,
    },
    Update {
        id: TextureId,
        at: [u32; 2],
        size: [u32; 2],
        data: Vec<u8>,
    },
    Free(TextureId),
}

#[derive(Clone, Copy)]
struct State {
    /// Local logical → physical pixels.
    xf: Transform,
    opacity: f32,
    glow: f32,
    additive: bool,
    snap: bool,
    clip: u32,
    clip_px: Rect,
    layer: i32,
}

/// Well-known layers. Higher ones are drawn (and hit) above lower ones;
/// anything in between is allowed.
pub mod layer {
    pub const MAIN: i32 = 0;
    pub const FLOATING: i32 = 100;
    pub const MODAL: i32 = 200;
    pub const POPUP: i32 = 300;
    pub const DRAG: i32 = 400;
    pub const TOOLTIP: i32 = 500;
    pub const TOAST: i32 = 600;
}

/// Records shapes in logical pixels; the renderer draws them all at once.
///
/// State (transform, clip, opacity, glow, layer …) is changed for the
/// duration of a closure: `p.with_glow(1.0, |p| p.line(a, b, stroke))`.
/// [`Painter::save`] / [`Painter::restore`] do the same without a closure.
///
/// Fills and hairlines snap to physical pixels unless the content is zoomed
/// or [`Painter::with_snap`]`(false, …)` is in effect.
pub struct Painter {
    pub fonts: Fonts,
    /// User preference: multiplies every text size.
    pub text_scale: f32,
    pub(crate) layers: BTreeMap<i32, Layer>,
    pub(crate) clips: Vec<ClipGpu>,
    pub(crate) data: Vec<f32>,
    pub(crate) texture_ops: Vec<TextureOp>,
    next_texture: u32,
    state: State,
    stack: Vec<State>,
    scale: f32,
    size: Vec2,
    scratch_glyphs: Vec<(char, u8, f32)>,
    scratch_points: Vec<Vec2>,
}

fn pack(c: Color, k: f32) -> [u16; 4] {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
    [q(c.r), q(c.g), q(c.b), q(c.a * k)]
}

impl Painter {
    pub fn new() -> Result<Self> {
        Ok(Self {
            fonts: Fonts::new()?,
            text_scale: 1.0,
            layers: BTreeMap::new(),
            clips: Vec::new(),
            data: Vec::new(),
            texture_ops: Vec::new(),
            next_texture: 0,
            state: State {
                xf: Transform::IDENTITY,
                opacity: 1.0,
                glow: 0.0,
                additive: false,
                snap: true,
                clip: 0,
                clip_px: Rect::EVERYTHING,
                layer: 0,
            },
            stack: Vec::new(),
            scale: 1.0,
            size: Vec2::ZERO,
            scratch_glyphs: Vec::new(),
            scratch_points: Vec::new(),
        })
    }

    /// Forget everything recorded and start a frame of `size` logical
    /// pixels at `scale` physical pixels per logical one.
    pub fn begin(&mut self, size: Vec2, scale: f32) {
        self.fonts.begin_frame();
        for l in self.layers.values_mut() {
            l.insts.clear();
            l.batches.clear();
            l.has_snapshot = false;
        }
        self.clips.clear();
        self.data.clear();
        self.stack.clear();
        self.scale = scale;
        self.size = size;
        let all = rect(0.0, 0.0, size.x * scale, size.y * scale);
        self.state = State {
            xf: Transform::scale(scale),
            opacity: 1.0,
            glow: 0.0,
            additive: false,
            snap: true,
            clip: 0,
            clip_px: all,
            layer: 0,
        };
        self.clips.push(ClipGpu {
            bounds: [0.0, 0.0, all.w, all.h],
            round: [0.0, 0.0, all.w, all.h],
            radius: 0.0,
            pad: [0.0; 3],
        });
    }

    /// Physical pixels per logical pixel of the target.
    pub fn scale(&self) -> f32 {
        self.scale
    }
    /// Size of the target in logical pixels.
    pub fn size(&self) -> Vec2 {
        self.size
    }
    /// Thickness of one physical pixel here: the finest crisp line.
    pub fn hair(&self) -> f32 {
        1.0 / self.state.xf.scale
    }
    /// Number of shapes recorded so far.
    pub fn shape_count(&self) -> usize {
        self.layers.values().map(|l| l.insts.len()).sum()
    }

    // --- state ---------------------------------------------------------

    pub fn save(&mut self) {
        self.stack.push(self.state);
    }
    pub fn restore(&mut self) {
        if let Some(s) = self.stack.pop() {
            self.state = s;
        }
    }
    fn scoped<R>(&mut self, set: impl FnOnce(&mut Self), f: impl FnOnce(&mut Self) -> R) -> R {
        self.save();
        set(self);
        let r = f(self);
        self.restore();
        r
    }

    /// Draw as light: `amount` 1 is a normal glow, 0 none, 3 blinding.
    pub fn with_glow<R>(&mut self, amount: f32, f: impl FnOnce(&mut Self) -> R) -> R {
        self.scoped(|p| p.set_glow(amount), f)
    }
    /// Add colours to what is below instead of covering it.
    pub fn with_additive<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        self.scoped(|p| p.state.additive = true, f)
    }
    /// Multiply the opacity of every shape (overlaps within the group show).
    pub fn with_opacity<R>(&mut self, k: f32, f: impl FnOnce(&mut Self) -> R) -> R {
        self.scoped(|p| p.mul_opacity(k), f)
    }
    pub fn with_transform<R>(&mut self, t: Transform, f: impl FnOnce(&mut Self) -> R) -> R {
        self.scoped(|p| p.push_transform(t), f)
    }
    /// Clip to a rectangle, optionally with round corners. Clips nest; of
    /// several rounded ones only the innermost keeps its corners.
    pub fn with_clip<R>(&mut self, r: Rect, radius: f32, f: impl FnOnce(&mut Self) -> R) -> R {
        self.scoped(|p| p.push_clip(r, radius), f)
    }
    /// Draw on another [`layer`]; the clip and transform stay.
    pub fn with_layer<R>(&mut self, z: i32, f: impl FnOnce(&mut Self) -> R) -> R {
        self.scoped(|p| p.set_layer(z), f)
    }
    /// Snapping to physical pixels; turn off for things that move smoothly.
    pub fn with_snap<R>(&mut self, on: bool, f: impl FnOnce(&mut Self) -> R) -> R {
        self.scoped(|p| p.state.snap = on, f)
    }

    /// Change the glow until the next [`Painter::restore`].
    pub fn set_glow(&mut self, amount: f32) {
        self.state.glow = amount;
    }
    pub fn set_additive(&mut self, on: bool) {
        self.state.additive = on;
    }
    pub fn set_layer(&mut self, z: i32) {
        self.state.layer = z;
    }
    pub fn mul_opacity(&mut self, k: f32) {
        self.state.opacity *= k.clamp(0.0, 1.0);
    }
    /// Apply `t` to everything drawn until the next [`Painter::restore`].
    pub fn push_transform(&mut self, t: Transform) {
        self.state.xf = self.state.xf.then_inner(t);
    }
    /// Intersect the clip until the next [`Painter::restore`].
    pub fn push_clip(&mut self, r: Rect, radius: f32) {
        let px = self.snap_rect(self.state.xf.apply_rect(r));
        let bounds = self.state.clip_px.intersect(px);
        let old = self.clips[self.state.clip as usize];
        let (round, radius) = if radius > 0.0 {
            (
                [px.x, px.y, px.right(), px.bottom()],
                radius * self.state.xf.scale,
            )
        } else {
            (old.round, old.radius)
        };
        self.state.clip_px = bounds;
        self.state.clip = self.clips.len() as u32;
        self.clips.push(ClipGpu {
            bounds: [bounds.x, bounds.y, bounds.right(), bounds.bottom()],
            round,
            radius,
            pad: [0.0; 3],
        });
    }
    /// Forget clip and transform, as popups do: window coordinates.
    pub fn reset_to_window(&mut self) {
        self.state.xf = Transform::scale(self.scale);
        self.state.clip = 0;
        self.state.clip_px = rect(0.0, 0.0, self.size.x * self.scale, self.size.y * self.scale);
        self.state.opacity = 1.0;
        self.state.glow = 0.0;
        self.state.additive = false;
    }

    /// Local coordinates → window (logical) coordinates.
    pub fn to_window(&self) -> Transform {
        let k = 1.0 / self.scale;
        Transform {
            offset: self.state.xf.offset * k,
            scale: self.state.xf.scale * k,
        }
    }
    /// The visible area in local coordinates: skip what lies outside.
    pub fn clip_bounds(&self) -> Rect {
        self.state.xf.invert().apply_rect(self.state.clip_px)
    }
    pub fn current_layer(&self) -> i32 {
        self.state.layer
    }
    pub fn opacity(&self) -> f32 {
        self.state.opacity
    }

    fn unzoomed(&self) -> bool {
        self.state.snap && (self.state.xf.scale - self.scale).abs() < 1e-4
    }

    fn snap_rect(&self, r: Rect) -> Rect {
        if !self.unzoomed() {
            return r;
        }
        let (x, y) = (r.x.round(), r.y.round());
        let keep = |size: f32, end: f32, start: f32| {
            // Never let a thin rectangle vanish.
            if size > 0.01 {
                (end.round() - start).max(1.0)
            } else {
                0.0
            }
        };
        rect(x, y, keep(r.w, r.right(), x), keep(r.h, r.bottom(), y))
    }

    fn push(&mut self, bounds: Rect, inst: Inst) {
        self.push_textured(bounds, inst, None, false);
    }

    fn push_textured(
        &mut self,
        bounds: Rect,
        inst: Inst,
        texture: Option<TextureId>,
        backdrop: bool,
    ) {
        // An empty clip would still show its edge as a hairline.
        let clip = self.state.clip_px;
        if self.state.opacity <= 0.0 || clip.is_empty() || !bounds.inset(-1.0).intersects(clip) {
            return;
        }
        let l = self.layers.entry(self.state.layer).or_default();
        let at = l.insts.len() as u32;
        l.insts.push(inst);
        let snapshot = backdrop && !l.has_snapshot;
        l.has_snapshot |= backdrop;
        match l.batches.last_mut() {
            Some(b) if !snapshot && (texture.is_none() || b.texture == texture) => b.end = at + 1,
            Some(b) if !snapshot && b.texture.is_none() => {
                b.texture = texture;
                b.end = at + 1;
            }
            _ => l.batches.push(Batch {
                start: at,
                end: at + 1,
                texture,
                snapshot,
            }),
        }
    }

    fn inst(&self, kind: u32) -> Inst {
        Inst {
            a: [0.0; 4],
            b: [0.0; 4],
            c: [0.0; 4],
            col0: [0; 4],
            col1: [0; 4],
            col2: [0; 4],
            kind,
            clip: self.state.clip,
            glow: self.state.glow,
            flags: if self.state.additive {
                flag::ADDITIVE
            } else {
                0
            },
            pad: [0; 2],
        }
    }

    // --- rectangles and circles ------------------------------------------

    /// A filled rectangle.
    pub fn fill(&mut self, r: Rect, radius: impl Into<Radii>, paint: impl Into<Paint>) {
        self.plate(r, radius, paint, 0.0, Color::TRANSPARENT);
    }

    /// A rectangle outline, drawn inside `r`.
    pub fn stroke(&mut self, r: Rect, radius: impl Into<Radii>, width: f32, color: Color) {
        self.plate(r, radius, color.alpha(0.0), width, color);
    }

    /// Fill and outline in one shape.
    pub fn plate(
        &mut self,
        r: Rect,
        radius: impl Into<Radii>,
        paint: impl Into<Paint>,
        border: f32,
        border_color: Color,
    ) {
        let k = self.state.xf.scale;
        let px = self.snap_rect(self.state.xf.apply_rect(r));
        self.rect_px(
            px,
            radius.into().0.map(|v| v * k),
            paint.into(),
            border * k,
            border_color,
        );
    }

    fn rect_px(&mut self, px: Rect, radii: [f32; 4], paint: Paint, border: f32, bc: Color) {
        let o = self.state.opacity;
        let mut i = self.inst(kind::RECT);
        i.a = [px.x, px.y, px.w, px.h];
        i.b = radii;
        i.c[0] = if self.unzoomed() && border > 0.0 {
            border.round().max(1.0)
        } else {
            border
        };
        i.col2 = pack(bc, o);
        match paint {
            Paint::Solid(c) => i.col0 = pack(c, o),
            Paint::Linear { from, to, angle } => {
                i.flags |= flag::LINEAR;
                i.col0 = pack(from, o);
                i.col1 = pack(to, o);
                i.c[1] = angle;
            }
            Paint::Radial {
                from,
                to,
                center,
                radius,
            } => {
                i.flags |= flag::RADIAL;
                i.col0 = pack(from, o);
                i.col1 = pack(to, o);
                i.c[1] = center.x;
                i.c[2] = center.y;
                i.c[3] = radius * self.state.xf.scale;
            }
        }
        self.push(px, i);
    }

    /// A filled circle (never snapped, so it can sit anywhere).
    pub fn circle(&mut self, c: Vec2, r: f32, paint: impl Into<Paint>) {
        self.disc(c, r, paint, 0.0, Color::TRANSPARENT);
    }

    /// A circle with an outline drawn inside its radius.
    pub fn disc(&mut self, c: Vec2, r: f32, paint: impl Into<Paint>, border: f32, bc: Color) {
        let k = self.state.xf.scale;
        let px = self
            .state
            .xf
            .apply_rect(Rect::from_center(c, r * 2.0, r * 2.0));
        self.save();
        self.state.snap = false;
        self.rect_px(px, [r * k; 4], paint.into(), border * k, bc);
        self.restore();
    }

    /// A circle outline centred on radius `r`.
    pub fn ring(&mut self, c: Vec2, r: f32, width: f32, color: Color) {
        self.arc(c, r, 0.0, std::f32::consts::TAU, (width, color));
    }

    /// An arc centred on radius `r`, from `a0` to `a1` in radians (0 =
    /// right, clockwise on screen). Gradients run along it; no dashes.
    pub fn arc(&mut self, c: Vec2, r: f32, a0: f32, a1: f32, stroke: impl Into<Stroke>) {
        let s = stroke.into();
        let k = self.state.xf.scale;
        let p = self.state.xf.apply(c);
        let o = self.state.opacity;
        let mut i = self.inst(kind::ARC);
        i.a = [p.x, p.y, r * k, s.width * k];
        let (lo, hi, c0, c1) = if a0 <= a1 {
            (a0, a1, s.color, s.to.unwrap_or(s.color))
        } else {
            (a1, a0, s.to.unwrap_or(s.color), s.color)
        };
        i.b = [lo, hi, 0.0, 0.0];
        i.col0 = pack(c0, o);
        i.col1 = pack(c1, o);
        if s.butt {
            i.flags |= flag::BUTT_START | flag::BUTT_END;
        }
        let e = (r + s.width) * k * 2.0;
        self.push(Rect::from_center(p, e, e), i);
    }

    // --- lines -----------------------------------------------------------

    pub fn line(&mut self, a: Vec2, b: Vec2, stroke: impl Into<Stroke>) {
        self.polyline(&[a, b], stroke);
    }
    /// A horizontal line, crisp: exactly `width` thick after snapping.
    pub fn hline(&mut self, x0: f32, x1: f32, y: f32, width: f32, color: Color) {
        self.fill(rect(x0, y - width * 0.5, x1 - x0, width), 0.0, color);
    }
    /// A vertical line, crisp.
    pub fn vline(&mut self, x: f32, y0: f32, y1: f32, width: f32, color: Color) {
        self.fill(rect(x - width * 0.5, y0, width, y1 - y0), 0.0, color);
    }

    /// Connected lines with round joins, without overdraw at the joints.
    pub fn polyline(&mut self, points: &[Vec2], stroke: impl Into<Stroke>) {
        self.poly(points, false, &stroke.into(), None, None);
    }
    /// Like [`Painter::polyline`], back to the first point.
    pub fn closed_polyline(&mut self, points: &[Vec2], stroke: impl Into<Stroke>) {
        self.poly(points, true, &stroke.into(), None, None);
    }
    /// A polyline with a colour per point.
    pub fn polyline_colored(&mut self, points: &[Vec2], colors: &[Color], width: f32) {
        let s = Stroke::new(width, Color::WHITE);
        self.poly(points, false, &s, Some(colors), None);
    }

    /// As `polyline_colored`, with a width per point, as from a pen that is
    /// pressed. Points should lie close together where the width changes.
    pub fn polyline_pressed(&mut self, points: &[Vec2], colors: &[Color], widths: &[f32]) {
        let s = Stroke::new(widths.iter().copied().fold(0.0, f32::max), Color::WHITE);
        self.poly(points, false, &s, Some(colors), Some(widths));
    }

    fn poly(&mut self, points: &[Vec2], closed: bool, s: &Stroke, colors: Option<&[Color]>, widths: Option<&[f32]>) {
        let k = self.state.xf.scale;
        let reach = Rect::from_points(self.state.clip_px.min(), self.state.clip_px.max())
            .inset(-(s.width * k + 2.0));
        let xf = self.state.xf;
        let mut pts = std::mem::take(&mut self.scratch_points);
        pts.clear();
        pts.extend(points.iter().map(|p| xf.apply(*p)));
        while closed && pts.len() > 2 && pts[0].distance(pts[pts.len() - 1]) < 0.02 {
            pts.pop();
        }
        let n = pts.len();
        if n < 2 {
            self.scratch_points = pts;
            return;
        }
        let segs = if closed { n } else { n - 1 };
        let total: f32 = if s.to.is_some() {
            (0..segs).map(|i| pts[i].distance(pts[(i + 1) % n])).sum()
        } else {
            1.0
        };
        let o = self.state.opacity;
        let far = s.to.unwrap_or(s.color);
        let mut dist = 0.0;
        // Previous distinct point, for the joint.
        let mut prev = closed.then(|| pts[n - 1]);
        for i in 0..segs {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let len = a.distance(b);
            if len < 0.02 && n > 2 {
                continue;
            }
            let next = if closed || i + 2 < n {
                (i + 2..n + if closed { 2 } else { 0 })
                    .map(|j| pts[j % n])
                    .find(|q| q.distance(b) >= 0.02)
            } else {
                None
            };
            let bounds = Rect::from_points(a, b);
            if bounds.inset(-(s.width * k + 1.0)).intersects(reach) {
                let mut inst = self.inst(kind::SEGMENT);
                inst.a = [a.x, a.y, b.x, b.y];
                let (p0, p1) = (prev.unwrap_or(a), next.unwrap_or(b));
                inst.b = [p0.x, p0.y, p1.x, p1.y];
                inst.c[0] = s.width * k;
                if let Some(w) = widths {
                    inst.c[0] = w[i.min(w.len() - 1)] * k;
                    inst.c[3] = w[(i + 1).min(w.len() - 1)] * k;
                    inst.flags |= flag::TAPER;
                }
                if let Some((on, off, phase)) = s.dash {
                    inst.c[1] = on * k;
                    inst.c[2] = (off * k).max(0.01);
                    inst.c[3] = dist - phase * k;
                }
                let joins = [
                    (prev.is_some(), flag::JOIN_START, flag::BUTT_START),
                    (next.is_some(), flag::JOIN_END, flag::BUTT_END),
                ];
                for (joined, join, butt) in joins {
                    if joined {
                        inst.flags |= join;
                    } else if s.butt {
                        inst.flags |= butt;
                    }
                }
                let (c0, c1) = match colors {
                    Some(c) => (c[i.min(c.len() - 1)], c[(i + 1).min(c.len() - 1)]),
                    None => (
                        s.color.mix(far, dist / total),
                        s.color.mix(far, (dist + len) / total),
                    ),
                };
                inst.col0 = pack(c0, o);
                inst.col1 = pack(c1, o);
                self.push(bounds.inset(-s.width * k), inst);
            }
            dist += len;
            prev = Some(a);
        }
        self.scratch_points = pts;
    }

    /// A cubic Bézier curve.
    pub fn bezier(&mut self, a: Vec2, c1: Vec2, c2: Vec2, b: Vec2, stroke: impl Into<Stroke>) {
        let n = cubic_steps(a, c1, c2, b, self.state.xf.scale);
        let pts: Vec<Vec2> = (0..=n)
            .map(|i| cubic(a, c1, c2, b, i as f32 / n as f32))
            .collect();
        self.polyline(&pts, stroke);
    }

    pub fn stroke_path(&mut self, path: &Path, stroke: impl Into<Stroke>) {
        let s = stroke.into();
        for sub in path.flatten(self.state.xf.scale) {
            self.poly(&sub.points, sub.closed, &s, None, None);
        }
    }
    /// Fill each part of a path separately.
    pub fn fill_path(&mut self, path: &Path, color: Color) {
        for sub in path.flatten(self.state.xf.scale) {
            self.polygon(&sub.points, color);
        }
    }

    /// Any simple polygon, convex or not. Meant for shapes of up to some
    /// hundred points; use [`Painter::area`] for areas under curves.
    pub fn polygon(&mut self, points: &[Vec2], color: Color) {
        self.rounded_polygon(points, 0.0, color);
    }

    /// A polygon grown by `round` with round corners.
    pub fn rounded_polygon(&mut self, points: &[Vec2], round: f32, color: Color) {
        if points.len() < 3 {
            return;
        }
        let xf = self.state.xf;
        let start = self.data.len();
        let (mut lo, mut hi) = (vec2(f32::MAX, f32::MAX), vec2(f32::MIN, f32::MIN));
        for p in points {
            let q = xf.apply(*p);
            lo = vec2(lo.x.min(q.x), lo.y.min(q.y));
            hi = vec2(hi.x.max(q.x), hi.y.max(q.y));
            self.data.extend([q.x, q.y]);
        }
        let round = round * xf.scale;
        let bounds = Rect::from_points(lo, hi).inset(-round);
        let mut i = self.inst(kind::POLYGON);
        i.a = [bounds.x, bounds.y, bounds.w, bounds.h];
        i.b = [start as f32, points.len() as f32, round, 0.0];
        i.col0 = pack(color, self.state.opacity);
        self.push(bounds, i);
    }

    /// A lit surface that carries dark text: its light spills outwards, but
    /// the middle stays calm enough to read.
    pub fn lit_fill(
        &mut self,
        r: Rect,
        radius: impl Into<Radii>,
        paint: impl Into<Paint>,
        glow: f32,
    ) {
        let (radius, paint) = (radius.into(), paint.into());
        let rim = match paint {
            Paint::Solid(c) => c,
            Paint::Linear { to, .. } | Paint::Radial { to, .. } => to,
        };
        self.with_glow(glow, |p| p.stroke(r, radius, 1.5, rim));
        self.with_glow(0.0, |p| p.fill(r, radius, paint));
    }

    // --- waveforms and areas -----------------------------------------------

    /// A waveform from `[min, max]` columns (amplitude ±1 fills the height),
    /// spread evenly over `r`. `body` colours the outside, `core` the middle.
    ///
    /// Cheap however many columns there are: invisible ones are skipped and
    /// the rest is one shape. Give about one column per physical pixel;
    /// more are merged.
    pub fn wave(&mut self, r: Rect, columns: &[[f32; 2]], body: Color, core: Color) {
        self.columns(r, columns, body, core, 0);
    }

    fn columns(&mut self, r: Rect, cols: &[[f32; 2]], c0: Color, c1: Color, flags: u32) {
        if cols.is_empty() || r.is_empty() {
            return;
        }
        let px = self.state.xf.apply_rect(r);
        let vis = self.state.clip_px.intersect(px);
        if vis.is_empty() {
            return;
        }
        let n = cols.len();
        let cw = px.w / n as f32;
        let group = (1.0 / cw).floor().max(1.0) as usize;
        let clampi = |v: f32| (v.max(0.0) as usize).min(n);
        let i0 = clampi((vis.x - px.x) / cw - 2.0) / group * group;
        let i1 = clampi((vis.right() - px.x) / cw + 3.0 + group as f32);
        let start = self.data.len();
        let mut count = 0;
        for g in cols[i0..i1].chunks(group) {
            let lo = g.iter().fold(f32::MAX, |m, c| m.min(c[0]));
            let hi = g.iter().fold(f32::MIN, |m, c| m.max(c[1]));
            self.data.extend([lo, hi]);
            count += 1;
        }
        let gw = cw * group as f32;
        let mut i = self.inst(kind::WAVE);
        i.flags |= flags;
        i.a = [px.x + i0 as f32 * cw, px.y, gw * count as f32, px.h];
        // End of the real data: the last group may be incomplete.
        i.b = [
            start as f32,
            count as f32,
            px.right().min(i.a[0] + i.a[2]),
            0.0,
        ];
        i.col0 = pack(c0, self.state.opacity);
        i.col1 = pack(c1, self.state.opacity);
        self.push(px, i);
    }

    /// The area between a curve (points sorted by x) and `base_y`, coloured
    /// `far` at the base and `near` at the height of the curve's peak.
    pub fn area(&mut self, points: &[Vec2], base_y: f32, near: Color, far: Color) {
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return;
        };
        let clip = self.clip_bounds();
        let (x0, x1) = (first.x.max(clip.x - 2.0), last.x.min(clip.right() + 2.0));
        if x1 <= x0 {
            return;
        }
        let top = points.iter().fold(base_y, |m, p| m.min(p.y));
        let bottom = points.iter().fold(base_y, |m, p| m.max(p.y));
        let r = rect(x0, top, x1 - x0, (bottom - top).max(0.01));
        let n = ((r.w * self.state.xf.scale).ceil() as usize).clamp(1, 8192);
        let norm = |y: f32| 1.0 - 2.0 * (y - r.y) / r.h;
        let base = norm(base_y);
        let mut j = 0;
        let cols: Vec<[f32; 2]> = (0..n)
            .map(|i| {
                let x = x0 + (i as f32 + 0.5) / n as f32 * r.w;
                while j + 2 < points.len() && points[j + 1].x <= x {
                    j += 1;
                }
                let (a, b) = (points[j], points[(j + 1).min(points.len() - 1)]);
                let t = ((x - a.x) / (b.x - a.x).max(1e-6)).clamp(0.0, 1.0);
                let v = norm(a.y + (b.y - a.y) * t);
                // Order matters: [base, curve], the shader sorts.
                [base, v]
            })
            .collect();
        self.columns(r, &cols, near, far, flag::AREA);
    }

    // --- images -------------------------------------------------------------

    /// Make a texture, initially transparent / zero. It can be drawn and
    /// updated in the same frame. Textures repeat, so a scrolling
    /// spectrogram can be a ring buffer drawn with shifted `uv`.
    pub fn create_texture(&mut self, w: u32, h: u32, kind: TextureKind) -> TextureId {
        let id = TextureId(self.next_texture);
        self.next_texture += 1;
        self.texture_ops.push(TextureOp::Create { id, w, h, kind });
        id
    }
    /// Replace a part of a texture; `data` is tightly packed rows.
    pub fn update_texture(&mut self, id: TextureId, at: [u32; 2], size: [u32; 2], data: Vec<u8>) {
        self.texture_ops
            .push(TextureOp::Update { id, at, size, data });
    }
    pub fn free_texture(&mut self, id: TextureId) {
        self.texture_ops.push(TextureOp::Free(id));
    }

    /// Draw a [`TextureKind::Rgba`] texture. `uv` is the part to show,
    /// `rect(0.0, 0.0, 1.0, 1.0)` being all of it.
    pub fn image(&mut self, id: TextureId, r: Rect, uv: Rect, radius: f32, tint: Color) {
        let mut i = self.image_inst(kind::IMAGE, r, uv, radius);
        i.col0 = pack(tint, self.state.opacity);
        let px = rect(i.a[0], i.a[1], i.a[2], i.a[3]);
        self.push_textured(px, i, Some(id), false);
    }

    /// Draw a [`TextureKind::Value`] texture through a colour ramp: value 0
    /// → `ramp[0]`, ½ → `ramp[1]`, 1 → `ramp[2]`.
    pub fn heatmap(&mut self, id: TextureId, r: Rect, uv: Rect, radius: f32, ramp: [Color; 3]) {
        let mut i = self.image_inst(kind::HEAT, r, uv, radius);
        let o = self.state.opacity;
        [i.col0, i.col1, i.col2] = ramp.map(|c| pack(c, o));
        let px = rect(i.a[0], i.a[1], i.a[2], i.a[3]);
        self.push_textured(px, i, Some(id), false);
    }

    fn image_inst(&self, kind: u32, r: Rect, uv: Rect, radius: f32) -> Inst {
        let px = self.snap_rect(self.state.xf.apply_rect(r));
        let mut i = self.inst(kind);
        i.a = [px.x, px.y, px.w, px.h];
        i.b = [uv.x, uv.y, uv.right(), uv.bottom()];
        i.c[0] = radius * self.state.xf.scale;
        i
    }

    /// A frosted plate: the blurred picture of everything below, tinted by
    /// `tint` (its alpha = how much). Use it for the ground of popups. All
    /// plates of a layer share one picture, taken at the first of them.
    pub fn frosted(&mut self, r: Rect, radius: f32, tint: Color, border: Color) {
        let k = self.state.xf.scale;
        let px = self.snap_rect(self.state.xf.apply_rect(r));
        let mut i = self.inst(kind::BACKDROP);
        i.a = [px.x, px.y, px.w, px.h];
        i.b = [radius * k; 4];
        i.c[0] = if border.a > 0.0 { 1.0 } else { 0.0 };
        i.c[1] = self.state.opacity;
        i.col0 = pack(tint, 1.0);
        i.col2 = pack(border, 1.0);
        self.push_textured(px, i, None, true);
    }

    /// The stage itself: film with a slow light-box vignette.
    pub fn film(&mut self, r: Rect) {
        let px = self.snap_rect(self.state.xf.apply_rect(r));
        let mut i = self.inst(kind::FILM);
        i.a = [px.x, px.y, px.w, px.h];
        i.col0 = pack(theme::FILM, self.state.opacity);
        self.push(px, i);
    }

    // --- text ---------------------------------------------------------------

    fn scaled(&self, style: &TextStyle) -> TextStyle {
        style.size(style.size * self.text_scale)
    }

    /// Width of a line of text in logical pixels.
    pub fn text_width(&mut self, s: &str, style: &TextStyle) -> f32 {
        let st = self.scaled(style);
        self.fonts.width(s, &st)
    }

    /// The x offset of every character, plus the end of the text.
    pub fn caret_positions(&mut self, s: &str, style: &TextStyle) -> Vec<f32> {
        let st = self.scaled(style);
        let mut xs = Vec::with_capacity(s.len() + 1);
        let end = self.fonts.layout(s, &st, |_, _, _, x| xs.push(x));
        xs.push(end);
        xs
    }

    /// Draw a line of text with its left end at `x` and its baseline at
    /// `baseline`. Returns the width.
    pub fn text(&mut self, x: f32, baseline: f32, s: &str, style: &TextStyle) -> f32 {
        let st = self.scaled(style);
        let k = self.state.xf.scale;
        let origin = self.state.xf.apply(vec2(x, baseline));
        let size_px = st.size * k;
        let clip = self.state.clip_px;
        let mut run = std::mem::take(&mut self.scratch_glyphs);
        run.clear();
        let width = self
            .fonts
            .layout(s, &st, |_, ch, font, x| run.push((ch, font, x)));
        let visible = origin.y - size_px * 1.2 < clip.bottom()
            && origin.y + size_px * 0.5 > clip.y
            && origin.x < clip.right()
            && origin.x + (width + st.size) * k > clip.x
            && size_px > 1.0;
        if visible {
            self.draw_run(&run, origin, size_px, k, &st);
        }
        self.scratch_glyphs = run;
        width
    }

    fn draw_run(
        &mut self,
        run: &[(char, u8, f32)],
        origin: Vec2,
        size_px: f32,
        k: f32,
        st: &TextStyle,
    ) {
        let exact = self.unzoomed() && size_px <= 160.0;
        let quarter = if exact {
            (size_px * 4.0).round()
        } else {
            // Zoomed: rasterise at a few sizes only and scale the rest.
            (2f32.powf((size_px.min(160.0).log2() * 8.0).round() / 8.0) * 4.0).round()
        };
        let ratio = if exact { 1.0 } else { size_px * 4.0 / quarter };
        let baseline = if exact { origin.y.round() } else { origin.y };
        let color = pack(st.color, self.state.opacity);
        for (ch, font, x) in run {
            let pen = origin.x + x * k;
            if pen > self.state.clip_px.right() + size_px {
                break;
            }
            let (pen, phase) = if exact {
                let q = (pen * PHASES as f32).round() / PHASES as f32;
                (q.floor(), ((q - q.floor()) * PHASES as f32) as u8)
            } else {
                (pen, 0)
            };
            let Some(g) = self.fonts.glyph(*font, *ch, quarter as u16, phase) else {
                continue;
            };
            let mut i = self.inst(kind::GLYPH);
            let px = rect(
                pen + g.left * ratio,
                baseline - g.top * ratio,
                g.w * ratio,
                g.h * ratio,
            );
            i.a = [px.x, px.y, px.w, px.h];
            let a = ATLAS as f32;
            i.b = [g.u / a, g.v / a, (g.u + g.w) / a, (g.v + g.h) / a];
            i.col0 = color;
            self.push(px, i);
        }
    }

    /// The baseline that centres capitals vertically in `r`.
    pub fn baseline_in(&self, r: Rect, style: &TextStyle) -> f32 {
        r.center().y + self.fonts.cap_height(style.face) * style.size * self.text_scale * 0.5
    }

    /// Text in a box: vertically centred, aligned, shortened with an
    /// ellipsis if it doesn't fit. Returns the width drawn.
    pub fn text_in(&mut self, r: Rect, align: Align, s: &str, style: &TextStyle) -> f32 {
        let w = self.text_width(s, style);
        // Forgive rounding, so a box measured for the text always fits it.
        if w > r.w + 0.5 {
            let short = self.ellipsize(s, style, r.w);
            let w = self.text_width(&short, style);
            return self.text_at(r, align, &short, style, w);
        }
        self.text_at(r, align, s, style, w)
    }

    fn text_at(&mut self, r: Rect, align: Align, s: &str, style: &TextStyle, w: f32) -> f32 {
        let x = match align {
            Align::Left => r.x,
            Align::Center => r.x + (r.w - w) * 0.5,
            Align::Right => r.right() - w,
        };
        let y = self.baseline_in(r, style);
        self.text(x, y, s, style)
    }

    /// `s`, cut and ended with "…" so that it fits `max_w`.
    pub fn ellipsize(&mut self, s: &str, style: &TextStyle, max_w: f32) -> String {
        if self.text_width(s, style) <= max_w {
            return s.to_string();
        }
        let dots = self.text_width("…", style);
        let st = self.scaled(style);
        let mut keep = 0;
        let mut at = 0;
        self.fonts.layout(s, &st, |_, _, _, x| {
            // `x` is where character `at` starts, so `at` characters fit.
            if x + dots <= max_w {
                keep = at;
            }
            at += 1;
        });
        let cut: String = s.chars().take(keep).collect();
        // "Theme, …" would look like a slip.
        format!("{}…", cut.trim_end_matches(|c: char| c.is_whitespace() || ",.;:–-".contains(c)))
    }

    /// As [`ellipsize`](Self::ellipsize), but nothing at all if that would
    /// leave too little to tell one name from another.
    pub fn shorten(&mut self, s: &str, style: &TextStyle, max_w: f32) -> Option<String> {
        let short = self.ellipsize(s, style, max_w);
        (short == s || short.chars().count() > 3).then_some(short)
    }

    /// Break text into lines of at most `max_w` (at spaces and newlines).
    pub fn wrap(&mut self, s: &str, style: &TextStyle, max_w: f32) -> Vec<String> {
        let mut lines = Vec::new();
        for para in s.split('\n') {
            let mut line = String::new();
            for word in para.split(' ') {
                let candidate = if line.is_empty() {
                    word.to_string()
                } else {
                    format!("{line} {word}")
                };
                if !line.is_empty() && self.text_width(&candidate, style) > max_w {
                    lines.push(std::mem::replace(&mut line, word.to_string()));
                } else {
                    line = candidate;
                }
            }
            lines.push(line);
        }
        lines
    }

    /// Wrapped text from the top of `r`; returns the height used.
    pub fn paragraph(&mut self, r: Rect, align: Align, s: &str, style: &TextStyle) -> f32 {
        let lines = self.wrap(s, style, r.w);
        let lh = self.line_height(style);
        for (i, l) in lines.iter().enumerate() {
            self.text_in(rect(r.x, r.y + lh * i as f32, r.w, lh), align, l, style);
        }
        lh * lines.len() as f32
    }

    /// Height [`Painter::paragraph`] would use at width `w`.
    pub fn paragraph_height(&mut self, w: f32, s: &str, style: &TextStyle) -> f32 {
        self.wrap(s, style, w).len() as f32 * self.line_height(style)
    }

    /// Comfortable distance between lines.
    pub fn line_height(&self, style: &TextStyle) -> f32 {
        (style.size * self.text_scale * 1.42).round()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_that_do_not_meet_show_nothing() {
        let mut p = Painter::new().expect("fonts");
        p.begin(vec2(100.0, 100.0), 1.0);
        p.with_clip(rect(0.0, 0.0, 20.0, 20.0), 0.0, |p| {
            p.with_clip(rect(50.0, 0.0, 10.0, 20.0), 0.0, |p| p.fill(rect(50.0, 0.0, 10.0, 20.0), 0.0, Color::WHITE));
        });
        assert!(p.layers.values().all(|l| l.insts.is_empty()));
    }
}
