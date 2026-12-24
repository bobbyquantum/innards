//! Input events, keys and shortcuts, independent of the window system.

use std::path::PathBuf;

use crate::geom::Vec2;
use crate::ui::Touch;

/// Modifier keys. `cmd` is ⌘ on macOS and Ctrl elsewhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    /// The Control key on macOS; elsewhere always false.
    pub ctrl: bool,
}

impl Mods {
    pub const NONE: Self = Self {
        cmd: false,
        shift: false,
        alt: false,
        ctrl: false,
    };
    pub fn any(self) -> bool {
        self != Self::NONE
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Primary,
    Secondary,
    Middle,
}

/// A key by meaning. Letters are lower case whatever the modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    Space,
    Enter,
    Escape,
    Tab,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
}

/// A key going down, repeating or coming up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub pressed: bool,
    pub repeat: bool,
    pub mods: Mods,
    /// The character at this place on a US keyboard, for playing notes on
    /// the letter keys whatever the layout.
    pub position: Option<char>,
}

/// Everything that can happen to a window.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    PointerMoved(Vec2),
    PointerLeft,
    Button {
        button: MouseButton,
        pressed: bool,
    },
    /// Content movement in logical pixels. `precise` = from a trackpad.
    Scroll {
        delta: Vec2,
        precise: bool,
    },
    /// Zoom factor of a trackpad pinch: above 1 = fingers apart.
    Pinch(f32),
    Mods(Mods),
    Key(KeyEvent),
    /// Typed text, or the final text of an input method.
    Text(String),
    /// Unfinished text of an input method.
    Preedit(String),
    /// The window is no longer active: releases elsewhere won't be seen.
    FocusLost,
    /// A finger, numbered as long as it is down. Becomes the events above on
    /// its way in, see `touch.rs`.
    Touch { finger: u64, what: Touch, at: Vec2 },
    /// The screen is made for fingers, whether or not one was used yet.
    Fingers(bool),
    FilesHovering(bool),
    FilesDropped(Vec<PathBuf>),
}

impl Event {
    /// Discrete events get a frame of their own, so that no click or key
    /// press is lost however slow frames are.
    pub(crate) fn is_discrete(&self) -> bool {
        matches!(
            self,
            Self::Button { .. } | Self::Key(_) | Self::FilesDropped(_)
        )
    }
}

/// Mouse cursor shapes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Default,
    Pointer,
    Text,
    Grab,
    Grabbing,
    Crosshair,
    Move,
    ResizeX,
    ResizeY,
    ResizeXY,
    NotAllowed,
    ZoomIn,
    ZoomOut,
    Copy,
    /// Hidden, e.g. while turning a knob.
    None,
}

/// A key with modifiers, e.g. parsed from `"cmd+shift+s"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub mods: Mods,
    pub key: Key,
}

const NAMED: [(&str, Key, &str); 15] = [
    ("space", Key::Space, "Space"),
    ("enter", Key::Enter, "↩"),
    ("escape", Key::Escape, "Esc"),
    ("tab", Key::Tab, "⇥"),
    ("backspace", Key::Backspace, "⌫"),
    ("delete", Key::Delete, "⌦"),
    ("left", Key::Left, "←"),
    ("right", Key::Right, "→"),
    ("up", Key::Up, "↑"),
    ("down", Key::Down, "↓"),
    ("home", Key::Home, "Home"),
    ("end", Key::End, "End"),
    ("pageup", Key::PageUp, "PgUp"),
    ("pagedown", Key::PageDown, "PgDn"),
    ("plus", Key::Char('+'), "+"),
];

impl Shortcut {
    /// Parse `"cmd+s"`, `"shift+up"`, `"space"`, `"f5"`, `"cmd+plus"`.
    pub fn parse(s: &str) -> Option<Self> {
        let mut mods = Mods::NONE;
        let mut key = None;
        for part in s.split('+') {
            let part = part.trim().to_lowercase();
            match part.as_str() {
                "cmd" => mods.cmd = true,
                "shift" => mods.shift = true,
                "alt" | "opt" => mods.alt = true,
                "ctrl" => mods.ctrl = true,
                _ => {
                    let named = NAMED.iter().find(|n| n.0 == part).map(|n| n.1);
                    let mut chars = part.chars();
                    key = match (named, chars.next(), chars.as_str()) {
                        (Some(k), _, _) => Some(k),
                        (_, Some(c), "") => Some(Key::Char(c)),
                        (_, Some('f'), n) => n.parse().ok().map(Key::F),
                        _ => return None,
                    };
                }
            }
        }
        key.map(|key| Self { mods, key })
    }

    /// The key is this one going by its place on the keyboard: where digits
    /// need shift, as in France, they are still the keys of digits.
    pub(crate) fn matches_digit(&self, e: &KeyEvent) -> bool {
        let digit = e.position.filter(char::is_ascii_digit);
        digit.is_some_and(|c| self.matches(&KeyEvent { key: Key::Char(c), ..*e }))
    }

    pub fn matches(&self, e: &KeyEvent) -> bool {
        // Characters that need shift to type ('?', '+') carry it themselves.
        let symbol = matches!(self.key, Key::Char(c) if !c.is_alphanumeric());
        let mods = Mods {
            shift: if symbol {
                self.mods.shift
            } else {
                e.mods.shift
            },
            ..e.mods
        };
        e.pressed && e.key == self.key && mods == self.mods
    }
}

/// What a key is for shortcuts. Letters of other scripts count as those in
/// their place on a US keyboard, as in other programs.
pub(crate) fn latin(c: char, position: Option<char>) -> char {
    let c = if c.is_ascii() { c } else { position.unwrap_or(c) };
    c.to_lowercase().next().unwrap_or(c)
}

/// The signs on the keys of a Mac, in the words of other keyboards.
pub(crate) fn in_words(text: &str) -> String {
    [("⌘ G", "Ctrl+G"), ("⌘", "Ctrl"), ("⌥", "Alt"), ("⇧", "Shift")].iter().fold(text.into(), |t, (sign, word)| t.replace(sign, word))
}

impl std::fmt::Display for Shortcut {
    /// macOS notation: `⇧⌘S`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mac = innards_host::has_command_key();
        for (on, sym, word) in [
            (self.mods.ctrl, "⌃", "Ctrl+"),
            (self.mods.alt, "⌥", "Alt+"),
            (self.mods.shift, "⇧", "Shift+"),
            (self.mods.cmd, "⌘", "Ctrl+"),
        ] {
            if on {
                f.write_str(if mac { sym } else { word })?;
            }
        }
        match self.key {
            Key::Char(c) => write!(f, "{}", c.to_uppercase()),
            Key::F(n) => write!(f, "F{n}"),
            k => f.write_str(NAMED.iter().find(|n| n.1 == k).map_or("", |n| n.2)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_parse_print_match() {
        let s = Shortcut::parse("cmd+shift+s").unwrap();
        assert!(s.mods.cmd && s.mods.shift && s.key == Key::Char('s'));
        if cfg!(target_os = "macos") {
            assert_eq!(s.to_string(), "⇧⌘S");
        }
        let e = KeyEvent {
            key: Key::Char('s'),
            pressed: true,
            repeat: false,
            mods: s.mods,
            position: None,
        };
        assert!(s.matches(&e));
        assert!(!s.matches(&KeyEvent {
            mods: Mods::NONE,
            ..e
        }));
        assert_eq!(latin('я', Some('z')), 'z');
        assert_eq!((latin('S', Some('o')), latin('§', None), latin('.', Some('e'))), ('s', '§', '.'));
        assert_eq!(in_words("⌥-click, or ⌘ G and ⇧ or ⌘"), "Alt-click, or Ctrl+G and Shift or Ctrl");
        assert_eq!(Shortcut::parse("f12").unwrap().key, Key::F(12));
        assert!(Shortcut::parse("cmd+wat").is_none());
    }
}
