use std::hash::Hash;

use crate::geom::{Rect, rect, vec2};
use crate::gfx::{Align, Icon, TextStyle};
use crate::theme;
use crate::ui::{Cursor, Edit, Id, IdSource, Response, Sense, TextInput, Ui};
use crate::widgets::text_edit::{Editor, Outcome};

/// What the user is doing with a text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextStatus {
    /// Not focused.
    Idle,
    Editing,
    /// Enter was pressed, this frame.
    Submitted,
    /// Escape was pressed; the text is back to what it was.
    Cancelled,
    /// The focus went elsewhere, this frame. Treat it like submitting when
    /// renaming something.
    Left,
}

pub struct TextResponse {
    pub response: Response,
    pub status: TextStatus,
}

impl TextResponse {
    pub fn changed(&self) -> bool {
        self.response.edit.changed
    }
    pub fn submitted(&self) -> bool {
        self.status == TextStatus::Submitted
    }
    /// Submitted or left: time to take over the text.
    pub fn finished(&self) -> bool {
        matches!(self.status, TextStatus::Submitted | TextStatus::Left)
    }
}

/// A one-line text field.
///
/// ```no_run
/// # use innards_ui::*;
/// # use innards_ui::widgets::*;
/// # fn demo(ui: &mut Ui, r: Rect, name: &mut String) {
/// if TextField::new("name").placeholder("Preset name").show(ui, r, name).submitted() {
///     // save it
/// }
/// # }
/// ```
pub struct TextField<'a> {
    id: IdSource,
    placeholder: &'a str,
    icon: Option<Icon>,
    clearable: bool,
    keep_focus: bool,
    compact: bool,
    bare: bool,
    style: TextStyle,
}

#[derive(Default)]
struct State {
    editor: Editor,
    focused: bool,
    /// The focus came to a field that is typed anew each time, and nothing
    /// has happened in it yet.
    fresh: bool,
    original: String,
    changed: bool,
    offset: f32,
}

impl<'a> TextField<'a> {
    pub fn new(id: impl Hash) -> Self {
        Self::build(IdSource::new(id))
    }
    pub fn with_id(id: Id) -> Self {
        Self::build(IdSource::Global(id))
    }
    fn build(id: IdSource) -> Self {
        Self {
            id,
            placeholder: "",
            icon: None,
            clearable: false,
            keep_focus: false,
            compact: false,
            bare: false,
            style: theme::body(),
        }
    }
    /// With a magnifier and a button to clear it.
    pub fn search(id: impl Hash) -> Self {
        Self {
            icon: Some(Icon::Search),
            clearable: true,
            placeholder: "Search",
            ..Self::new(id)
        }
    }
    /// With a button to clear it.
    pub fn clearable(self) -> Self {
        Self {
            clearable: true,
            ..self
        }
    }
    pub fn placeholder(self, placeholder: &'a str) -> Self {
        Self {
            placeholder,
            ..self
        }
    }
    pub fn icon(self, icon: Icon) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }
    pub fn style(self, style: TextStyle) -> Self {
        Self { style, ..self }
    }
    /// Stay focused after Enter.
    pub fn keep_focus(self) -> Self {
        Self {
            keep_focus: true,
            ..self
        }
    }
    /// No frame: for renaming in place and big search fields.
    pub fn bare(self) -> Self {
        Self { bare: true, ..self }
    }
    /// Tight and centred: a number under a knob.
    pub(crate) fn compact(self) -> Self {
        Self {
            compact: true,
            style: theme::number(),
            ..self
        }
    }

    /// The id, to focus the field: `ui.set_focus(TextField::new("x").id(ui))`.
    pub fn id(&self, ui: &Ui) -> Id {
        self.id.resolve(ui)
    }

    pub fn show(self, ui: &mut Ui, r: Rect, text: &mut String) -> TextResponse {
        let id = self.id(ui);
        let mut resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG_NOW | Sense::FOCUS);
        if resp.hovered || resp.held {
            ui.set_cursor(Cursor::Text);
        }
        let mut s = std::mem::take(ui.state::<State>(id));
        s.editor.clamp(text);
        // A field that vanished while it was typed in never saw itself lose
        // the focus.
        let gained = resp.focused && (!s.focused || !ui.is_typing());
        s.fresh |= gained && self.clearable;
        if gained {
            s.original.clone_from(text);
            s.changed = false;
            s.editor = Editor::default();
            if self.compact {
                s.editor.move_to(text.chars().count(), false);
            } else {
                s.editor.select_all(text);
            }
        }
        if !self.bare {
            self.frame(ui, &resp, r);
        }
        let pad = match (self.bare, self.compact) {
            (true, _) => 0.0,
            (_, true) => 4.0,
            _ => 9.0,
        };
        let mut inner = r.inset_xy(pad, 0.0);
        if let Some(icon) = self.icon {
            let at = inner.take_left(16.0).center();
            ui.p.icon(icon, at, 14.0, theme::BONE_DIM);
            inner.take_left(7.0);
        }
        let mut edit = Edit::NONE;
        if self.clearable && !text.is_empty() {
            let b = inner.take_right(18.0);
            let x = ui.interact(id.with("clear"), b, Sense::CLICK);
            let c = if x.hovered {
                theme::BONE
            } else {
                theme::BONE_DIM
            };
            ui.p.icon(Icon::Close, b.center(), 12.0, c);
            if x.hovered {
                ui.set_cursor(Cursor::Default);
            }
            if x.clicked {
                text.clear();
                edit = Edit::ONCE;
                ui.set_focus(id);
            }
        }
        let status = self.edit(ui, id, &resp, inner, text, &mut s, &mut edit);
        // Esc brings back another text, which may be shorter.
        s.editor.clamp(text);
        s.fresh &= s.editor.selection() == (0..text.chars().count());
        self.draw(ui, resp.focused, inner, text, &mut s);
        s.focused = resp.focused && status == TextStatus::Editing;
        *ui.state::<State>(id) = s;
        ui.focus_ring(&resp, r, theme::R_CONTROL);
        resp.edit = edit;
        TextResponse {
            response: resp,
            status,
        }
    }

    fn frame(&self, ui: &mut Ui, resp: &Response, r: Rect) {
        let t = ui.animate_bool(resp.id.with("focus"), resp.focused);
        let rest = ui.hover_mix(resp, theme::EDGE, theme::BONE_FAINT);
        let edge = rest.mix(theme::BONE_DIM, t);
        let hair = ui.p.hair();
        ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.6), hair, edge);
    }

    #[allow(clippy::too_many_arguments)]
    fn edit(
        &self,
        ui: &mut Ui,
        id: Id,
        resp: &Response,
        inner: Rect,
        text: &mut String,
        s: &mut State,
        edit: &mut Edit,
    ) -> TextStatus {
        if !resp.focused {
            s.fresh = false;
            if s.focused {
                edit.ended = s.changed;
                return TextStatus::Left;
            }
            return TextStatus::Idle;
        }
        if resp.held || resp.pressed {
            let xs = ui.p.caret_positions(text, &self.style);
            let x = resp.pointer.x - inner.x + s.offset;
            let nearest = |a: &f32, b: &f32| (a - x).abs().total_cmp(&(b - x).abs());
            let at = xs
                .iter()
                .enumerate()
                .min_by(|a, b| nearest(a.1, b.1))
                .map_or(0, |(i, _)| i);
            match ui.click_count() {
                _ if !resp.pressed => {
                    let moved = (resp.pointer.x - resp.drag_origin().x).abs() > 3.0;
                    if resp.dragging && moved && ui.click_count() == 1 {
                        s.editor.move_to(at, true);
                    }
                }
                // The first click into an old search is for a new one.
                1 if s.fresh => {}
                1 => s.editor.move_to(at, ui.mods().shift),
                2 => s.editor.word_at(text, at),
                _ => s.editor.select_all(text),
            }
        }
        s.fresh &= !resp.released;
        let caret = rect(inner.x, inner.y, 1.0, inner.h);
        let (input, preedit) = ui.take_text(id, caret);
        let mut status = TextStatus::Editing;
        for i in input {
            let outcome = match i {
                TextInput::Text(t) => {
                    s.editor.insert(text, &t);
                    Outcome::Changed
                }
                // While composing, keys belong to the input method.
                TextInput::Key(_) if !preedit.is_empty() => Outcome::Nothing,
                TextInput::Key(k) => ui.with_clipboard(|c| s.editor.key(text, &k, c)),
            };
            match outcome {
                Outcome::Nothing => {}
                Outcome::Changed => {
                    edit.began |= !s.changed;
                    edit.changed = true;
                    s.changed = true;
                }
                Outcome::Submit => status = TextStatus::Submitted,
                Outcome::Cancel => {
                    edit.changed |= *text != s.original;
                    text.clone_from(&s.original);
                    status = TextStatus::Cancelled;
                }
            }
        }
        if status != TextStatus::Editing {
            edit.ended = s.changed;
            s.changed = false;
            if !(self.keep_focus && status == TextStatus::Submitted) {
                ui.clear_focus();
            }
            ui.request_redraw();
        }
        status
    }

    fn draw(&self, ui: &mut Ui, focused: bool, inner: Rect, text: &str, s: &mut State) {
        let st = self.style;
        let base = ui.p.baseline_in(inner, &st);
        let preedit = if focused {
            ui.preedit_text()
        } else {
            String::new()
        };
        if text.is_empty() && preedit.is_empty() {
            let hint = st.color(theme::BONE_DIM.alpha(0.75));
            ui.p.text_in(inner, Align::Left, self.placeholder, &hint);
        }
        // Unfinished input-method text is shown in place, underlined.
        let at = s.editor.cursor;
        let shown: String = if preedit.is_empty() {
            text.to_string()
        } else {
            let tail = text.chars().skip(at);
            text.chars()
                .take(at)
                .chain(preedit.chars())
                .chain(tail)
                .collect()
        };
        let xs = ui.p.caret_positions(&shown, &st);
        let caret_at = at + preedit.chars().count();
        let caret = xs[caret_at.min(xs.len() - 1)];
        let total = xs[xs.len() - 1];
        if focused {
            // Keep the caret in view.
            let limit = (total - inner.w + 2.0).max(0.0);
            let least = (caret - inner.w + 2.0).max(0.0);
            s.offset = s.offset.clamp(least, caret.min(limit).max(least));
        } else {
            s.offset = 0.0;
        }
        let mut x0 = inner.x - s.offset;
        if self.compact && total < inner.w {
            x0 += (inner.w - total) * 0.5;
        }
        if !focused {
            ui.p.text_in(inner, Align::Left, &shown, &st);
            return;
        }
        let h = (st.size * ui.p.text_scale * 1.35).min(inner.h);
        let y = inner.center().y - h * 0.5;
        ui.p.with_clip(inner.inset_xy(-2.0, 0.0), 0.0, |p| {
            let sel = s.editor.selection();
            if !sel.is_empty() && preedit.is_empty() {
                let (a, b) = (xs[sel.start], xs[sel.end]);
                p.fill(rect(x0 + a, y, b - a, h), 2.0, theme::DYE.alpha(0.32));
            }
            p.text(x0, base, &shown, &st);
            if !preedit.is_empty() {
                p.hline(x0 + xs[at], x0 + caret, base + 2.5, 1.0, theme::BONE_DIM);
            }
            p.fill(rect(x0 + caret - 0.5, y, 1.5, h), 0.0, theme::DYE);
        });
        let line = rect(x0 + caret, y, 1.0, h);
        ui.set_ime_rect(Rect::from_points(line.min(), line.max() + vec2(1.0, 0.0)));
    }
}
