//! Scroll areas, splitters, zoomable canvases and axes.

use std::hash::Hash;

use crate::geom::{Rect, Transform, Vec2, rect, vec2};
use crate::theme;
use crate::ui::{Cursor, IdSource, MouseButton, Response, Sense, Spring, Ui};

/// A clipped area with content taller (or wider) than itself.
///
/// ```no_run
/// # use innards_ui::*;
/// # use innards_ui::widgets::*;
/// # fn demo(ui: &mut Ui, r: Rect, lines: &[String]) {
/// ScrollArea::new("lines").show(ui, r, |ui, content| {
///     let visible = ui.p.clip_bounds();
///     for (i, l) in lines.iter().enumerate() {
///         let row = rect(content.x, content.y + 20.0 * i as f32, content.w, 20.0);
///         if row.intersects(visible) {
///             ui.p.text_in(row, Align::Left, l, &theme::body());
///         }
///     }
///     vec2(content.w, 20.0 * lines.len() as f32) // the size of the content
/// });
/// # }
/// ```
///
/// For long lists of equal rows [`list`] does this for you.
pub struct ScrollArea {
    id: IdSource,
    horizontal: bool,
    vertical: bool,
    stick_to_end: bool,
    bars: bool,
    to: Option<Rect>,
}

#[derive(Clone, Copy, Default)]
struct Scroll {
    offset: Vec2,
    target: Vec2,
    content: Vec2,
    active_until: f64,
}

impl ScrollArea {
    /// Scrolls vertically.
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: IdSource::new((id, "scroll")),
            horizontal: false,
            vertical: true,
            stick_to_end: false,
            bars: true,
            to: None,
        }
    }
    pub fn horizontal(self) -> Self {
        Self {
            horizontal: true,
            vertical: false,
            ..self
        }
    }
    pub fn both(self) -> Self {
        Self {
            horizontal: true,
            vertical: true,
            ..self
        }
    }
    /// Follow growing content while scrolled to the end: logs.
    pub fn stick_to_end(self) -> Self {
        Self {
            stick_to_end: true,
            ..self
        }
    }
    /// Without scrollbars: a line of small things.
    pub fn bare(self) -> Self {
        Self {
            bars: false,
            ..self
        }
    }
    /// Bring this part (relative to the content's origin) into view.
    pub fn scroll_to(self, part: Option<Rect>) -> Self {
        Self { to: part, ..self }
    }

    /// `f` gets the content's rectangle: scrolled, as large as the view. It
    /// returns the content's real size.
    pub fn show(self, ui: &mut Ui, r: Rect, f: impl FnOnce(&mut Ui, Rect) -> Vec2) -> Response {
        let id = self.id.resolve(ui);
        let sense = match (self.horizontal, self.vertical) {
            (true, false) => Sense::SIDEWAYS,
            (false, true) => Sense::UPRIGHT,
            _ => Sense::SCROLL,
        };
        let resp = ui.interact(id, r, sense);
        let mut s = *ui.state::<Scroll>(id);
        let axis = vec2(self.horizontal as u8 as f32, self.vertical as u8 as f32);
        let limit = |s: &Scroll| {
            let l = s.content - r.size();
            vec2(l.x.max(0.0) * axis.x, l.y.max(0.0) * axis.y)
        };
        let mut max = limit(&s);
        let at_end = s.target.y >= max.y - 1.0;
        let mut d = ui.scroll_on(id);
        if !self.vertical && d.x == 0.0 && !ui.is_touch() {
            // A plain wheel scrolls horizontal strips too.
            d.x = d.y;
        }
        if d != Vec2::ZERO {
            s.target -= vec2(d.x * axis.x, d.y * axis.y);
            s.active_until = ui.time() + 0.8;
        }
        if let Some(part) = self.to {
            let into = |t: f32, a: f32, b: f32, size: f32| t.max(b - size).min(a);
            s.target.x = into(s.target.x, part.x, part.right(), r.w);
            s.target.y = into(s.target.y, part.y, part.bottom(), r.h);
            // In the first frame the size of the content isn't known yet, but
            // it reaches at least to this part.
            max.x = max.x.max((part.right() - r.w) * axis.x);
            max.y = max.y.max((part.bottom() - r.h) * axis.y);
        }
        s.target = vec2(s.target.x.clamp(0.0, max.x), s.target.y.clamp(0.0, max.y));
        if ui.scroll_is_precise() && d != Vec2::ZERO {
            // The trackpad is smooth already.
            s.offset = s.target;
            ui.set_animation(id.with("x"), s.offset.x);
            ui.set_animation(id.with("y"), s.offset.y);
        }
        s.offset.x = ui.animate(id.with("x"), s.target.x);
        s.offset.y = ui.animate(id.with("y"), s.target.y);
        // Whole pixels keep text sharp.
        let k = ui.p.scale();
        let snap = |v: f32| (v * k).round() / k;
        let content = rect(r.x - snap(s.offset.x), r.y - snap(s.offset.y), r.w, r.h);
        s.content = ui.clip(r, 0.0, |ui| ui.scope("content", |ui| f(ui, content)));
        let max = limit(&s);
        if self.stick_to_end && at_end && max.y > s.target.y {
            s.target.y = max.y;
            ui.request_redraw();
        }
        if self.bars && self.vertical && max.y > 0.0 {
            bar(ui, &resp, r, &mut s, false);
        }
        if self.bars && self.horizontal && max.x > 0.0 {
            bar(ui, &resp, r, &mut s, true);
        }
        *ui.state::<Scroll>(id) = s;
        resp
    }
}

/// A slim scrollbar over the content, visible while useful.
fn bar(ui: &mut Ui, area: &Response, r: Rect, s: &mut Scroll, horizontal: bool) {
    let id = area.id.with(("bar", horizontal));
    let (view, content, offset) = if horizontal {
        (r.w, s.content.x, s.offset.x)
    } else {
        (r.h, s.content.y, s.offset.y)
    };
    let track = view - 4.0;
    let len = (track * view / content).max(24.0).min(track);
    let at = 2.0 + (track - len) * (offset / (content - view)).clamp(0.0, 1.0);
    let zone = if horizontal {
        rect(r.x + at, r.bottom() - 11.0, len, 11.0)
    } else {
        rect(r.right() - 11.0, r.y + at, 11.0, len)
    };
    // Fingers move the content itself.
    let resp = ui.interact(id, zone, if ui.is_touch() { Sense::HOVER } else { Sense::DRAG_NOW });
    if resp.dragging {
        let k = (content - view) / (track - len).max(1.0);
        if horizontal {
            s.target.x = (s.target.x + resp.drag.x * k).clamp(0.0, content - view);
            s.offset.x = s.target.x;
            ui.set_animation(area.id.with("x"), s.offset.x);
        } else {
            s.target.y = (s.target.y + resp.drag.y * k).clamp(0.0, content - view);
            s.offset.y = s.target.y;
            ui.set_animation(area.id.with("y"), s.offset.y);
        }
        ui.request_redraw();
    }
    let now = ui.time();
    let recent = now < s.active_until;
    if recent {
        ui.request_redraw_after((s.active_until - now) as f32 + 0.01);
    }
    let busy = (resp.hovered || resp.held) && !ui.is_touch();
    let show = ui.animate_bool(id.with("show"), recent || busy);
    let fat = ui.animate_bool(id.with("fat"), busy);
    // Always a trace of it, so that one sees there is more.
    let c = theme::BONE.alpha(0.10 + 0.22 * show + 0.15 * fat);
    let w = 2.5 + 2.5 * fat;
    let body = if horizontal {
        rect(zone.x, r.bottom() - 2.5 - w, len, w)
    } else {
        rect(r.right() - 2.5 - w, zone.y, w, len)
    };
    ui.p.with_snap(false, |p| p.fill(body, w * 0.5, c));
}

/// A scrolling list of `n` rows of equal height; `f` is called only for the
/// visible ones. For fingers they are made higher.
pub fn list(
    ui: &mut Ui,
    area: ScrollArea,
    r: Rect,
    n: usize,
    row_h: f32,
    mut f: impl FnMut(&mut Ui, usize, Rect),
) -> Response {
    let (asked, row_h) = (row_h, ui.row_height(row_h));
    let k = row_h / asked;
    let area = ScrollArea { to: area.to.map(|t| Rect { y: t.y * k, h: t.h * k, ..t }), ..area };
    area.show(ui, r, |ui, c| {
        let vis = ui.p.clip_bounds();
        let first = ((vis.y - c.y) / row_h).floor().max(0.0) as usize;
        let last = ((vis.bottom() - c.y) / row_h).ceil().max(0.0) as usize;
        for i in first..last.min(n) {
            let row = rect(c.x, c.y + row_h * i as f32, c.w, row_h);
            ui.scope(i, |ui| f(ui, i, row));
        }
        vec2(c.w, row_h * n as f32)
    })
}

/// A draggable divider. `r` is the thin gap between two panels; dragging
/// changes `size`, the extent of the panel before it (or after it, if
/// `after`).
pub fn splitter(
    ui: &mut Ui,
    id: impl Hash,
    r: Rect,
    size: &mut f32,
    limits: std::ops::RangeInclusive<f32>,
    after: bool,
) -> Response {
    let id = ui.id((id, "splitter"));
    let vertical = r.h > r.w;
    let grab = if vertical {
        r.inset_xy(-3.0, 0.0)
    } else {
        r.inset_xy(0.0, -3.0)
    };
    let mut resp = ui.interact(id, grab, Sense::DRAG_NOW);
    let start = ui.state::<f32>(id);
    if resp.pressed {
        *start = *size;
    }
    if resp.dragging {
        let d = if vertical {
            resp.drag_total.x
        } else {
            resp.drag_total.y
        };
        let new = (*start + if after { -d } else { d }).clamp(*limits.start(), *limits.end());
        resp.edit.changed = new != *size;
        *size = new;
    }
    if resp.hovered || resp.held {
        ui.set_cursor(if vertical {
            Cursor::ResizeX
        } else {
            Cursor::ResizeY
        });
    }
    let hair = ui.p.hair();
    let c = ui.hover_mix(&resp, theme::EDGE, theme::BONE_DIM);
    let mid = r.center();
    if vertical {
        ui.p.vline(mid.x, r.y, r.bottom(), hair, c);
    } else {
        ui.p.hline(r.x, r.right(), mid.y, hair, c);
    }
    resp
}

/// The view of a zoomable plane: patch graphs, schematics. Keep it in your
/// state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    /// World point in the middle of the view.
    pub center: Vec2,
    /// Screen pixels per world unit.
    pub zoom: f32,
    pub min_zoom: f32,
    pub max_zoom: f32,
    fitted: bool,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            center: Vec2::ZERO,
            zoom: 1.0,
            min_zoom: 0.1,
            max_zoom: 8.0,
            fitted: false,
        }
    }
}

impl Canvas {
    /// World → local transform for a view shown in `r`.
    pub fn transform(&self, r: Rect) -> Transform {
        Transform {
            offset: r.center() - self.center * self.zoom,
            scale: self.zoom,
        }
    }
    pub fn to_world(&self, r: Rect, p: Vec2) -> Vec2 {
        self.transform(r).invert().apply(p)
    }
    /// Zoom by `k` keeping the world point under `p` in place.
    pub fn zoom_at(&mut self, r: Rect, p: Vec2, k: f32) {
        let fixed = self.to_world(r, p);
        self.zoom = (self.zoom * k).clamp(self.min_zoom, self.max_zoom);
        self.center = fixed - (p - r.center()) / self.zoom;
    }
    /// Show all of `world`, at most at 1:1 (or `max`).
    pub fn fit(&mut self, r: Rect, world: Rect, margin: f32, max: f32) {
        let k =
            ((r.w - 2.0 * margin) / world.w.max(1.0)).min((r.h - 2.0 * margin) / world.h.max(1.0));
        self.zoom = k.clamp(self.min_zoom, self.max_zoom.min(max));
        self.center = world.center();
        self.fitted = true;
    }
    /// [`Canvas::fit`] the first time only.
    pub fn fit_once(&mut self, r: Rect, world: Rect, margin: f32) {
        if !self.fitted {
            self.fit(r, world, margin, 1.0);
        }
    }

    /// Handle panning (scroll, middle drag) and zooming (pinch,
    /// ⌘-scroll), then run `f` in world coordinates, clipped to `r`. The
    /// response is that of the background: use its drag for a marquee.
    ///
    /// ```no_run
    /// # use innards_ui::*;
    /// # use innards_ui::widgets::*;
    /// # fn demo(ui: &mut Ui, r: Rect, canvas: &mut Canvas, node: &mut Rect) {
    /// let bg = canvas.show(ui, "patch", r, |ui, _bg| {
    ///     let n = ui.interact(ui.id("node"), *node, Sense::CLICK | Sense::DRAG);
    ///     *node = node.translate(n.drag); // already in world units
    ///     ui.p.fill(*node, theme::R_PLATE, theme::PLATE);
    /// });
    /// # }
    /// ```
    pub fn show(
        &mut self,
        ui: &mut Ui,
        id: impl Hash,
        r: Rect,
        f: impl FnOnce(&mut Ui, &Response),
    ) -> Response {
        let id = ui.id((id, "canvas"));
        let resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG | Sense::SCROLL);
        let scroll = ui.scroll_on(id);
        let pinch = ui.pinch_on(id);
        let at = ui.scroll_point(r);
        if pinch != 1.0 {
            self.zoom_at(r, at, pinch);
        }
        if ui.mods().cmd && scroll.y != 0.0 {
            self.zoom_at(r, at, (scroll.y * 0.006).exp());
        } else {
            self.center -= scroll / self.zoom;
        }
        self.center -= ui.middle_drag(id) / self.zoom;
        if ui.is_dragging_with(id, MouseButton::Middle) {
            ui.set_cursor(Cursor::Grabbing);
        }
        let t = self.transform(r);
        ui.clip(r, 0.0, |ui| {
            ui.transform(t, |ui| ui.scope(id, |ui| f(ui, &resp)))
        });
        resp
    }
}

/// One zoomable dimension: the time axis of an arrangement, the pitch axis
/// of a piano roll. Units are yours (beats, seconds, keys).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    /// The unit value at the start of the view.
    pub start: f64,
    /// Pixels per unit.
    pub scale: f64,
    pub min_scale: f64,
    pub max_scale: f64,
}

impl Axis {
    pub fn new(scale: f64, min_scale: f64, max_scale: f64) -> Self {
        Self {
            start: 0.0,
            scale,
            min_scale,
            max_scale,
        }
    }
    /// Unit → pixels from the view's start.
    pub fn px(&self, v: f64) -> f32 {
        ((v - self.start) * self.scale) as f32
    }
    /// Pixels from the view's start → unit.
    pub fn at(&self, px: f32) -> f64 {
        self.start + px as f64 / self.scale
    }
    /// Zoom by `k`, keeping what is `px` pixels from the start in place.
    pub fn zoom_at(&mut self, px: f32, k: f32) {
        let fixed = self.at(px);
        self.scale = (self.scale * k as f64).clamp(self.min_scale, self.max_scale);
        self.start = fixed - px as f64 / self.scale;
    }
    pub fn scroll(&mut self, px: f32) {
        self.start -= px as f64 / self.scale;
    }
    /// Keep the view of `view_px` pixels within `lo..hi` units.
    pub fn limit(&mut self, view_px: f32, lo: f64, hi: f64) {
        let last = (hi - view_px as f64 / self.scale).max(lo);
        self.start = self.start.clamp(lo, last);
    }
    pub fn fit(&mut self, view_px: f32, lo: f64, hi: f64) {
        self.scale = (view_px as f64 / (hi - lo).max(1e-9)).clamp(self.min_scale, self.max_scale);
        self.start = lo;
    }
    /// Move towards `target` smoothly (e.g. to show a selection). Returns
    /// the view to draw with; pan and zoom `target` itself.
    pub fn smoothed(&self, ui: &mut Ui, id: impl Hash) -> Axis {
        let id = ui.id((id, "axis"));
        let start = ui.animate_with(
            id.with("start"),
            self.start as f32,
            self.start as f32,
            Spring::NORMAL,
        );
        let log = self.scale.ln() as f32;
        let scale = ui.animate_with(id.with("scale"), log, log, Spring::NORMAL);
        let settled = start == self.start as f32 && scale == log;
        if settled {
            return *self;
        }
        Axis {
            start: start as f64,
            scale: (scale as f64).exp(),
            ..*self
        }
    }
    /// A grid step from `steps` (ascending) that is at least `min_px` wide.
    pub fn grid(&self, steps: &[f64], min_px: f64) -> f64 {
        let fits = |s: &&f64| **s * self.scale >= min_px;
        let last = steps.last().copied().unwrap_or(1.0);
        steps.iter().find(fits).copied().unwrap_or(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let r = rect(100.0, 50.0, 800.0, 600.0);
        let mut c = Canvas {
            center: vec2(30.0, -20.0),
            zoom: 0.7,
            ..Default::default()
        };
        let p = vec2(250.0, 480.0);
        let w = c.to_world(r, p);
        c.zoom_at(r, p, 1.9);
        assert!(c.to_world(r, p).distance(w) < 1e-3);
        let mut a = Axis::new(20.0, 1.0, 1000.0);
        a.start = 12.0;
        let v = a.at(333.0);
        a.zoom_at(333.0, 2.5);
        assert!((a.at(333.0) - v).abs() < 1e-9 && a.scale == 50.0);
    }

    #[test]
    fn fit_shows_everything() {
        let r = rect(0.0, 0.0, 400.0, 400.0);
        let world = rect(-500.0, 100.0, 2000.0, 300.0);
        let mut c = Canvas::default();
        c.fit(r, world, 20.0, 1.0);
        let s = c.transform(r).apply_rect(world);
        assert!(s.x >= 19.9 && s.right() <= 380.1);
    }
}
