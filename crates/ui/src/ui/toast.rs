//! Short messages that go away by themselves.

use crate::geom::{Rect, rect, vec2};
use crate::gfx::{Align, Icon, layer};
use crate::theme;
use crate::ui::{Cursor, Id, Sense, Spring, Ui};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastKind {
    #[default]
    Info,
    Ok,
    Warning,
    Error,
}

/// A message for [`Ui::toast`].
#[derive(Clone, Debug)]
pub struct Toast {
    text: String,
    kind: ToastKind,
    action: Option<(String, Id)>,
    seconds: f64,
}

impl Toast {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: ToastKind::Info,
            action: None,
            seconds: 3.5,
        }
    }
    pub fn kind(self, kind: ToastKind) -> Self {
        // Problems need more time to read.
        let long = matches!(kind, ToastKind::Warning | ToastKind::Error);
        Self {
            kind,
            seconds: if long { 7.0 } else { self.seconds },
            ..self
        }
    }
    /// A button that runs a command declared with [`Ui::command`], e.g.
    /// `.action("Undo", "Edit", "Undo")` for category "Edit", name "Undo".
    pub fn action(self, label: impl Into<String>, category: &str, command: &str) -> Self {
        let id = Id::new(("command", category, command));
        Self {
            action: Some((label.into(), id)),
            ..self
        }
    }
}

struct Live {
    toast: Toast,
    key: u64,
    until: f64,
}

#[derive(Default)]
pub(super) struct Toasts {
    live: Vec<Live>,
    next: u64,
}

impl Ui {
    /// Show a message at the bottom of the window for a few seconds.
    pub fn toast(&mut self, toast: Toast) {
        let until = self.time() + toast.seconds;
        // The same message again just stays longer.
        if let Some(l) = self
            .toasts
            .live
            .iter_mut()
            .find(|l| l.toast.text == toast.text)
        {
            l.until = until;
            return;
        }
        let key = self.toasts.next;
        self.toasts.next += 1;
        self.toasts.live.push(Live { toast, key, until });
        self.request_redraw();
    }

    pub(super) fn end_toasts(&mut self) {
        let mut live = std::mem::take(&mut self.toasts.live);
        let win = self.window();
        let mut offset = 0.0;
        let now = self.time();
        live.retain(|l| {
            let id = Id::new(("toast", l.key));
            let leaving = now >= l.until;
            let target = if leaving { 0.0 } else { 1.0 };
            let t = self.animate_with(id.with("in"), 0.0, target, Spring::SLOW * 1.5);
            if leaving && t < 0.01 {
                self.clear_animation(id.with("in"));
                self.clear_animation(id.with("y"));
                return false;
            }
            if !leaving {
                self.request_redraw_after((l.until - now) as f32);
            }
            let y = self.animate(id.with("y"), offset);
            offset += 42.0;
            let close = self.overlay(layer::TOAST, |ui| {
                ui.p.mul_opacity(t);
                let bottom = win.bottom() - 20.0 - y + (1.0 - t) * 8.0;
                draw(ui, id, &l.toast, win, bottom)
            });
            !close
        });
        live.append(&mut self.toasts.live);
        self.toasts.live = live;
    }
}

/// Returns true if the toast was used or dismissed.
fn draw(ui: &mut Ui, id: Id, t: &Toast, win: Rect, bottom: f32) -> bool {
    let (icon, color) = match t.kind {
        ToastKind::Info => (Icon::Info, theme::BONE_DIM),
        ToastKind::Ok => (Icon::Check, theme::OK),
        ToastKind::Warning => (Icon::Warning, theme::WARN),
        ToastKind::Error => (Icon::Warning, theme::HOT),
    };
    let text = theme::body();
    let action = theme::strong().color(theme::BONE);
    let tw = ui.p.text_width(&t.text, &text).min(480.0);
    let aw = t
        .action
        .as_ref()
        .map_or(0.0, |(l, _)| ui.p.text_width(l, &action) + 28.0);
    let w = 40.0 + tw + 14.0 + aw;
    let r = rect((win.w - w) * 0.5, bottom - 36.0, w, 36.0);
    let resp = ui.interact(id, r, Sense::CLICK);
    super::popup_plate(ui, r);
    ui.p.icon(icon, r.min() + vec2(20.0, 18.0), 16.0, color);
    let mut line = r;
    line.take_left(38.0);
    ui.p.text_in(line.take_left(tw + 1.0), Align::Left, &t.text, &text);
    if let Some((label, command)) = &t.action {
        let b = line.take_right(aw);
        ui.p.vline(
            b.x,
            b.y + 9.0,
            b.bottom() - 9.0,
            ui.p.hair(),
            theme::BONE_FAINT,
        );
        let hit = ui.interact(id.with("action"), b, Sense::CLICK);
        let style = if hit.hovered {
            action.color(theme::DYE)
        } else {
            action
        };
        ui.p.text_in(b, Align::Center, label, &style);
        if hit.hovered {
            ui.set_cursor(Cursor::Pointer);
        }
        if hit.clicked {
            ui.invoke(*command);
            return true;
        }
    }
    resp.clicked
}
