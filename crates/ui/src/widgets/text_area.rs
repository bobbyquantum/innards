//! A text field of several lines.

use std::hash::Hash;
use std::ops::Range;

use crate::geom::{Rect, rect, vec2};
use crate::gfx::{Align, Painter, TextStyle};
use crate::theme;
use crate::ui::{Cursor, Edit, Id, IdSource, Key, Sense, TextInput, Ui};
use crate::widgets::text_edit::{Editor, Outcome};
use crate::widgets::text_field::{TextResponse, TextStatus};

/// Text that wraps and may have paragraphs, e.g. the notes to a song. Enter
/// begins a new line; Esc and ⌘↩ are done with it, and what was typed stays:
/// losing a page of notes to one key would be cruel. It scrolls if there is
/// more than fits.
///
/// ```no_run
/// # use innards_ui::*;
/// # use innards_ui::widgets::*;
/// # fn demo(ui: &mut Ui, r: Rect, notes: &mut String) {
/// if TextArea::new("notes").placeholder("Words for whoever opens this").show(ui, r, notes).changed() {
///     // keep it
/// }
/// # }
/// ```
pub struct TextArea<'a> {
    id: IdSource,
    placeholder: &'a str,
    style: TextStyle,
}

#[derive(Default)]
struct State {
    editor: Editor,
    focused: bool,
    changed: bool,
    /// Pixels above the view.
    offset: f32,
    /// Where the caret wants to be across lines, while it goes up and down.
    column: Option<f32>,
}

/// A line as it is shown: which characters, and their places from its left.
struct Line {
    chars: Range<usize>,
    xs: Vec<f32>,
}

/// Break at spaces and after every newline. No character is lost: spaces at
/// the end of a line hang over it.
fn lay_out(p: &mut Painter, text: &str, style: &TextStyle, w: f32) -> Vec<Line> {
    let mut out = Vec::new();
    let mut from = 0;
    for para in text.split('\n') {
        let c: Vec<char> = para.chars().collect();
        let xs = p.caret_positions(para, style);
        let mut start = 0;
        while start < c.len() {
            let fits = xs[start..].partition_point(|x| x - xs[start] <= w).max(2) + start - 1;
            let mut end = fits.min(c.len());
            if end < c.len() && c[end] != ' ' {
                // Back to the last space, unless one word fills the line.
                end = c[start..end].iter().rposition(|c| *c == ' ').map_or(end, |i| start + i + 1);
            }
            while end < c.len() && c[end] == ' ' {
                end += 1;
            }
            out.push(Line { chars: from + start..from + end, xs: xs[start..=end].iter().map(|x| x - xs[start]).collect() });
            start = end;
        }
        // Also the place after a space that hangs over the last line.
        if c.is_empty() {
            out.push(Line { chars: from..from, xs: vec![0.0] });
        }
        from += c.len() + 1;
    }
    out
}

/// The line that shows the caret at `at`, and how far to the right.
fn place(lines: &[Line], at: usize) -> (usize, f32) {
    let i = lines.iter().rposition(|l| l.chars.start <= at).unwrap_or(0);
    let l = &lines[i];
    (i, l.xs[(at - l.chars.start).min(l.xs.len() - 1)])
}

/// The character nearest to `x` in a line. The end of a line that goes on
/// below belongs to the next one.
fn nearest(lines: &[Line], i: usize, x: f32) -> usize {
    let l = &lines[i];
    let goes_on = lines.get(i + 1).is_some_and(|n| n.chars.start == l.chars.end);
    let n = if goes_on { l.xs.len() - 1 } else { l.xs.len() };
    let near = |a: &usize, b: &usize| (l.xs[*a] - x).abs().total_cmp(&(l.xs[*b] - x).abs());
    l.chars.start + (0..n.max(1)).min_by(near).unwrap_or(0)
}

impl<'a> TextArea<'a> {
    pub fn new(id: impl Hash) -> Self {
        Self { id: IdSource::new(id), placeholder: "", style: theme::body() }
    }
    pub fn placeholder(self, placeholder: &'a str) -> Self {
        Self { placeholder, ..self }
    }
    pub fn style(self, style: TextStyle) -> Self {
        Self { style, ..self }
    }
    pub fn id(&self, ui: &Ui) -> Id {
        self.id.resolve(ui)
    }

    pub fn show(self, ui: &mut Ui, r: Rect, text: &mut String) -> TextResponse {
        let id = self.id(ui);
        // A finger scrolls, and chooses text after a rest.
        let drag = if ui.is_touch() { Sense::DRAG } else { Sense::DRAG_NOW };
        let mut resp = ui.interact(id, r, Sense::CLICK | drag | Sense::FOCUS | Sense::UPRIGHT);
        if resp.hovered || resp.held {
            ui.set_cursor(Cursor::Text);
        }
        let mut s = std::mem::take(ui.state::<State>(id));
        s.editor.lines = true;
        s.editor.clamp(text);
        if resp.focused && (!s.focused || !ui.is_typing()) {
            s.changed = false;
            s.editor = Editor::default();
            s.editor.lines = true;
            s.editor.move_to(text.chars().count(), false);
        }
        let t = ui.animate_bool(id.with("focus"), resp.focused);
        let edge = ui.hover_mix(&resp, theme::EDGE, theme::BONE_FAINT).mix(theme::BONE_DIM, t);
        let hair = ui.p.hair();
        ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.6), hair, edge);
        let inner = r.inset_xy(9.0, 7.0);
        let lh = ui.p.line_height(&self.style);
        let mut lines = lay_out(&mut ui.p, text, &self.style, inner.w);

        let mut edit = Edit::NONE;
        let mut status = if s.focused { TextStatus::Left } else { TextStatus::Idle };
        let mut moved = false;
        if resp.focused {
            status = TextStatus::Editing;
            let before = s.editor.cursor;
            self.point(ui, &resp, &lines, inner, lh, text, &mut s);
            if self.keys(ui, id, inner, &mut lines, text, &mut s, &mut edit) {
                status = TextStatus::Submitted;
                ui.clear_focus();
                ui.request_redraw();
            }
            moved = s.editor.cursor != before || edit.changed || !s.focused;
        }
        if s.focused && status != TextStatus::Editing {
            edit.ended = s.changed;
            s.changed = false;
        }
        s.offset -= ui.scroll_on(id).y;
        let caret = place(&lines, s.editor.cursor);
        if moved {
            let y = caret.0 as f32 * lh;
            s.offset = s.offset.clamp((y + lh - inner.h).max(0.0), y.max((y + lh - inner.h).max(0.0)));
        }
        let most = (lines.len() as f32 * lh - inner.h).max(0.0);
        s.offset = s.offset.clamp(0.0, most);
        self.draw(ui, resp.focused, r, inner, lh, text, &lines, caret, &s);
        s.focused = resp.focused && status == TextStatus::Editing;
        *ui.state::<State>(id) = s;
        ui.focus_ring(&resp, r, theme::R_CONTROL);
        resp.edit = edit;
        TextResponse { response: resp, status }
    }

    /// The pointer sets the caret and selects.
    #[allow(clippy::too_many_arguments)]
    fn point(&self, ui: &mut Ui, resp: &crate::ui::Response, lines: &[Line], inner: Rect, lh: f32, text: &str, s: &mut State) {
        if !(resp.held || resp.pressed) {
            return;
        }
        let y = ((resp.pointer.y - inner.y + s.offset) / lh).floor().clamp(0.0, lines.len() as f32 - 1.0);
        let at = nearest(lines, y as usize, resp.pointer.x - inner.x);
        match ui.click_count() {
            1 if resp.pressed => s.editor.move_to(at, ui.mods().shift),
            1 if resp.dragging => s.editor.move_to(at, true),
            2 if resp.pressed => s.editor.word_at(text, at),
            3.. if resp.pressed => s.editor.select_all(text),
            _ => return,
        }
        s.column = None;
    }

    /// Take in what was typed; true if the user is done.
    #[allow(clippy::too_many_arguments)]
    fn keys(&self, ui: &mut Ui, id: Id, inner: Rect, lines: &mut Vec<Line>, text: &mut String, s: &mut State, edit: &mut Edit) -> bool {
        let (input, preedit) = ui.take_text(id, rect(inner.x, inner.y, 1.0, inner.h));
        for i in input {
            let outcome = match i {
                TextInput::Text(t) => {
                    s.editor.insert(text, &t);
                    Outcome::Changed
                }
                // While composing, keys belong to the input method.
                TextInput::Key(_) if !preedit.is_empty() => Outcome::Nothing,
                TextInput::Key(k) if k.pressed && !k.mods.cmd && matches!(k.key, Key::Up | Key::Down | Key::Home | Key::End) => {
                    self.across(lines, k.key, k.mods.shift, s);
                    continue;
                }
                TextInput::Key(k) => ui.with_clipboard(|c| s.editor.key(text, &k, c)),
            };
            s.column = None;
            match outcome {
                Outcome::Nothing => {}
                Outcome::Changed => {
                    edit.began |= !s.changed;
                    edit.changed = true;
                    s.changed = true;
                    *lines = lay_out(&mut ui.p, text, &self.style, inner.w);
                }
                Outcome::Submit | Outcome::Cancel => return true,
            }
        }
        false
    }

    /// Up, down, and to the ends of a line.
    fn across(&self, lines: &[Line], key: Key, select: bool, s: &mut State) {
        let (i, x) = place(lines, s.editor.cursor);
        let last = lines.len() - 1;
        let to = match key {
            Key::Home => lines[i].chars.start,
            Key::End => nearest(lines, i, 1e6),
            Key::Up if i == 0 => 0,
            Key::Down if i == last => lines[last].chars.end,
            _ => {
                let x = *s.column.get_or_insert(x);
                let i = if key == Key::Up { i - 1 } else { i + 1 };
                return s.editor.move_to(nearest(lines, i, x), select);
            }
        };
        s.column = None;
        s.editor.move_to(to, select);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(&self, ui: &mut Ui, focused: bool, r: Rect, inner: Rect, lh: f32, text: &str, lines: &[Line], caret: (usize, f32), s: &State) {
        let st = self.style;
        let preedit = if focused { ui.preedit_text() } else { String::new() };
        if text.is_empty() && preedit.is_empty() {
            let hint = st.color(theme::BONE_DIM.alpha(0.75));
            ui.p.paragraph(inner, Align::Left, self.placeholder, &hint);
        }
        let c: Vec<char> = text.chars().collect();
        let top = inner.y - s.offset;
        let sel = if focused { s.editor.selection() } else { 0..0 };
        let at = vec2(inner.x + caret.1, top + caret.0 as f32 * lh);
        ui.p.with_clip(r.inset_xy(2.0, 1.0), 0.0, |p| {
            for (i, l) in lines.iter().enumerate() {
                let row = rect(inner.x, top + i as f32 * lh, inner.w + 8.0, lh);
                if row.bottom() < r.y || row.y > r.bottom() {
                    continue;
                }
                let (a, b) = (sel.start.max(l.chars.start), sel.end.min(l.chars.end));
                if a < b {
                    let (x, end) = (l.xs[a - l.chars.start], l.xs[b - l.chars.start].min(inner.w));
                    p.fill(rect(row.x + x, row.y, (end - x).max(3.0), lh), 2.0, theme::DYE.alpha(0.32));
                }
                let shown: String = c[l.chars.clone()].iter().collect();
                let base = p.baseline_in(row, &st);
                p.text(row.x, base, &shown, &st);
            }
            if focused {
                let mut x = at.x;
                if !preedit.is_empty() {
                    // Unfinished input-method text covers what follows it.
                    let w = p.text_width(&preedit, &st);
                    let row = rect(x, at.y, w, lh);
                    p.fill(row, 0.0, theme::PLATE_HI);
                    let base = p.baseline_in(row, &st);
                    p.text(x, base, &preedit, &st);
                    p.hline(x, x + w, base + 2.5, 1.0, theme::BONE_DIM);
                    x += w;
                }
                p.fill(rect(x - 0.5, at.y, 1.5, lh), 0.0, theme::DYE);
            }
        });
        let all = lines.len() as f32 * lh;
        if all > inner.h + 0.5 {
            let bar = rect(r.right() - 5.0, inner.y, 2.0, inner.h);
            let part = rect(bar.x, bar.y + bar.h * s.offset / all, bar.w, bar.h * inner.h / all);
            ui.p.fill(part, 1.0, theme::BONE_FAINT);
        }
        if focused {
            ui.set_ime_rect(rect(at.x, at.y, 1.0, lh));
        }
    }
}
