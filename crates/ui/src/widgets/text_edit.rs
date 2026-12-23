//! The editing logic of text fields, free of drawing.

use crate::ui::{Clipboard, Key, KeyEvent};

/// Cursor, selection and undo history. Positions count characters.
#[derive(Clone, Debug, Default)]
pub(crate) struct Editor {
    pub cursor: usize,
    pub anchor: usize,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    /// The last change was typing, which merges into one undo step.
    typing: bool,
    /// Enter begins a new line instead of being done.
    pub lines: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Nothing,
    Changed,
    Submit,
    Cancel,
}

fn byte(text: &str, at: usize) -> usize {
    text.char_indices().nth(at).map_or(text.len(), |(i, _)| i)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Editor {
    pub fn selection(&self) -> std::ops::Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }
    pub fn select_all(&mut self, text: &str) {
        self.anchor = 0;
        self.cursor = text.chars().count();
    }
    pub fn move_to(&mut self, at: usize, select: bool) {
        self.cursor = at;
        if !select {
            self.anchor = at;
        }
        self.typing = false;
    }
    /// Keep positions valid if the text was replaced from outside.
    pub fn clamp(&mut self, text: &str) {
        let n = text.chars().count();
        self.cursor = self.cursor.min(n);
        self.anchor = self.anchor.min(n);
    }

    pub fn word_at(&mut self, text: &str, at: usize) {
        let c: Vec<char> = text.chars().collect();
        if c.is_empty() {
            return;
        }
        let kind = is_word(c[at.min(c.len() - 1)]);
        let start = c[..at.min(c.len())]
            .iter()
            .rposition(|x| is_word(*x) != kind)
            .map_or(0, |i| i + 1);
        let end = c[at.min(c.len())..]
            .iter()
            .position(|x| is_word(*x) != kind)
            .map_or(c.len(), |i| i + at);
        (self.anchor, self.cursor) = (start, end);
    }

    fn word_left(&self, text: &str) -> usize {
        let c: Vec<char> = text.chars().collect();
        let mut i = self.cursor;
        while i > 0 && !is_word(c[i - 1]) {
            i -= 1;
        }
        while i > 0 && is_word(c[i - 1]) {
            i -= 1;
        }
        i
    }
    fn word_right(&self, text: &str) -> usize {
        let c: Vec<char> = text.chars().collect();
        let mut i = self.cursor;
        while i < c.len() && !is_word(c[i]) {
            i += 1;
        }
        while i < c.len() && is_word(c[i]) {
            i += 1;
        }
        i
    }

    fn remember(&mut self, text: &str) {
        self.undo.push((text.to_string(), self.cursor));
        self.redo.clear();
    }

    /// Replace the selection.
    pub fn insert(&mut self, text: &mut String, new: &str) {
        let lines = self.lines;
        let new: String = new.chars().filter(|c| !c.is_control() || lines && *c == '\n').collect();
        let selected = !self.selection().is_empty();
        if !self.typing || selected {
            self.remember(text);
        }
        self.replace(text, &new);
        // A word at a time can be undone.
        self.typing = !new.ends_with([' ', '\n']);
    }

    fn replace(&mut self, text: &mut String, new: &str) {
        let sel = self.selection();
        text.replace_range(byte(text, sel.start)..byte(text, sel.end), new);
        self.cursor = sel.start + new.chars().count();
        self.anchor = self.cursor;
    }

    /// Delete the selection, or up to `to` if nothing is selected.
    fn delete(&mut self, text: &mut String, to: usize) -> Outcome {
        if self.selection().is_empty() {
            if to == self.cursor {
                return Outcome::Nothing;
            }
            self.anchor = to;
        }
        let end = self.selection().end;
        let cursor = self.cursor;
        self.cursor = end;
        self.remember(text);
        self.cursor = cursor;
        self.replace(text, "");
        self.typing = false;
        Outcome::Changed
    }

    fn step(&mut self, text: &mut String, redo: bool) -> Outcome {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some((t, c)) = from.pop() else {
            return Outcome::Nothing;
        };
        to.push((std::mem::replace(text, t), self.cursor));
        self.move_to(c, false);
        self.clamp(text);
        Outcome::Changed
    }

    pub fn key(&mut self, text: &mut String, k: &KeyEvent, clip: &mut dyn Clipboard) -> Outcome {
        if !k.pressed {
            return Outcome::Nothing;
        }
        let n = text.chars().count();
        let m = k.mods;
        let sel = self.selection();
        match k.key {
            Key::Enter if self.lines && !m.cmd => {
                self.insert(text, "\n");
                return Outcome::Changed;
            }
            Key::Enter => return Outcome::Submit,
            Key::Escape => return Outcome::Cancel,
            Key::Left | Key::Right | Key::Home | Key::End | Key::Up | Key::Down => {
                let left = matches!(k.key, Key::Left | Key::Home | Key::Up);
                let far = m.cmd || !matches!(k.key, Key::Left | Key::Right);
                let to = match (left, far, m.alt) {
                    (true, true, _) => 0,
                    (false, true, _) => n,
                    (true, _, true) => self.word_left(text),
                    (false, _, true) => self.word_right(text),
                    // Leaving a selection goes to its edge.
                    (true, ..) if !sel.is_empty() && !m.shift => sel.start,
                    (false, ..) if !sel.is_empty() && !m.shift => sel.end,
                    (true, ..) => self.cursor.saturating_sub(1),
                    (false, ..) => (self.cursor + 1).min(n),
                };
                self.move_to(to, m.shift);
            }
            Key::Backspace => {
                let to = match (m.cmd, m.alt) {
                    (true, _) => 0,
                    (_, true) => self.word_left(text),
                    _ => self.cursor.saturating_sub(1),
                };
                return self.delete(text, to);
            }
            Key::Delete => {
                let to = if m.alt {
                    self.word_right(text)
                } else {
                    (self.cursor + 1).min(n)
                };
                return self.delete(text, to);
            }
            Key::Char('a') if m.cmd => self.select_all(text),
            Key::Char('c') if m.cmd && !sel.is_empty() => clip.set(&slice(text, &sel)),
            Key::Char('x') if m.cmd && !sel.is_empty() => {
                clip.set(&slice(text, &sel));
                return self.delete(text, sel.start);
            }
            Key::Char('v') if m.cmd => {
                let new = clip.get();
                if !new.is_empty() {
                    self.typing = false;
                    self.insert(text, &new);
                    self.typing = false;
                    return Outcome::Changed;
                }
            }
            Key::Char('z') if m.cmd => return self.step(text, m.shift),
            _ => {}
        }
        Outcome::Nothing
    }
}

fn slice(text: &str, r: &std::ops::Range<usize>) -> String {
    text.chars().skip(r.start).take(r.len()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{MemoryClipboard, Shortcut};

    struct Field {
        e: Editor,
        text: String,
        clip: MemoryClipboard,
    }

    impl Field {
        fn new(text: &str) -> Self {
            let mut e = Editor::default();
            e.move_to(text.chars().count(), false);
            Self {
                e,
                text: text.into(),
                clip: MemoryClipboard::default(),
            }
        }
        fn key(&mut self, s: &str) -> &mut Self {
            let s = Shortcut::parse(s).unwrap();
            let k = KeyEvent {
                key: s.key,
                pressed: true,
                repeat: false,
                mods: s.mods,
                position: None,
            };
            self.e.key(&mut self.text, &k, &mut self.clip);
            self
        }
        fn typed(&mut self, s: &str) -> &mut Self {
            for c in s.chars() {
                self.e.insert(&mut self.text, &c.to_string());
            }
            self
        }
    }

    #[test]
    fn typing_moving_deleting() {
        let mut f = Field::new("");
        f.typed("Warm päd");
        f.key("left").key("left").key("backspace").typed("a");
        assert_eq!(f.text, "Warm aäd");
        f.key("end").key("alt+backspace").typed("bass");
        assert_eq!(f.text, "Warm bass");
        f.key("cmd+left").key("delete").typed("F");
        assert_eq!(f.text, "Farm bass");
    }

    #[test]
    fn selection_and_clipboard() {
        let mut f = Field::new("dark choir");
        f.key("alt+shift+left").key("cmd+x");
        assert_eq!((f.text.as_str(), f.clip.0.as_str()), ("dark ", "choir"));
        f.key("home").key("cmd+v").typed(" ");
        assert_eq!(f.text, "choir dark ");
        f.e.word_at(&f.text, 7);
        assert_eq!(f.e.selection(), 6..10);
        f.typed("x");
        assert_eq!(f.text, "choir x ");
        f.key("cmd+a").key("backspace");
        assert_eq!(f.text, "");
    }

    #[test]
    fn undo_goes_word_by_word() {
        let mut f = Field::new("");
        f.typed("one two");
        f.key("cmd+z");
        assert_eq!(f.text, "one ");
        f.key("cmd+z");
        assert_eq!(f.text, "");
        f.key("cmd+shift+z").key("cmd+shift+z");
        assert_eq!(f.text, "one two");
    }
}
