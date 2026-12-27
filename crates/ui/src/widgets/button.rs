//! Buttons, toggles, segmented controls, tabs, chips, switches.

use std::hash::Hash;

use crate::color::Color;
use crate::geom::{Rect, rect, vec2};
use crate::gfx::{Align, Icon, TextStyle};
use crate::theme::{self, Hue};
use crate::ui::{Cursor, Edit, IdSource, Response, Sense, Tip, Ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Normal,
    Primary,
    Ghost,
}

/// A button with a text, an icon, or both.
///
/// ```no_run
/// # use innards_ui::*;
/// # use innards_ui::widgets::*;
/// # fn demo(ui: &mut Ui, r: Rect, looping: &mut bool) {
/// if Button::new("Render").primary().show(ui, r).clicked { /* … */ }
/// if Button::icon(Icon::Loop).on(*looping).tip("Loop", "Repeat the marked range").show(ui, r).clicked {
///     *looping = !*looping;
/// }
/// # }
/// ```
///
/// The id comes from the text (or icon): use [`Button::id`] when there are
/// several alike in one scope.
pub struct Button<'a> {
    id: IdSource,
    text: &'a str,
    icon: Option<Icon>,
    look: Look,
    on: Option<bool>,
    solid: bool,
    hue: Hue,
    enabled: bool,
    align: Align,
    menu_arrow: bool,
    tip: Option<(&'a str, &'a str, &'a str)>,
    name: Option<&'a str>,
}

impl<'a> Button<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            id: IdSource::new(text),
            text,
            icon: None,
            look: Look::Normal,
            on: None,
            solid: false,
            hue: theme::NEUTRAL,
            enabled: true,
            align: Align::Center,
            menu_arrow: false,
            tip: None,
            name: None,
        }
    }
    /// What it is called if its text is on other buttons, too.
    pub fn named(self, name: &'a str) -> Self {
        Self { name: Some(name), ..self }
    }
    /// Only an icon, without a frame. Give it a [`Button::tip`].
    pub fn icon(icon: Icon) -> Self {
        Self {
            id: IdSource::new(icon),
            icon: Some(icon),
            look: Look::Ghost,
            ..Self::new("")
        }
    }
    pub fn id(self, id: impl Hash) -> Self {
        Self {
            id: IdSource::new(id),
            ..self
        }
    }
    pub fn with_icon(self, icon: Icon) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }
    /// The one thing to do here: bone white, like light through film.
    pub fn primary(self) -> Self {
        Self {
            look: Look::Primary,
            ..self
        }
    }
    /// No frame until hovered.
    pub fn ghost(self) -> Self {
        Self {
            look: Look::Ghost,
            ..self
        }
    }
    /// With a hairline frame (the default for text).
    pub fn framed(self) -> Self {
        Self {
            look: Look::Normal,
            ..self
        }
    }
    /// Make it a toggle that is on or off. It doesn't switch by itself.
    pub fn on(self, on: bool) -> Self {
        Self {
            on: Some(on),
            ..self
        }
    }
    /// Colour when on.
    pub fn hue(self, hue: Hue) -> Self {
        Self { hue, ..self }
    }
    /// When on, fill it completely: for mute, solo, arm.
    pub fn solid(self) -> Self {
        Self {
            solid: true,
            ..self
        }
    }
    pub fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }
    pub fn align(self, align: Align) -> Self {
        Self { align, ..self }
    }
    /// Show a small arrow: opens a menu.
    pub fn menu_arrow(self) -> Self {
        Self {
            menu_arrow: true,
            ..self
        }
    }
    pub fn tip(self, title: &'a str, text: &'a str) -> Self {
        Self {
            tip: Some((title, text, "")),
            ..self
        }
    }
    /// A tooltip that also shows the shortcut (`"cmd+l"`).
    pub fn tip_key(self, title: &'a str, text: &'a str, shortcut: &'a str) -> Self {
        Self {
            tip: Some((title, text, shortcut)),
            ..self
        }
    }

    fn style(&self, h: f32) -> TextStyle {
        // One or two letters are engraved like on a mixer.
        if self.text.chars().count() <= 2 && self.solid {
            return theme::number().size(theme::T_SMALL);
        }
        let size = if h < 25.0 {
            theme::T_SMALL
        } else {
            theme::T_BODY - 0.5
        };
        theme::strong().size(size)
    }

    /// The width that fits the content at height `h`.
    pub fn width(&self, ui: &mut Ui, h: f32) -> f32 {
        let text = if self.text.is_empty() {
            0.0
        } else {
            ui.p.text_width(self.text, &self.style(h))
        };
        let icon = if self.icon.is_some() {
            icon_size(h)
        } else {
            0.0
        };
        let gap = if text > 0.0 && icon > 0.0 { 7.0 } else { 0.0 };
        let arrow = if self.menu_arrow { 16.0 } else { 0.0 };
        let pad = if text > 0.0 { 24.0 } else { 12.0 };
        (text + icon + gap + arrow + pad).ceil()
    }

    pub fn show(self, ui: &mut Ui, r: Rect) -> Response {
        let enabled = self.enabled;
        ui.disabled(!enabled, |ui| self.show_enabled(ui, r))
    }

    fn show_enabled(self, ui: &mut Ui, r: Rect) -> Response {
        let id = self.id.resolve(ui);
        let mut resp = ui.interact(id, r, Sense::CLICK | Sense::TAB);
        if ui.activated(&resp) {
            resp.clicked = true;
        }
        let name = match (self.tip, self.text) {
            (Some((t, ..)), "") => t,
            (_, t) => t,
        };
        ui.name(self.name.unwrap_or(name), r);
        if resp.hovered {
            ui.set_cursor(Cursor::Pointer);
        }
        if let Some((title, text, key)) = self.tip {
            ui.tooltip(&resp, || {
                let tip = Tip::new(title).text(text);
                if key.is_empty() {
                    tip
                } else {
                    tip.shortcut(key)
                }
            });
        }
        let lit = ui.animate_bool(id.with("on"), self.on == Some(true));
        let hover = ui.animate_bool(id.with("hover"), resp.hovered);
        let down = resp.held && resp.hovered;
        let content = self.ground(ui, r, lit, hover, down);
        self.content(ui, r, content, lit);
        ui.focus_ring(&resp, r, theme::R_CONTROL);
        resp
    }

    /// Draws the surface; returns the colour of text and icon.
    fn ground(&self, ui: &mut Ui, r: Rect, lit: f32, hover: f32, down: bool) -> Color {
        let hair = ui.p.hair();
        let press = if down { 0.6 } else { 1.0 };
        match self.look {
            Look::Primary => {
                let c = theme::BONE
                    .mix(Color::WHITE, hover)
                    .alpha(if down { 0.8 } else { 1.0 });
                ui.p.lit_fill(r, theme::R_CONTROL, c, 0.35 * hover);
                return theme::FILM;
            }
            Look::Normal => {
                let fill = theme::PLATE_HI.alpha((0.55 + 0.45 * hover) * press);
                let edge = theme::EDGE.mix(theme::BONE_FAINT, hover);
                let edge = edge.mix(self.hue.dim, lit);
                ui.p.plate(r, theme::R_CONTROL, fill, hair, edge);
            }
            Look::Ghost => {
                let c = theme::BONE.alpha(0.07 * hover * press);
                ui.p.fill(r, theme::R_CONTROL, c);
            }
        }
        if lit > 0.0 && self.solid {
            let c = self.hue.base.alpha(lit);
            ui.p.lit_fill(r, theme::R_CONTROL, c, 0.8 * lit);
        } else if lit > 0.0 {
            let c = self.hue.base.alpha(0.13 * lit);
            ui.p.fill(r, theme::R_CONTROL, c);
        }
        let rest = theme::BONE_DIM.mix(theme::BONE, hover.max(0.0));
        let rest = if self.look == Look::Normal && self.on.is_none() {
            theme::BONE
        } else {
            rest
        };
        rest.mix(
            if self.solid {
                self.hue.ink
            } else {
                self.hue.base
            },
            lit,
        )
    }

    fn content(&self, ui: &mut Ui, r: Rect, color: Color, lit: f32) {
        let style = self.style(r.h).color(color);
        let glow = if self.solid { 0.0 } else { 0.35 * lit };
        let size = icon_size(r.h);
        let mut inner = r;
        if self.menu_arrow {
            let a = inner.take_right(18.0);
            let at = a.center() - vec2(2.0, 0.0);
            ui.p.icon(Icon::ChevronDown, at, 11.0, color.alpha(0.7));
        }
        ui.p.with_glow(glow, |p| {
            let tw = if self.text.is_empty() {
                0.0
            } else {
                p.text_width(self.text, &style)
            };
            let gap = if tw > 0.0 && self.icon.is_some() {
                7.0
            } else {
                0.0
            };
            let iw = if self.icon.is_some() { size } else { 0.0 };
            let total = (tw + gap + iw).min(inner.w);
            let mut x = match self.align {
                Align::Left => inner.x + 10.0,
                Align::Center => inner.x + (inner.w - total) * 0.5,
                Align::Right => inner.right() - 10.0 - total,
            };
            if let Some(icon) = self.icon {
                p.icon(icon, vec2(x + iw * 0.5, inner.center().y), size, color);
                x += iw + gap;
            }
            if tw > 0.0 {
                let room = inner.right()
                    - x
                    - if self.align == Align::Center {
                        0.0
                    } else {
                        6.0
                    };
                p.text_in(
                    rect(x, inner.y, room, inner.h),
                    Align::Left,
                    self.text,
                    &style,
                );
            }
        });
    }
}

fn icon_size(h: f32) -> f32 {
    if h < 25.0 {
        14.0
    } else if h < 34.0 {
        16.0
    } else {
        20.0
    }
}

/// What a segment, tab or menu row shows.
#[derive(Clone, Copy, Debug)]
pub enum Label<'a> {
    Text(&'a str),
    /// An icon with its name for the tooltip.
    Icon(Icon, &'a str),
}

impl<'a> From<&'a str> for Label<'a> {
    fn from(s: &'a str) -> Self {
        Self::Text(s)
    }
}
impl<'a> From<(Icon, &'a str)> for Label<'a> {
    fn from((i, s): (Icon, &'a str)) -> Self {
        Self::Icon(i, s)
    }
}

/// A row of exclusive choices with a sliding plate.
///
/// ```no_run
/// # use innards_ui::*;
/// # use innards_ui::widgets::*;
/// # fn demo(ui: &mut Ui, r: Rect, mode: &mut usize) {
/// Segmented::new("filter mode").show(ui, r, mode, &["Low", "Band", "High"]);
/// Segmented::new("tool").show(ui, r, mode, &[(Icon::Pointer, "Select"), (Icon::Pencil, "Draw")]);
/// # }
/// ```
pub struct Segmented {
    id: IdSource,
    hue: Option<Hue>,
}

impl Segmented {
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: IdSource::new(id),
            hue: None,
        }
    }
    /// Colour of the chosen one; bone if not given.
    pub fn hue(self, hue: Hue) -> Self {
        Self {
            hue: Some(hue),
            ..self
        }
    }

    pub fn show<'a, L>(self, ui: &mut Ui, r: Rect, chosen: &mut usize, items: &[L]) -> Response
    where
        L: Into<Label<'a>> + Copy,
    {
        let id = self.id.resolve(ui);
        let mut out = ui.interact(id, r, Sense::HOVER);
        let hair = ui.p.hair();
        ui.p.plate(
            r,
            theme::R_CONTROL,
            theme::FILM.alpha(0.55),
            hair,
            theme::EDGE,
        );
        let n = items.len();
        let inner = r.inset(2.0);
        let at = ui.animate(id.with("at"), *chosen as f32);
        let w = inner.w / n.max(1) as f32;
        let thumb = rect(inner.x + at * w, inner.y, w, inner.h);
        let (fill, on) = match self.hue {
            Some(h) => (h.base.alpha(0.18), h.base),
            None => (theme::BONE.alpha(0.13), theme::BONE),
        };
        ui.p.with_snap(false, |p| p.fill(thumb, 2.0, fill));
        for (i, item) in items.iter().enumerate() {
            let cell = rect(inner.x + w * i as f32, inner.y, w, inner.h);
            let resp = ui.interact(id.with(i), cell, Sense::CLICK | Sense::TAB);
            let near = (1.0 - (at - i as f32).abs()).clamp(0.0, 1.0);
            let rest = ui.hover_mix(&resp, theme::BONE_DIM, theme::BONE);
            let c = rest.mix(on, near);
            match (*item).into() {
                Label::Text(s) => {
                    let st = theme::strong().size(theme::T_SMALL).color(c);
                    ui.p.text_in(cell.inset_xy(3.0, 0.0), Align::Center, s, &st);
                    ui.name(s, cell);
                }
                Label::Icon(icon, name) => {
                    ui.p.icon(icon, cell.center(), 15.0, c);
                    ui.tooltip(&resp, || Tip::new(name));
                    ui.name(name, cell);
                }
            }
            if resp.hovered && i != *chosen {
                ui.set_cursor(Cursor::Pointer);
            }
            if (resp.clicked || ui.activated(&resp)) && i != *chosen {
                *chosen = i;
                out.edit = Edit::ONCE;
                ui.request_redraw();
            }
            ui.focus_ring(&resp, cell, 2.0);
        }
        out
    }
}

/// Text tabs with a sliding underline.
pub struct Tabs {
    id: IdSource,
}

impl Tabs {
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: IdSource::new(id),
        }
    }

    pub fn show(self, ui: &mut Ui, r: Rect, chosen: &mut usize, items: &[&str]) -> Response {
        const GAP: f32 = 22.0;
        let id = self.id.resolve(ui);
        let mut out = ui.interact(id, r, Sense::HOVER);
        let hair = ui.p.hair();
        ui.p.fill(rect(r.x, r.bottom() - hair, r.w, hair), 0.0, theme::EDGE);
        let style = theme::strong();
        let mut x = r.x;
        let mut mark = Rect::ZERO;
        for (i, item) in items.iter().enumerate() {
            let w = ui.p.text_width(item, &style);
            let cell = rect(x - GAP * 0.5, r.y, w + GAP, r.h);
            let resp = ui.interact(id.with(i), cell, Sense::CLICK | Sense::TAB);
            ui.name(item, cell);
            let rest = ui.hover_mix(&resp, theme::BONE_DIM, theme::BONE);
            let on = ui.animate_bool(id.with((i, "on")), i == *chosen);
            let st = style.color(rest.mix(theme::BONE, on));
            ui.p.text_in(rect(x, r.y, w + 1.0, r.h), Align::Left, item, &st);
            if i == *chosen {
                mark = rect(x, r.bottom() - 2.0, w, 2.0);
            }
            if resp.hovered {
                ui.set_cursor(Cursor::Pointer);
            }
            if (resp.clicked || ui.activated(&resp)) && i != *chosen {
                *chosen = i;
                out.edit = Edit::ONCE;
                ui.request_redraw();
            }
            ui.focus_ring(&resp, cell.inset_xy(4.0, 4.0), 2.0);
            x += w + GAP;
        }
        mark.x = ui.animate(id.with("x"), mark.x);
        mark.w = ui.animate(id.with("w"), mark.w);
        ui.p.with_snap(false, |p| p.fill(mark, 1.0, theme::DYE));
        out
    }
}

/// A small label: a tag, a filter that can be switched, or something chosen
/// that can be removed.
pub struct Chip<'a> {
    id: IdSource,
    text: &'a str,
    selected: bool,
    hue: Hue,
    removable: bool,
}

/// Height of a [`Chip`].
pub const CHIP_H: f32 = 22.0;

pub struct ChipResponse {
    pub response: Response,
    /// The little cross was clicked.
    pub removed: bool,
}

impl<'a> Chip<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            id: IdSource::new((text, "chip")),
            text,
            selected: false,
            hue: theme::NEUTRAL,
            removable: false,
        }
    }
    pub fn id(self, id: impl Hash) -> Self {
        Self {
            id: IdSource::new(id),
            ..self
        }
    }
    pub fn selected(self, selected: bool) -> Self {
        Self { selected, ..self }
    }
    pub fn hue(self, hue: Hue) -> Self {
        Self { hue, ..self }
    }
    pub fn removable(self) -> Self {
        Self {
            removable: true,
            ..self
        }
    }
    pub fn width(&self, ui: &mut Ui) -> f32 {
        let cross = if self.removable { 16.0 } else { 0.0 };
        (ui.p.text_width(self.text, &theme::small()) + 18.0 + cross).ceil()
    }

    pub fn show(self, ui: &mut Ui, r: Rect) -> ChipResponse {
        let id = self.id.resolve(ui);
        let response = ui.interact(id, r, Sense::CLICK | Sense::TAB);
        ui.name(self.text, r);
        let on = ui.animate_bool(id.with("on"), self.selected);
        let hover = ui.animate_bool(id.with("hover"), response.hovered);
        let hair = ui.p.hair();
        let edge = theme::EDGE
            .mix(theme::BONE_FAINT, hover)
            .mix(self.hue.base, on * 0.7);
        let fill = self.hue.base.alpha(0.05 * hover + 0.14 * on);
        ui.p.plate(r, r.h * 0.5, fill, hair, edge);
        let color = theme::BONE_DIM
            .mix(theme::BONE, hover)
            .mix(self.hue.base, on);
        let mut inner = r.inset_xy(9.0, 0.0);
        let mut removed = false;
        if self.removable {
            let mut cross = inner.take_right(14.0);
            cross.w += 9.0;
            let x = ui.interact(id.with("remove"), cross, Sense::CLICK);
            let c = if x.hovered {
                theme::BONE
            } else {
                theme::BONE_DIM
            };
            ui.p.icon(Icon::Close, vec2(cross.x + 9.0, r.center().y), 10.0, c);
            removed = x.clicked;
        }
        let align = if self.removable {
            Align::Left
        } else {
            Align::Center
        };
        ui.p.text_in(inner, align, self.text, &theme::small().color(color));
        if response.hovered {
            ui.set_cursor(Cursor::Pointer);
        }
        ui.focus_ring(&response, r, r.h * 0.5);
        ChipResponse { response, removed }
    }
}

/// An on/off switch with its label to the right.
pub struct Switch<'a> {
    label: &'a str,
    hue: Hue,
    tip: &'a str,
}

impl<'a> Switch<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            hue: theme::NEUTRAL,
            tip: "",
        }
    }
    pub fn hue(self, hue: Hue) -> Self {
        Self { hue, ..self }
    }
    pub fn tip(self, tip: &'a str) -> Self {
        Self { tip, ..self }
    }

    pub fn show(self, ui: &mut Ui, r: Rect, on: &mut bool) -> Response {
        let id = ui.id((self.label, "switch"));
        let mut resp = ui.interact(id, r, Sense::CLICK | Sense::TAB);
        ui.name(self.label, r);
        if resp.hovered {
            ui.set_cursor(Cursor::Pointer);
        }
        if resp.clicked || ui.activated(&resp) {
            *on = !*on;
            resp.edit = Edit::ONCE;
        }
        if !self.tip.is_empty() {
            let state = if *on { "On" } else { "Off" };
            ui.tooltip(&resp, || Tip::new(self.label).value(state).text(self.tip));
        }
        let t = ui.animate_bool(id.with("on"), *on);
        let body = rect(r.x, r.center().y - 7.0, 26.0, 14.0);
        let edge = ui.hover_mix(&resp, theme::BONE_FAINT, theme::BONE_DIM);
        let hair = ui.p.hair();
        let fill = theme::FILM.alpha(0.6).mix(self.hue.base.alpha(0.2), t);
        ui.p.plate(body, 7.0, fill, hair, edge.mix(self.hue.dim, t));
        let at = vec2(body.x + 7.0 + 12.0 * t, body.center().y);
        let dot = theme::BONE_DIM.mix(self.hue.bright, t);
        ui.p.with_glow(0.6 * t, |p| p.circle(at, 3.5 + 0.5 * t, dot));
        let text = rect(body.right() + 9.0, r.y, r.right() - body.right() - 9.0, r.h);
        let style = theme::body()
            .size(12.5)
            .color(theme::BONE_DIM.mix(theme::BONE, t));
        ui.p.text_in(text, Align::Left, &super::sentence(self.label), &style);
        ui.focus_ring(&resp, body, 7.0);
        resp
    }
}
