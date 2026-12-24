//! The text of a file as a tree, for steps that make an old file into a newer
//! one. It keeps everything as it was written, names of fields and kinds
//! included, so that a step only says what is different now.

/// A piece of RON.
#[derive(Clone, Debug, PartialEq)]
pub enum Tree {
    /// A number, a word or a text, as it is written.
    Leaf(String),
    List(Vec<Tree>),
    Map(Vec<(Tree, Tree)>),
    /// `(a: 1, b: 2)`, or `Kind(a: 1)`; the name may be empty.
    Fields(String, Vec<(String, Tree)>),
    /// `(1, 2)`, or `Kind(1, 2)`, or `()`.
    Tuple(String, Vec<Tree>),
}

/// Deeper than any file of ours, and not too deep for the stack.
const DEEPEST: usize = 128;

impl Tree {
    /// The line that can't be understood is the error.
    pub fn read(text: &str) -> Result<Self, usize> {
        let mut r = Reader { text, at: 0 };
        let tree = r.tree(0).filter(|_| r.next().is_none());
        tree.ok_or_else(|| 1 + text[..r.at.min(text.len())].matches('\n').count())
    }

    pub fn text(s: &str) -> Self {
        Self::Leaf(format!("{s:?}"))
    }

    pub fn get(&self, field: &str) -> Option<&Tree> {
        match self {
            Self::Fields(_, f) => f.iter().find(|(n, _)| n == field).map(|(_, t)| t),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, field: &str) -> Option<&mut Tree> {
        match self {
            Self::Fields(_, f) => f.iter_mut().find(|(n, _)| n == field).map(|(_, t)| t),
            _ => None,
        }
    }

    /// Put a field in, or another value in its place.
    pub fn set(&mut self, field: &str, value: Tree) {
        if let Some(t) = self.get_mut(field) {
            *t = value;
        } else if let Self::Fields(_, f) = self {
            f.push((field.into(), value));
        }
    }

    pub fn remove(&mut self, field: &str) -> Option<Tree> {
        let Self::Fields(_, f) = self else { return None };
        let i = f.iter().position(|(n, _)| n == field)?;
        Some(f.remove(i).1)
    }

    pub fn rename(&mut self, field: &str, to: &str) {
        if let Self::Fields(_, f) = self {
            f.iter_mut().filter(|(n, _)| n == field).for_each(|(n, _)| *n = to.into());
        }
    }

    /// Show every piece to `f`, the outer ones first.
    pub fn walk(&mut self, f: &mut dyn FnMut(&mut Tree)) {
        f(self);
        match self {
            Self::Leaf(_) => {}
            Self::List(v) | Self::Tuple(_, v) => v.iter_mut().for_each(|t| t.walk(f)),
            Self::Map(m) => m.iter_mut().for_each(|(k, t)| {
                k.walk(f);
                t.walk(f);
            }),
            Self::Fields(_, v) => v.iter_mut().for_each(|(_, t)| t.walk(f)),
        }
    }

    fn write(&self, out: &mut String) {
        fn all<T>(out: &mut String, ends: [char; 2], v: &[T], mut f: impl FnMut(&T, &mut String)) {
            out.push(ends[0]);
            for (i, x) in v.iter().enumerate() {
                // Lines, so that an error can name one.
                out.push_str(if i == 0 { "" } else { ",\n" });
                f(x, out);
            }
            out.push(ends[1]);
        }
        match self {
            Self::Leaf(s) => out.push_str(s),
            Self::List(v) => all(out, ['[', ']'], v, |t, o| t.write(o)),
            Self::Map(m) => all(out, ['{', '}'], m, |(k, t), o| {
                k.write(o);
                o.push_str(": ");
                t.write(o);
            }),
            Self::Fields(name, v) => {
                out.push_str(name);
                all(out, ['(', ')'], v, |(k, t), o| {
                    o.push_str(k);
                    o.push_str(": ");
                    t.write(o);
                });
            }
            Self::Tuple(name, v) => {
                out.push_str(name);
                all(out, ['(', ')'], v, |t, o| t.write(o));
            }
        }
    }
}

impl std::fmt::Display for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = String::new();
        self.write(&mut out);
        f.write_str(&out)
    }
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    /// The next character that means something.
    fn next(&mut self) -> Option<char> {
        loop {
            let rest = self.rest();
            let rest = rest.trim_start();
            self.at = self.text.len() - rest.len();
            // People who write in a file by hand leave notes.
            let skip = if rest.starts_with("//") {
                rest.find('\n').unwrap_or(rest.len())
            } else if rest.starts_with("/*") {
                rest.find("*/")? + 2
            } else {
                return rest.chars().next();
            };
            self.at += skip;
        }
    }

    fn take(&mut self, c: char) -> Option<()> {
        (self.next()? == c).then(|| self.at += c.len_utf8())
    }

    fn word(&mut self) -> &'a str {
        self.next();
        let rest = self.rest();
        let end = rest.find(|c: char| !(c.is_alphanumeric() || "_+-.#".contains(c))).unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    /// A text or a single character with its marks.
    fn quoted(&mut self, mark: char) -> Option<&'a str> {
        let rest = self.rest();
        let mut escaped = false;
        for (i, c) in rest.char_indices().skip(1) {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                c if c == mark => {
                    self.at += i + 1;
                    return Some(&rest[..=i]);
                }
                _ => {}
            }
        }
        None
    }

    fn tree(&mut self, depth: usize) -> Option<Tree> {
        if depth > DEEPEST {
            return None;
        }
        match self.next()? {
            c @ ('"' | '\'') => Some(Tree::Leaf(self.quoted(c)?.into())),
            '[' => Some(Tree::List(self.all(['[', ']'], |r| r.tree(depth + 1))?)),
            '{' => {
                let pair = |r: &mut Self| Some((r.tree(depth + 1)?, r.take(':').and_then(|_| r.tree(depth + 1))?));
                Some(Tree::Map(self.all(['{', '}'], pair)?))
            }
            '(' => self.inside(String::new(), depth),
            _ => {
                let word = self.word();
                if word.is_empty() {
                    return None;
                }
                if self.next() == Some('(') { self.inside(word.into(), depth) } else { Some(Tree::Leaf(word.into())) }
            }
        }
    }

    /// What stands in round brackets: fields if the first has a name.
    fn inside(&mut self, name: String, depth: usize) -> Option<Tree> {
        let start = self.at;
        self.take('(')?;
        let named = !self.word().is_empty() && self.next() == Some(':');
        self.at = start;
        if named {
            let field = |r: &mut Self| Some((r.word().to_string(), r.take(':').and_then(|_| r.tree(depth + 1))?));
            return Some(Tree::Fields(name, self.all(['(', ')'], field)?));
        }
        Some(Tree::Tuple(name, self.all(['(', ')'], |r| r.tree(depth + 1))?))
    }

    fn all<T>(&mut self, ends: [char; 2], mut one: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        self.take(ends[0])?;
        let mut v = Vec::new();
        while self.next()? != ends[1] {
            v.push(one(self)?);
            if self.next()? != ends[1] {
                self.take(',')?;
            }
        }
        self.take(ends[1])?;
        Some(v)
    }
}

/// Makes a file of one version into one of the next.
pub type Step = fn(&mut Tree);

/// Take a file from version `from` to the newest. `steps` are all there are,
/// the first of them for files of version `oldest`.
pub fn upgrade(tree: &mut Tree, from: u32, oldest: u32, steps: &[Step]) {
    steps.iter().skip((from.saturating_sub(oldest)) as usize).for_each(|s| s(tree));
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = r#"// a note
(
    version: 1, /* (another) */
    name: "a \"b\" (c: 1), \\",
    kind: Kernel((kind: "delay", mode: Some(3))),
    list: [1, -2.5e-3, inf, 'x', ()],
    map: { "a": (1, 2), "b": None, },
    none: [],
)"#;

    #[test]
    fn a_tree_is_the_same_file() {
        let t = Tree::read(TEXT).unwrap();
        assert_eq!(Tree::read(&t.to_string()).unwrap(), t);
        let value = |s: &str| ron::from_str::<ron::Value>(s).unwrap();
        assert_eq!(value(&t.to_string()), value(TEXT));
        assert_eq!(t.get("name"), Some(&Tree::Leaf(r#""a \"b\" (c: 1), \\""#.into())));
        assert_eq!(t.get("version"), Some(&Tree::Leaf("1".into())));
    }

    #[test]
    fn steps_change_what_they_are_about_and_nothing_else() {
        let steps: &[Step] = &[
            |t| t.rename("name", "title"),
            |t| {
                t.walk(&mut |t| {
                    if t.get("kind") == Some(&Tree::text("delay")) {
                        t.set("kind", Tree::text("echo"));
                    }
                });
                t.remove("none");
            },
        ];
        let after = |from| {
            let mut t = Tree::read(TEXT).unwrap();
            upgrade(&mut t, from, 5, steps);
            t.to_string()
        };
        assert!(after(5).contains("title:") && after(5).contains("\"echo\"") && !after(5).contains("none:"));
        assert!(after(6).contains("name:") && after(6).contains("\"echo\""));
        assert_eq!(after(7), Tree::read(TEXT).unwrap().to_string());
    }

    #[test]
    fn what_is_no_tree_says_where() {
        assert_eq!(Tree::read("(a: 1,\n b: ]\n)"), Err(2));
        for bad in ["", "(", "(a: 1", "[1 2]", "\"abc", "{1}", "(a: 1) x", "/* never ends", "(a: 1, 2)"] {
            assert!(Tree::read(bad).is_err(), "{bad}");
        }
        assert!(Tree::read(&"[".repeat(1 << 20)).is_err());
        for (i, _) in TEXT.char_indices().take(TEXT.len() - 1) {
            assert!(Tree::read(&TEXT[..i]).is_err());
        }
    }
}
