//! Named commands: shortcuts and the command palette from one declaration.

use crate::gfx::Icon;
use crate::ui::{Id, Key, KeyEvent, Shortcut, Ui};

/// Something the user can do by name or shortcut; see [`Ui::command`].
#[derive(Clone, Copy, Debug)]
pub struct Command<'a> {
    name: &'a str,
    category: &'a str,
    shortcut: Option<&'a str>,
    icon: Option<Icon>,
    enabled: bool,
    repeats: bool,
    hidden: bool,
}

impl<'a> Command<'a> {
    pub fn new(name: &'a str) -> Self {
        Self {
            name,
            category: "",
            shortcut: None,
            icon: None,
            enabled: true,
            repeats: false,
            hidden: false,
        }
    }
    /// Heading in the palette, e.g. "File".
    pub fn category(self, category: &'a str) -> Self {
        Self { category, ..self }
    }
    /// See [`Shortcut::parse`] for the notation.
    pub fn shortcut(self, shortcut: &'a str) -> Self {
        Self {
            shortcut: Some(shortcut),
            ..self
        }
    }
    pub fn icon(self, icon: Icon) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }
    pub fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }
    /// Holding the key repeats the command (nudging, zooming).
    pub fn repeats(self) -> Self {
        Self {
            repeats: true,
            ..self
        }
    }
    /// Not listed in the palette.
    pub fn hidden(self) -> Self {
        Self {
            hidden: true,
            ..self
        }
    }
}

/// A registered command as listed in the palette.
#[derive(Clone, Debug)]
pub struct CommandInfo {
    pub id: Id,
    pub name: String,
    pub category: String,
    pub shortcut: Option<Shortcut>,
    pub icon: Option<Icon>,
}

#[derive(Default)]
pub(super) struct Registry {
    building: Vec<CommandInfo>,
    listed: Vec<CommandInfo>,
    /// Those that can't be used now, and before how many of `listed` they
    /// were declared.
    building_off: Vec<(usize, CommandInfo)>,
    off: Vec<(usize, CommandInfo)>,
    hidden: Vec<Shortcut>,
    building_hidden: Vec<Shortcut>,
    invoked: Option<Id>,
    pending: Option<Id>,
}

impl Registry {
    pub fn begin(&mut self) {
        self.invoked = self.pending.take();
    }
    pub fn end(&mut self) {
        self.listed = std::mem::take(&mut self.building);
        self.hidden = std::mem::take(&mut self.building_hidden);
        self.off = std::mem::take(&mut self.building_off);
    }
    pub fn uses(&self, k: &KeyEvent) -> bool {
        let shown = self.listed.iter().filter_map(|c| c.shortcut.as_ref());
        shown.chain(&self.hidden).any(|s| s.matches(k))
    }
}

/// Shortcuts that belong to the text field while someone types.
fn is_editing(s: &Shortcut) -> bool {
    if !s.mods.cmd && !s.mods.ctrl {
        return true;
    }
    matches!(
        s.key,
        Key::Char('a' | 'c' | 'v' | 'x' | 'z')
            | Key::Left
            | Key::Right
            | Key::Up
            | Key::Down
            | Key::Backspace
            | Key::Delete
    )
}

impl Ui {
    /// Declare a command, every frame it is available. Returns true when it
    /// should run: its shortcut was pressed or it was picked in the palette.
    ///
    /// ```no_run
    /// # use innards_ui::*;
    /// # fn demo(ui: &mut Ui) {
    /// if ui.command(Command::new("Save project").category("File").shortcut("cmd+s")) {
    ///     // save
    /// }
    /// # }
    /// ```
    ///
    /// While text is being typed, plain keys and editing shortcuts go to the
    /// text field; while a dialog or popup is open, shortcuts only work for
    /// commands declared inside it.
    pub fn command(&mut self, c: Command) -> bool {
        if c.hidden && !c.enabled {
            return false;
        }
        let id = Id::new(("command", c.category, c.name));
        let shortcut = c.shortcut.and_then(|s| {
            let parsed = Shortcut::parse(s);
            debug_assert!(parsed.is_some(), "bad shortcut {s:?}");
            parsed
        });
        if !c.hidden {
            let info = CommandInfo {
                id,
                name: c.name.to_string(),
                category: c.category.to_string(),
                shortcut,
                icon: c.icon,
            };
            if !c.enabled {
                self.commands.building_off.push((self.commands.building.len(), info));
                return false;
            }
            self.commands.building.push(info);
        } else if let Some(s) = shortcut {
            self.commands.building_hidden.push(s);
        }
        if self.commands.invoked == Some(id) {
            return true;
        }
        let Some(s) = shortcut else { return false };
        if !self.keys_reach() || (self.is_typing() && is_editing(&s)) {
            return false;
        }
        let note = self.note_wanted;
        let digit = matches!(s.key, Key::Char(c) if c.is_ascii_digit() || note && ('a'..='g').contains(&c)) && !s.mods.any();
        if digit && self.digits_wanted.is_some() {
            return false;
        }
        let commands = &self.commands;
        let ours = |k: &KeyEvent| s.matches(k) || s.matches_digit(k) && !commands.uses(k);
        let hit = self
            .keys
            .iter_mut()
            .find(|(k, used)| !used && (c.repeats || !k.repeat) && ours(k));
        if let Some((_, used)) = hit {
            *used = true;
            self.request_redraw();
            return true;
        }
        false
    }

    /// The commands declared in the last frame that can be used.
    pub fn commands(&self) -> &[CommandInfo] {
        &self.commands.listed
    }
    /// All of them in the order they were declared, and whether they can be
    /// used.
    pub fn all_commands(&self) -> Vec<(&CommandInfo, bool)> {
        let mut off = self.commands.off.iter().peekable();
        let mut all = Vec::new();
        for (i, c) in self.commands.listed.iter().enumerate() {
            while let Some((_, o)) = off.next_if(|o| o.0 <= i) {
                all.push((o, false));
            }
            all.push((c, true));
        }
        all.extend(off.map(|(_, o)| (o, false)));
        all
    }
    /// Run a command as if its shortcut had been pressed, in the next frame.
    pub fn invoke(&mut self, id: Id) {
        self.commands.pending = Some(id);
        self.request_redraw();
    }
}
