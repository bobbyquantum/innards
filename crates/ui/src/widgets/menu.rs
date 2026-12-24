//! Menus, context menus, dropdowns, modal dialogs.

use std::hash::Hash;

use crate::geom::{Rect, Vec2, rect, vec2};
use crate::gfx::{Align, Icon};
use crate::theme::{self, Hue};
use super::Button;
use crate::ui::{Cursor, Edit, Id, IdSource, Key, Placement, Response, Sense, Shortcut, Ui};

const ROW: f32 = 26.0;
const PAD: f32 = 5.0;
const SEPARATOR: f32 = 9.0;
const HEADING: f32 = 22.0;
/// Between a menu that is higher than the window and its edges.
const AIR: f32 = 16.0;

/// Builds the rows of a menu; see [`Ui::menu`].
pub struct Menu<'u> {
    ui: &'u mut Ui,
    id: Id,
    /// Next row.
    at: Rect,
    /// Measured for the next frame.
    size: Vec2,
    rows: usize,
    picked: bool,
    /// Pick the keyboard-selected row.
    enter: bool,
}

#[derive(Default)]
struct MenuState {
    size: Vec2,
    /// MenuRow under the pointer or chosen with the arrow keys.
    current: Option<usize>,
    /// Which rows can be chosen, from the last frame.
    choices: Vec<usize>,
}

/// Details of a menu row; [`Menu::item`] and friends cover the usual ones.
#[derive(Clone, Copy, Debug, Default)]
pub struct MenuRow<'a> {
    pub text: &'a str,
    /// In the notation of [`Shortcut::parse`]. Only shown: declare the
    /// command itself with [`Ui::command`].
    pub shortcut: &'a str,
    pub icon: Option<Icon>,
    pub checked: Option<bool>,
    pub disabled: bool,
    /// A coloured dot.
    pub hue: Option<Hue>,
}

impl Menu<'_> {
    /// Returns true when it was picked; the menu then closes.
    pub fn item(&mut self, text: &str) -> bool {
        self.row(MenuRow {
            text,
            ..Default::default()
        })
    }
    pub fn item_with(&mut self, icon: Icon, text: &str, shortcut: &str) -> bool {
        self.row(MenuRow {
            text,
            shortcut,
            icon: Some(icon),
            ..Default::default()
        })
    }
    pub fn check(&mut self, text: &str, checked: bool) -> bool {
        self.row(MenuRow {
            text,
            checked: Some(checked),
            ..Default::default()
        })
    }
    pub fn row(&mut self, row: MenuRow) -> bool {
        let (resp, chosen) = self.draw_row(&row, false);
        let hit = !row.disabled && (resp.clicked || (chosen && self.enter));
        self.picked |= hit;
        hit
    }
    pub fn separator(&mut self) {
        let r = self.at.take_top(SEPARATOR);
        let hair = self.ui.p.hair();
        self.ui
            .p
            .hline(r.x + 8.0, r.right() - 8.0, r.center().y, hair, theme::EDGE);
        self.size.y += SEPARATOR;
    }
    pub fn heading(&mut self, text: &str) {
        let r = self.at.take_top(HEADING);
        let r = rect(r.x + 9.0, r.y + 5.0, r.w - 18.0, r.h - 5.0);
        let st = theme::engraved();
        self.ui.p.text_in(r, Align::Left, text, &st);
        self.size.y += HEADING;
        let w = self.ui.p.text_width(text, &st) + 18.0;
        self.size.x = self.size.x.max(w);
    }
    /// Be at least this wide, edges included.
    pub fn min_width(&mut self, w: f32) {
        self.size.x = self.size.x.max(w - 2.0 * PAD);
    }
    /// A row that opens another menu beside it.
    pub fn submenu(&mut self, text: &str, f: impl FnOnce(&mut Menu)) {
        let row = MenuRow {
            text,
            ..Default::default()
        };
        let index = self.rows;
        let (resp, chosen) = self.draw_row(&row, true);
        let id = self.id.with(("submenu", index));
        let open = self.ui.is_open(id);
        let right = chosen && self.ui.key_pressed(Key::Right);
        // A finger on it may only be scrolling.
        let pointed = if self.ui.is_touch() { resp.clicked } else { resp.hovered };
        if (pointed || right) && !open {
            // Opening one closes its siblings.
            self.ui.open_popup(id, resp.rect.inset(-PAD));
        }
        let current = self.ui.state::<MenuState>(self.id).current;
        if open && current.is_some_and(|c| c != index) {
            self.ui.close_popup(id);
        }
        if self.ui.menu_popup(id, Placement::Right, f) {
            self.picked = true;
        }
    }

    fn draw_row(&mut self, row: &MenuRow, submenu: bool) -> (Response, bool) {
        let index = self.rows;
        self.rows += 1;
        let ui = &mut *self.ui;
        let height = ui.row_height(ROW);
        let r = self.at.take_top(height);
        let resp = ui.interact(self.id.with(index), r, Sense::CLICK);
        ui.name(row.text, r);
        let state = ui.state::<MenuState>(self.id);
        if resp.hovered {
            state.current = Some(index);
        }
        let chosen = state.current == Some(index) && !row.disabled;
        if !row.disabled {
            // Rebuilt every frame, see `menu_popup`.
            state.choices.push(index);
        }
        if chosen {
            ui.p.fill(r, theme::R_CONTROL, theme::BONE.alpha(0.11));
        }
        let color = match (row.disabled, chosen) {
            (true, _) => theme::BONE_FAINT,
            (_, true) => theme::BONE,
            _ => theme::BONE.alpha(0.88),
        };
        let mut x = r.inset_xy(9.0, 0.0);
        let lead = x.take_left(22.0);
        let mark = vec2(lead.x + 7.0, lead.center().y);
        match (row.icon, row.checked, row.hue) {
            (_, Some(true), _) => ui.p.icon(Icon::Check, mark, 14.0, theme::DYE),
            (Some(i), ..) => ui.p.icon(i, mark, 15.0, color.alpha(0.8)),
            (_, _, Some(h)) => ui.p.circle(mark, 4.0, h.base),
            _ => {}
        }
        let st = theme::body().size(12.5).color(color);
        let keys = Shortcut::parse(row.shortcut).map(|s| s.to_string());
        let keys = keys.filter(|_| !ui.is_touch()).unwrap_or_default();
        let kst = theme::small().color(theme::BONE_DIM.alpha(if row.disabled { 0.5 } else { 1.0 }));
        let kw = ui.p.text_width(&keys, &kst);
        ui.p.text_in(x, Align::Right, &keys, &kst);
        if submenu {
            let at = vec2(x.right() - 4.0, x.center().y);
            ui.p.icon(Icon::ChevronRight, at, 11.0, theme::BONE_DIM);
        }
        ui.p.text_in(x, Align::Left, row.text, &st);
        let w = 18.0 + 22.0 + ui.p.text_width(row.text, &st) + 28.0 + kw;
        self.size.x = self.size.x.max(w);
        self.size.y += height;
        (resp, chosen)
    }
}

impl Ui {
    /// The menu `id`, if open: `f` declares its rows.
    ///
    /// ```no_run
    /// # use innards_ui::*;
    /// # use innards_ui::widgets::*;
    /// # fn demo(ui: &mut Ui, r: Rect) {
    /// let b = Button::new("Add").menu_arrow().show(ui, r);
    /// if b.clicked {
    ///     ui.toggle_popup(b.id, r);
    /// }
    /// ui.menu(b.id, |m| {
    ///     if m.item_with(Icon::Synth, "Instrument", "cmd+t") { /* … */ }
    ///     m.submenu("Effect", |m| {
    ///         if m.item("Delay") { /* … */ }
    ///     });
    /// });
    /// # }
    /// ```
    pub fn menu(&mut self, id: Id, f: impl FnOnce(&mut Menu)) {
        self.menu_popup(id, Placement::Below, f);
    }

    /// A menu at the pointer for a right-click on `resp`.
    pub fn context_menu(&mut self, resp: &Response, f: impl FnOnce(&mut Menu)) {
        let id = resp.id.with("context");
        if resp.secondary_clicked {
            self.close_all_popups();
            self.open_popup(id, rect(resp.pointer.x, resp.pointer.y, 0.0, 0.0));
        }
        self.menu_popup(id, Placement::At, f);
    }

    /// Returns true if something was picked (and closes everything).
    fn menu_popup(&mut self, id: Id, placement: Placement, f: impl FnOnce(&mut Menu)) -> bool {
        if !self.is_open(id) {
            // Forget the choice, keep the size.
            if self.state::<MenuState>(id).current.is_some() {
                self.state::<MenuState>(id).current = None;
            }
            return false;
        }
        let known = self.state::<MenuState>(id).size;
        let size = if known == Vec2::ZERO {
            vec2(160.0, 40.0)
        } else {
            vec2(known.x, known.y.min(self.window().h - AIR))
        };
        let high = known.y > size.y;
        let mut f = Some(f);
        let picked = self.popup(id, size, placement, |ui, r| {
            let enter = ui.key_pressed(Key::Enter);
            ui.menu_keys(id);
            if known == Vec2::ZERO {
                // First time: only measure.
                ui.p.mul_opacity(0.0);
            }
            let inner = r.inset(PAD);
            let mut rows = |ui: &mut Ui, at: Rect| {
                let at = rect(at.x, at.y, at.w, 1e6);
                let mut m = Menu { ui, id, at, size: Vec2::ZERO, rows: 0, picked: false, enter };
                if let Some(f) = f.take() {
                    f(&mut m);
                }
                (m.size, m.picked)
            };
            let (measured, picked) = if high {
                let mut out = (Vec2::ZERO, false);
                super::ScrollArea::new((id, "rows")).show(ui, inner, |ui, at| {
                    out = rows(ui, at);
                    out.0
                });
                out
            } else {
                rows(ui, inner)
            };
            let measured = vec2(measured.x.max(140.0).ceil(), measured.y) + vec2(PAD, PAD) * 2.0;
            if ui.state::<MenuState>(id).size != measured {
                ui.state::<MenuState>(id).size = measured;
                ui.request_redraw();
            }
            picked
        });
        let picked = picked.unwrap_or(false);
        if picked {
            self.close_all_popups();
        }
        picked
    }

    /// Arrow keys move the choice.
    fn menu_keys(&mut self, id: Id) {
        let down = self.key_pressed(Key::Down);
        let up = self.key_pressed(Key::Up);
        if self.key_pressed(Key::Left) {
            // Back to the parent menu, if any.
            self.close_popup(id);
        }
        let s = self.state::<MenuState>(id);
        let choices = std::mem::take(&mut s.choices);
        if choices.is_empty() || !(down || up) {
            return;
        }
        let at = s.current.and_then(|c| choices.iter().position(|x| *x == c));
        let n = choices.len();
        let next = match (at, down) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        s.current = Some(choices[next]);
    }

    /// A dialog in the middle of the window that blocks everything else
    /// while `open`. Esc, the cross in its corner and a click beside it set
    /// `open` to false, so closing must always be harmless. `f` draws into
    /// the inside, below the title. If Enter does the main thing there, ask
    /// for it after all buttons: it may belong to the one with the focus.
    ///
    /// Use it rarely: prefer doing things at once with undo.
    pub fn modal<R>(
        &mut self,
        title: &str,
        size: Vec2,
        open: &mut bool,
        f: impl FnOnce(&mut Ui, Rect) -> R,
    ) -> Option<R> {
        let id = Id::new((title, "modal"));
        let was = self.state::<bool>(id);
        let known = std::mem::replace(was, *open);
        if !*open {
            if known {
                self.close_popup(id);
            }
            return None;
        }
        if !known {
            self.open_modal(id);
        }
        // Phones have less to give away, and narrow texts take more lines.
        let small = self.window().w < size.x + 32.0 || self.window().h < size.y + 32.0;
        let edge = if small { 16.0 } else { 24.0 };
        let need = size.y - 48.0 - 34.0 + if self.window().w < size.x { 34.0 } else { 0.0 };
        let size = if small { vec2(size.x, need + 34.0 + 2.0 * edge) } else { size };
        let out = self.modal_plate(id, size, None, |ui, r| {
            // Enter on the cross is meant for it, not for what the dialog
            // does with Enter.
            let cross_id = IdSource::new((title, "close dialog")).resolve(ui);
            let left = ui.has_focus(cross_id) && ui.key_pressed(Key::Enter);
            if left {
                ui.consume_key(Key::Enter);
            }
            let mut inner = r.inset(edge);
            let head = inner.take_top(20.0);
            ui.p.text_in(head, Align::Left, title, &theme::title());
            inner.take_top(14.0);
            // What doesn't fit scrolls.
            let out = ui.scope(title, |ui| {
                if !small || need <= inner.h + 0.5 {
                    return f(ui, inner);
                }
                let mut out = None;
                crate::widgets::ScrollArea::new("dialog").show(ui, inner, |ui, content| {
                    out = Some(f(ui, Rect { h: need, ..content }));
                    vec2(content.w, need)
                });
                out.expect("the area shows its content")
            });
            let cross = rect(r.right() - 44.0, head.center().y - 15.0, 30.0, 30.0);
            let b = Button::icon(Icon::Close).id((title, "close dialog")).ghost();
            (out, b.tip_key("Close", "", "esc").show(ui, cross).clicked || left)
        });
        let closed = out.as_ref().is_some_and(|(_, closed)| *closed);
        let out = out.map(|(out, _)| out);
        if closed {
            // The next frame, which sees it closed, puts it away.
            *open = false;
            self.request_redraw();
        } else if out.is_none() {
            *open = false;
            *self.state::<bool>(id) = false;
        }
        out
    }
}

/// Choose one of several texts from a menu.
pub struct Dropdown<'a> {
    id: IdSource,
    icon: Option<Icon>,
    hue: Option<Hue>,
    name: &'a str,
}

impl<'a> Dropdown<'a> {
    pub fn new(name: &'a str) -> Self {
        Self {
            id: IdSource::new((name, "dropdown")),
            icon: None,
            hue: None,
            name,
        }
    }
    pub fn id(self, id: impl Hash) -> Self {
        Self {
            id: IdSource::new(id),
            ..self
        }
    }
    pub fn icon(self, icon: Icon) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }
    pub fn hue(self, hue: Hue) -> Self {
        Self {
            hue: Some(hue),
            ..self
        }
    }

    pub fn show(self, ui: &mut Ui, r: Rect, chosen: &mut usize, items: &[&str]) -> Response {
        let id = self.id.resolve(ui);
        let mut resp = ui.interact(id, r, Sense::CLICK | Sense::TAB);
        ui.name(self.name, r);
        if resp.hovered {
            ui.set_cursor(Cursor::Pointer);
        }
        if resp.clicked || ui.activated(&resp) {
            ui.toggle_popup(id, r);
        }
        let open = ui.is_open(id);
        let hover = ui.animate_bool(id.with("hover"), resp.hovered || open);
        let hair = ui.p.hair();
        let edge = theme::EDGE.mix(theme::BONE_FAINT, hover);
        let fill = theme::PLATE_HI.alpha(0.55 + 0.45 * hover);
        ui.p.plate(r, theme::R_CONTROL, fill, hair, edge);
        let mut inner = r.inset_xy(9.0, 0.0);
        if let Some(i) = self.icon {
            let c = self.hue.map_or(theme::BONE_DIM, |h| h.base);
            let at = inner.take_left(16.0).center();
            ui.p.icon(i, at, 15.0, c);
            inner.take_left(6.0);
        }
        let arrow = inner.take_right(12.0).center();
        let c = theme::BONE_DIM.mix(theme::BONE, hover);
        ui.p.icon(Icon::ChevronDown, arrow, 11.0, c);
        inner.take_right(4.0);
        let text = items.get(*chosen).copied().unwrap_or("—");
        let st = theme::strong().size(if r.h < 25.0 { theme::T_SMALL } else { 12.5 });
        ui.p.text_in(inner, Align::Left, text, &st);
        ui.focus_ring(&resp, r, theme::R_CONTROL);
        let mut pick = None;
        let width = r.w * ui.p.to_window().scale;
        ui.menu(id, |m| {
            m.min_width(width);
            for (i, item) in items.iter().enumerate() {
                if m.check(item, i == *chosen) {
                    pick = Some(i);
                }
            }
        });
        if let Some(i) = pick
            && i != *chosen
        {
            *chosen = i;
            resp.edit = Edit::ONCE;
        }
        resp
    }
}
