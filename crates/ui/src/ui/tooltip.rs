//! Tooltips: name, value and what it does, after a short rest on a control.

use crate::geom::{Rect, rect, vec2};
use crate::gfx::{Align, layer};
use crate::theme;
use crate::ui::{Id, Response, Ui};

const DELAY: f64 = 0.55;
/// Moving on to a neighbour within this time shows its tooltip at once.
const WARM: f64 = 0.35;

/// Content of a tooltip.
#[derive(Clone, Debug, Default)]
pub struct Tip {
    title: String,
    value: String,
    text: String,
    shortcut: String,
    beside: bool,
}

impl Tip {
    /// The title gets a capital: many controls are known by lower-case names.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: crate::widgets::sentence(&title.into()),
            ..Default::default()
        }
    }
    /// The current value with its unit.
    pub fn value(self, value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            ..self
        }
    }
    /// One sentence on what it does.
    pub fn text(self, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..self
        }
    }
    /// Left or right of the widget instead of below, for rows of a list:
    /// the next ones stay readable.
    pub fn beside(self) -> Self {
        Self {
            beside: true,
            ..self
        }
    }
    /// In the notation of [`crate::Shortcut::parse`].
    pub fn shortcut(self, shortcut: &str) -> Self {
        let s = crate::Shortcut::parse(shortcut);
        Self {
            shortcut: s.map(|s| s.to_string()).unwrap_or_default(),
            ..self
        }
    }
}

#[derive(Default)]
pub(super) struct Tooltips {
    over: Option<(Id, f64)>,
    shown: Option<(Tip, Rect)>,
    last_shown: Option<f64>,
    /// Pressed: stays hidden until another control is hovered.
    muted: Option<Id>,
    seen: bool,
}

impl Tooltips {
    pub fn dismiss(&mut self) {
        self.muted = self.over.map(|(id, _)| id);
        self.last_shown = None;
    }
}

impl Ui {
    /// Explain a widget when the pointer rests on it.
    pub fn tooltip(&mut self, resp: &Response, tip: impl FnOnce() -> Tip) {
        if !resp.hovered || resp.held || self.fingers.is_scrolling() {
            return;
        }
        let now = self.time();
        let t = &mut self.tooltip;
        t.seen = true;
        let since = match t.over {
            Some((id, since)) if id == resp.id => since,
            _ => {
                t.muted = t.muted.filter(|m| *m == resp.id);
                let warm = t.last_shown.is_some_and(|l| now - l < WARM);
                let since = if warm { now - DELAY } else { now };
                t.over = Some((resp.id, since));
                since
            }
        };
        if t.muted == Some(resp.id) {
            return;
        }
        let rest = DELAY - (now - since);
        if rest > 1e-4 {
            self.request_redraw_after(rest as f32);
        } else {
            let anchor = self.p.to_window().apply_rect(resp.rect);
            let mut tip = tip();
            if self.is_touch() {
                tip.text = self.hands(&tip.text).into_owned();
                tip.shortcut.clear();
            }
            self.tooltip.shown = Some((tip, anchor));
        }
    }

    pub(super) fn end_tooltips(&mut self) {
        if !std::mem::take(&mut self.tooltip.seen) {
            self.tooltip.over = None;
        }
        let Some((tip, anchor)) = self.tooltip.shown.take() else {
            return;
        };
        self.tooltip.last_shown = Some(self.time());
        self.overlay(layer::TOOLTIP, |ui| draw(ui, &tip, anchor));
    }
}

fn draw(ui: &mut Ui, tip: &Tip, anchor: Rect) {
    const PAD: f32 = 10.0;
    let (title, value) = (theme::strong().size(12.0), theme::number());
    let text = theme::small();
    let keys = theme::small().color(theme::BONE_DIM);
    let gap = |s: &str| if s.is_empty() { 0.0 } else { 16.0 };
    let head = ui.p.text_width(&tip.title, &title)
        + ui.p.text_width(&tip.value, &value)
        + ui.p.text_width(&tip.shortcut, &keys)
        + gap(&tip.value)
        + gap(&tip.shortcut);
    let body = ui.p.text_width(&tip.text, &text);
    let inner = head.max(body.min(228.0)).min(320.0);
    let body_h = if tip.text.is_empty() {
        0.0
    } else {
        ui.p.paragraph_height(inner, &tip.text, &text) + 3.0
    };
    let (w, h) = (inner + 2.0 * PAD, 16.0 + body_h + 2.0 * 7.0);
    let win = ui.window().inset(6.0);
    let below = anchor.bottom() + 8.0;
    // Not under the hand.
    let above = anchor.y - 8.0 - h;
    let y = if below + h > win.bottom() || (ui.is_touch() && above >= win.y) {
        above
    } else {
        below
    };
    let x = (anchor.center().x - w * 0.5)
        .min(win.right() - w)
        .max(win.x);
    let (x, y) = if tip.beside {
        let left = anchor.x - 8.0 - w;
        let x = if left < win.x { anchor.right() + 8.0 } else { left };
        (x.min(win.right() - w), anchor.y.min(win.bottom() - h))
    } else {
        (x, y)
    };
    let r = rect(x.round(), y.round(), w, h);
    super::popup_plate(ui, r);
    let mut inside = r.inset_xy(PAD, 7.0);
    let mut line = inside.take_top(16.0);
    ui.p.text_in(line, Align::Left, &tip.title, &title);
    if !tip.shortcut.is_empty() {
        let w = ui.p.text_in(line, Align::Right, &tip.shortcut, &keys);
        line.take_right(w + 16.0);
    }
    ui.p.text_in(line, Align::Right, &tip.value, &value);
    if body_h > 0.0 {
        inside.take_top(3.0);
        ui.p.paragraph(
            Rect::from_points(inside.min(), inside.min() + vec2(inner + 1.0, body_h)),
            Align::Left,
            &tip.text,
            &text,
        );
    }
}
