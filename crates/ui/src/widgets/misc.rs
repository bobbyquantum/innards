//! Smaller things: rows, progress, empty states, hue picker, titles.

use std::hash::Hash;

use crate::color::oklch;
use crate::geom::{Rect, rect, vec2};
use crate::gfx::{Align, Icon, Painter};
use crate::theme::{self, Hue};
use crate::ui::{Cursor, Edit, IdSource, Response, Sense, Tip, Ui};
use crate::widgets::button::Button;

/// A row of a list or tree.
///
/// Use [`crate::widgets::list`] to lay rows out. To make it draggable, call
/// [`Ui::start_drag`] when `response.drag_started`; to rename it, draw a
/// [`crate::widgets::TextField`] over [`RowResponse::text`].
pub struct ListRow<'a> {
    id: IdSource,
    text: &'a str,
    detail: &'a str,
    icon: Option<Icon>,
    hue: Option<Hue>,
    depth: usize,
    expanded: Option<bool>,
    selected: bool,
}

pub struct RowResponse {
    pub response: Response,
    /// The arrow was clicked, or a row with an arrow was double-clicked.
    pub toggled: bool,
    /// Where the text is.
    pub text: Rect,
}

impl<'a> ListRow<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            id: IdSource::new((text, "row")),
            text,
            detail: "",
            icon: None,
            hue: None,
            depth: 0,
            expanded: None,
            selected: false,
        }
    }
    pub fn id(self, id: impl Hash) -> Self {
        Self {
            id: IdSource::new(id),
            ..self
        }
    }
    /// Small text at the right end.
    pub fn detail(self, detail: &'a str) -> Self {
        Self { detail, ..self }
    }
    pub fn icon(self, icon: Icon) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }
    /// Colours the icon.
    pub fn hue(self, hue: Hue) -> Self {
        Self {
            hue: Some(hue),
            ..self
        }
    }
    /// Indentation in a tree.
    pub fn depth(self, depth: usize) -> Self {
        Self { depth, ..self }
    }
    /// With an arrow that shows whether its children are visible.
    pub fn expanded(self, expanded: bool) -> Self {
        Self {
            expanded: Some(expanded),
            ..self
        }
    }
    pub fn selected(self, selected: bool) -> Self {
        Self { selected, ..self }
    }

    pub fn show(self, ui: &mut Ui, r: Rect) -> RowResponse {
        let id = self.id.resolve(ui);
        let response = ui.interact(id, r, Sense::CLICK | Sense::DRAG | Sense::TAB);
        ui.name(self.text, r);
        let on = ui.animate_bool(id.with("on"), self.selected);
        let hover = ui.animate_bool(id.with("hover"), response.hovered);
        let ground = theme::BONE.alpha(0.05 * hover + 0.08 * on);
        ui.p.fill(r.inset_xy(0.0, 0.5), theme::R_CONTROL, ground);
        let mark = rect(r.x, r.y + 6.0, 2.0, r.h - 12.0);
        ui.p.fill(mark, 1.0, theme::DYE.alpha(on));
        let mut x = r.inset_xy(8.0, 0.0);
        const INDENT: f32 = 14.0;
        for i in 0..self.depth {
            let guide = x.x + INDENT * i as f32 + 6.0;
            ui.p.vline(guide, r.y, r.bottom(), ui.p.hair(), theme::EDGE.alpha(0.8));
        }
        x.take_left(INDENT * self.depth as f32);
        let mut toggled = self.expanded.is_some() && response.double_clicked;
        let color = theme::BONE.alpha(0.8 + 0.2 * on.max(hover));
        if let Some(open) = self.expanded {
            let a = x.take_left(16.0);
            let arrow = ui.interact(id.with("arrow"), a, Sense::CLICK);
            let icon = if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            let c = if arrow.hovered {
                theme::BONE
            } else {
                theme::BONE_DIM
            };
            ui.p.icon(icon, vec2(a.x + 6.0, a.center().y), 10.0, c);
            toggled |= arrow.clicked;
        }
        if let Some(icon) = self.icon {
            let a = x.take_left(22.0);
            let c = self
                .hue
                .map_or(theme::BONE_DIM.mix(theme::BONE, on), |h| h.base);
            ui.p.icon(icon, vec2(a.x + 8.0, a.center().y), 15.0, c);
        }
        if !self.detail.is_empty() {
            let w = ui.p.text_in(x, Align::Right, self.detail, &theme::small());
            x.take_right(w + 10.0);
        }
        let st = theme::body().size(12.5).color(color);
        ui.p.text_in(x, Align::Left, self.text, &st);
        ui.focus_ring(&response, r.inset(2.5), theme::R_CONTROL);
        RowResponse {
            response,
            toggled,
            text: x,
        }
    }
}

/// How far something is, 0..1, or `None` for "working, no idea how long".
pub fn progress(ui: &mut Ui, r: Rect, done: Option<f32>, hue: Hue) {
    let y = r.center().y;
    let hair = ui.p.hair().max(0.75);
    ui.p.hline(r.x, r.right(), y, hair, theme::BONE_FAINT.alpha(0.7));
    let (a, b) = match done {
        Some(t) => (0.0, t.clamp(0.0, 1.0)),
        None => {
            // A pulse running along the wire.
            ui.request_redraw();
            let t = (ui.time() * 0.8).fract() as f32 * 1.3 - 0.3;
            (t.max(0.0), (t + 0.3).min(1.0))
        }
    };
    if b > a {
        let (a, b) = (vec2(r.x + r.w * a, y), vec2(r.x + r.w * b, y));
        let s = crate::Stroke::new(2.0, hue.base.alpha(0.5)).to(hue.bright);
        ui.p.with_glow(0.9, |p| p.line(a, b, s));
    }
}

/// Fills an empty view: one sentence that teaches and one button. Returns
/// true if the button was clicked.
pub fn empty_state(ui: &mut Ui, r: Rect, icon: Icon, sentence: &str, button: &str) -> bool {
    let c = r.center();
    let style = theme::body().color(theme::BONE_DIM);
    let w = 260.0f32.min(r.w - 32.0);
    let text_h = ui.p.paragraph_height(w, sentence, &style);
    let total = 44.0 + 14.0 + text_h + 16.0 + theme::H_CONTROL;
    let mut y = c.y - total * 0.5;
    let at = vec2(c.x, y + 20.0);
    // Registration marks, as around a picture still to be taken.
    let s = 24.0;
    for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let corner = at + vec2(dx * s, dy * s);
        let len = 6.0;
        let color = theme::BONE_FAINT;
        ui.p.line(corner, corner - vec2(dx * len, 0.0), (1.0, color));
        ui.p.line(corner, corner - vec2(0.0, dy * len), (1.0, color));
    }
    ui.p.icon_weight(icon, at, 28.0, 1.25, theme::BONE_DIM);
    y += 44.0 + 14.0;
    let text = rect(c.x - w * 0.5, y, w, text_h);
    ui.p.paragraph(text, Align::Center, sentence, &style);
    y += text_h + 16.0;
    let b = Button::new(button);
    let bw = b.width(ui, theme::H_CONTROL) + 8.0;
    b.show(ui, rect(c.x - bw * 0.5, y, bw, theme::H_CONTROL))
        .clicked
}

/// Choose a hue: twelve swatches and a continuous strip. Good size: 228×56.
pub struct HuePicker {
    id: IdSource,
}

impl HuePicker {
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: IdSource::new((id, "hue")),
        }
    }

    /// `hue` in turns, as in [`theme::hue`].
    pub fn show(self, ui: &mut Ui, r: Rect, hue: &mut f32) -> Response {
        let id = self.id.resolve(ui);
        let (top, strip) = r.split_y(0.6, 8.0);
        let strip = strip.centered(strip.w, 12.0f32.min(strip.h));
        let mut out = ui.interact(id, strip, Sense::DRAG_NOW | Sense::CLICK);
        let before = *hue;
        // The names go round the wheel here, not in the order of tracks.
        let mut order: Vec<usize> = (0..12).collect();
        order.sort_by(|a, b| theme::TRACK_HUES[*a].total_cmp(&theme::TRACK_HUES[*b]));
        for (k, i) in order.into_iter().enumerate() {
            let cell = top.col(k, 12, 0.0);
            let h = theme::track_hue(i);
            let resp = ui.interact(id.with(i), cell, Sense::CLICK | Sense::TAB);
            let chosen = (h.h - *hue).abs() < 1e-3;
            let t = ui.animate_bool(id.with((i, "hover")), resp.hovered || chosen);
            let c = cell.center();
            let radius = 5.5 + 1.5 * t;
            ui.p.with_glow(0.6 * t, |p| p.circle(c, radius, h.base));
            if chosen {
                ui.p.ring(c, 9.5, 1.0, theme::BONE);
            }
            ui.tooltip(&resp, || Tip::new(theme::TRACK_HUE_NAMES[i]));
            if resp.hovered {
                ui.set_cursor(Cursor::Pointer);
            }
            if (resp.clicked || ui.activated(&resp)) && !chosen {
                *hue = h.h;
                out.edit = Edit::ONCE;
            }
        }
        if out.held {
            *hue = ((out.pointer.x - strip.x) / strip.w).clamp(0.0, 0.9999);
            out.edit = Edit {
                began: out.pressed,
                changed: *hue != before,
                ended: false,
            };
        }
        out.edit.ended |= out.released;
        let n = 48;
        ui.p.with_clip(strip, theme::R_CONTROL, |p| {
            for i in 0..n {
                let c = |i: usize| oklch(0.8, 0.13, i as f32 / n as f32);
                let cell = strip.col(i, n, 0.0);
                p.with_snap(false, |p| {
                    p.fill(
                        cell.inset_xy(-0.5, 0.0),
                        0.0,
                        crate::Paint::horizontal(c(i), c(i + 1)),
                    );
                });
            }
        });
        let x = strip.x + strip.w * *hue;
        let thumb = Rect::from_center(vec2(x, strip.center().y), 5.0, strip.h + 6.0);
        ui.p.plate(thumb, 2.5, theme::hue(*hue).base, 1.5, theme::BONE);
        if out.hovered || out.held {
            ui.set_cursor(Cursor::ResizeX);
        }
        out
    }
}

/// An engraved title with a hairline to the right end of `r`.
pub fn section(p: &mut Painter, r: Rect, title: &str) {
    let w = p.text_in(r, Align::Left, title, &theme::engraved());
    let y = r.center().y;
    p.hline(r.x + w + 10.0, r.right(), y, p.hair(), theme::EDGE);
}

/// The usual ground of a panel: thin dark film with a hairline edge.
pub fn panel(p: &mut Painter, r: Rect) {
    let hair = p.hair();
    p.plate(
        r,
        theme::R_PLATE,
        theme::PLATE.alpha(0.72),
        hair,
        theme::EDGE,
    );
}
