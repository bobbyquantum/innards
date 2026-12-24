//! Popups: things that float above the window until dismissed.

use crate::geom::{Rect, Vec2, lerp, rect, vec2};
use crate::gfx::layer;
use crate::theme;
use crate::ui::{Id, Sense, Spring, Ui};

/// Where a popover opens relative to its anchor. It flips to the other side
/// when there is no room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    Below,
    Above,
    Right,
    Left,
    /// Over the anchor's top left corner (context menus: at the pointer).
    At,
}

#[derive(Clone, Copy)]
struct Open {
    id: Id,
    /// Window coordinates.
    anchor: Rect,
    bounds: Rect,
    touched: bool,
    fresh: bool,
    modal: bool,
}

/// Open popups, outermost first.
#[derive(Default)]
pub(super) struct Popups {
    stack: Vec<Open>,
    /// Closed by the current mouse press, so that the click on its button
    /// doesn't open it again.
    just_closed: Option<Id>,
}

fn layer_of(depth: usize, modal: bool) -> i32 {
    let base = if modal { layer::MODAL } else { layer::POPUP };
    base + 2 * depth as i32 + 1
}

impl Popups {
    pub fn begin(&mut self) {
        for o in &mut self.stack {
            o.touched = false;
        }
    }
    /// Popups whose owner wasn't shown this frame are closed.
    pub fn end(&mut self) {
        if let Some(i) = self.stack.iter().position(|o| !o.touched && !o.fresh) {
            self.stack.truncate(i);
        }
        for o in &mut self.stack {
            o.fresh = false;
        }
    }
    pub fn top_layer(&self) -> Option<i32> {
        let i = self.stack.len().checked_sub(1)?;
        Some(layer_of(i, self.stack[i].modal))
    }
    pub fn pop(&mut self) -> bool {
        self.stack.pop().is_some()
    }
    /// A mouse press closes the popups above the one it hits.
    pub fn press_outside(&mut self, p: Vec2) {
        self.just_closed = None;
        let keep = self
            .stack
            .iter()
            .rposition(|o| o.modal || o.bounds.contains(p))
            .map_or(0, |i| i + 1);
        if keep < self.stack.len() {
            self.just_closed = Some(self.stack[keep].id);
            self.stack.truncate(keep);
        }
    }
}

impl Ui {
    /// Open the popup `id` next to `anchor` (local coordinates). Then call
    /// [`Ui::popover`] every frame to draw it.
    pub fn open_popup(&mut self, id: Id, anchor: Rect) {
        self.open(id, anchor, false);
    }
    /// A dialog is open; another one would take its place.
    pub fn modal_open(&self) -> bool {
        self.popups.stack.iter().any(|o| o.modal)
    }
    pub(crate) fn open_modal(&mut self, id: Id) {
        self.open(id, Rect::ZERO, true);
    }
    fn open(&mut self, id: Id, anchor: Rect, modal: bool) {
        if self.is_open(id) {
            return;
        }
        // Popups opened from within a popup stay above it.
        let level = self.p.current_layer();
        let stack = &mut self.popups.stack;
        let keep = (0..stack.len())
            .rev()
            .find(|i| layer_of(*i, stack[*i].modal) <= level)
            .map_or(0, |i| i + 1);
        stack.truncate(keep);
        stack.push(Open {
            id,
            anchor: self.p.to_window().apply_rect(anchor),
            bounds: Rect::ZERO,
            touched: false,
            fresh: true,
            modal,
        });
        self.clear_animation(id.with("open"));
        self.request_redraw();
    }
    /// For buttons: open it, or close it if it is open.
    pub fn toggle_popup(&mut self, id: Id, anchor: Rect) {
        if self.is_open(id) {
            self.close_popup(id);
        } else if self.popups.just_closed.take() != Some(id) {
            self.open_popup(id, anchor);
        }
    }
    pub fn is_open(&self, id: Id) -> bool {
        self.popups.stack.iter().any(|o| o.id == id)
    }
    pub fn any_popup_open(&self) -> bool {
        !self.popups.stack.is_empty()
    }
    /// Close a popup and those opened from it.
    pub fn close_popup(&mut self, id: Id) {
        if let Some(i) = self.popups.stack.iter().position(|o| o.id == id) {
            self.popups.stack.truncate(i);
            self.request_redraw();
        }
    }
    pub fn close_all_popups(&mut self) {
        self.popups.stack.clear();
        self.request_redraw();
    }

    /// Show the popup `id` if it is open: a frosted plate of `size`, with `f`
    /// drawing into its padded inside. A press outside or Esc closes it.
    pub fn popover<R>(
        &mut self,
        id: Id,
        size: Vec2,
        placement: Placement,
        f: impl FnOnce(&mut Ui, Rect) -> R,
    ) -> Option<R> {
        self.popup(id, size, placement, |ui, r| f(ui, r.inset(12.0)))
    }

    /// Like [`Ui::popover`] without padding.
    pub fn popup<R>(
        &mut self,
        id: Id,
        size: Vec2,
        placement: Placement,
        f: impl FnOnce(&mut Ui, Rect) -> R,
    ) -> Option<R> {
        let depth = self.popups.stack.iter().position(|o| o.id == id)?;
        let anchor = self.popups.stack[depth].anchor;
        let room = self.window().inset(MARGIN);
        let size = vec2(size.x.min(room.w), size.y.min(room.h));
        let (r, from) = place(anchor, size, placement, self.window());
        self.popups.stack[depth].bounds = r;
        self.popups.stack[depth].touched = true;
        let t = self.animate_with(id.with("open"), 0.0, 1.0, Spring::NORMAL * 1.4);
        let shown = r.translate(from * (6.0 * (1.0 - t)));
        let z = layer_of(depth, false);
        Some(self.overlay(z, |ui| {
            if depth == 0 {
                // Swallows the press that dismisses.
                ui.overlay(z - 1, |ui| {
                    let all = ui.window();
                    ui.interact(id.with("outside"), all, Sense::BLOCK | Sense::SCROLL);
                });
            }
            ui.interact(id.with("inside"), r, Sense::BLOCK);
            ui.p.mul_opacity(t);
            popup_plate(ui, shown);
            f(ui, shown)
        }))
    }

    /// Shared frame of modal dialogs: dims the window and shows a plate in
    /// its middle.
    pub(crate) fn modal_plate<R>(
        &mut self,
        id: Id,
        size: Vec2,
        from_top: Option<f32>,
        f: impl FnOnce(&mut Ui, Rect) -> R,
    ) -> Option<R> {
        let depth = self.popups.stack.iter().position(|o| o.id == id)?;
        let w = self.window();
        let margin = if w.w < 500.0 || w.h < 480.0 { 2.0 * MARGIN } else { 32.0 };
        let size = vec2(size.x.min(w.w - margin), size.y.min(w.h - margin));
        let mut r = w.centered(size.x, size.y);
        if let Some(y) = from_top {
            r.y = y.min(w.h - size.y - margin * 0.5).max(margin * 0.5);
        }
        self.popups.stack[depth].bounds = r;
        self.popups.stack[depth].touched = true;
        let t = self.animate_with(id.with("open"), 0.0, 1.0, Spring::NORMAL);
        let r = rect(r.x, r.y + lerp(10.0, 0.0, t), r.w, r.h);
        Some(self.overlay(layer_of(depth, true), |ui| {
            let id = id.with("outside");
            // Not the second half of a double-click that opened it.
            let settled = from_top.is_some() || t > 0.5;
            if ui.interact(id, w, Sense::BLOCK | Sense::CLICK).clicked && settled {
                ui.popups.stack.truncate(depth);
            }
            ui.interact(id.with("inside"), r, Sense::BLOCK | Sense::SCROLL);
            ui.p.mul_opacity(t);
            ui.p.fill(w, 0.0, theme::FILM.alpha(0.55));
            popup_plate(ui, r);
            f(ui, r)
        }))
    }
}

/// The ground of everything that floats.
pub(crate) fn popup_plate(ui: &mut Ui, r: Rect) {
    ui.p.frosted(
        r,
        theme::R_PLATE,
        theme::PLATE.mix(theme::PLATE_HI, 0.45).alpha(0.86),
        theme::BONE_FAINT.alpha(0.55),
    );
}

/// Between popups and the edge of the window.
const MARGIN: f32 = 8.0;

/// Position in the window and the direction it comes from.
fn place(anchor: Rect, size: Vec2, placement: Placement, window: Rect) -> (Rect, Vec2) {
    const GAP: f32 = 6.0;
    let area = window.inset(MARGIN);
    let below = anchor.bottom() + GAP;
    let above = anchor.y - GAP - size.y;
    let right = anchor.right() + GAP;
    let left = anchor.x - GAP - size.x;
    let fits_y = |y: f32| y >= area.y && y + size.y <= area.bottom();
    let fits_x = |x: f32| x >= area.x && x + size.x <= area.right();
    let (x, y, from) = match placement {
        Placement::Below if !fits_y(below) && fits_y(above) => (anchor.x, above, vec2(0.0, 1.0)),
        Placement::Below => (anchor.x, below, vec2(0.0, -1.0)),
        Placement::Above if !fits_y(above) && fits_y(below) => (anchor.x, below, vec2(0.0, -1.0)),
        Placement::Above => (anchor.x, above, vec2(0.0, 1.0)),
        Placement::Right if !fits_x(right) && fits_x(left) => (left, anchor.y, vec2(1.0, 0.0)),
        Placement::Right => (right, anchor.y, vec2(-1.0, 0.0)),
        Placement::Left if !fits_x(left) && fits_x(right) => (right, anchor.y, vec2(-1.0, 0.0)),
        Placement::Left => (left, anchor.y, vec2(1.0, 0.0)),
        Placement::At => (anchor.x, anchor.y, vec2(0.0, -1.0)),
    };
    let keep = |v: f32, lo: f32, hi: f32| v.min(hi).max(lo);
    let r = rect(
        keep(x, area.x, area.right() - size.x).round(),
        keep(y, area.y, area.bottom() - size.y).round(),
        size.x,
        size.y,
    );
    (r, from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popups_stay_in_the_window() {
        let w = rect(0.0, 0.0, 400.0, 300.0);
        let size = vec2(120.0, 100.0);
        let (r, _) = place(rect(10.0, 10.0, 50.0, 20.0), size, Placement::Below, w);
        assert_eq!((r.x, r.y), (10.0, 36.0));
        // No room below: flips. Too far right: moves in.
        let (r, _) = place(rect(380.0, 270.0, 20.0, 20.0), size, Placement::Below, w);
        assert_eq!((r.right(), r.bottom()), (392.0, 264.0));
        let (r, _) = place(rect(380.0, 290.0, 0.0, 0.0), size, Placement::At, w);
        assert_eq!((r.right(), r.bottom()), (392.0, 292.0));
    }
}
