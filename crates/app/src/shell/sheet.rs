//! The sheet with all shortcuts, opened with `?`.

use innards_ui::theme;
use innards_ui::{Align, Command, Rect, Shortcut, Ui, vec2};

use super::Shell;
use super::steps::key_cap;

/// What the mouse does, the same in every view.
const GESTURES: [(&str, &str); 7] = [
    ("Double-click", "Look inside"),
    ("Right-click", "What can be done with it"),
    ("Drag a knob", "Turn it; ⇧ for fine steps"),
    ("Double-click a value", "Type it"),
    ("Pinch, ⌘ scroll", "Zoom"),
    ("Two fingers", "Move around"),
    ("Drop a WAV file", "Import it there"),
];
/// The same for fingers.
const FINGERS: [(&str, &str); 10] = [
    ("Double-tap", "Look inside"),
    ("Hold", "What can be done with it"),
    ("Hold, then drag", "Move it"),
    ("Swipe", "Move around"),
    ("Drag a knob", "Turn it"),
    ("Pinch", "Zoom time"),
    ("Pinch upright", "Zoom height"),
    ("Two fingers", "Move and zoom at once"),
    ("Tap with two", "Undo"),
    ("Tap with three", "Redo"),
];
/// Headings in reading order; others follow.
const ORDER: [&str; 6] = ["Transport", "File", "Edit", "Track", "View", "App"];

const LINE: f32 = 23.0;
const HEAD: f32 = 34.0;

struct Group {
    name: String,
    /// Things to do with the hand rather than keys.
    gestures: bool,
    lines: Vec<Line>,
}

struct Line {
    key: String,
    does: String,
    /// Not at the moment, e.g. because nothing is selected.
    off: bool,
}

/// Those that no command stands for.
fn always() -> [Line; 2] {
    let line = |key: &str, does: &str| Line { key: Shortcut::parse(key).map_or(String::new(), |s| s.to_string()), does: does.into(), off: false };
    [line("cmd+k", "Find any command"), line("escape", "Back, or up one level")]
}

fn groups(ui: &Ui) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for (c, on) in ui.all_commands() {
        let Some(s) = &c.shortcut else { continue };
        let name = if c.category.is_empty() { "Here" } else { &c.category };
        let line = Line { key: s.to_string(), does: c.name.clone(), off: !on };
        match out.iter_mut().find(|g| g.name == name) {
            Some(g) => g.lines.push(line),
            None => out.push(Group { name: name.into(), gestures: false, lines: vec![line] }),
        }
    }
    if out.iter().all(|g| g.name != "App") {
        out.push(Group { name: "App".into(), gestures: false, lines: Vec::new() });
    }
    if let Some(g) = out.iter_mut().find(|g| g.name == "App") {
        g.lines.splice(0..0, always());
    }
    let place = |g: &Group| ORDER.iter().position(|o| *o == g.name).unwrap_or(ORDER.len());
    out.sort_by_key(place);
    let hands = |all: &[(&str, &str)]| all.iter().map(|(k, t)| Line { key: ui.hands(k).into(), does: ui.hands(t).into(), off: false }).collect();
    if ui.is_touch() {
        out.insert(0, Group { name: "Fingers".into(), gestures: true, lines: hands(&FINGERS) });
    } else {
        out.push(Group { name: "Mouse and trackpad".into(), gestures: true, lines: hands(&GESTURES) });
    }
    out
}

/// Distribute the groups over `n` columns of about equal height, in order.
fn columns(all: Vec<Group>, n: usize) -> Vec<Vec<Group>> {
    let height = |g: &Group| HEAD + LINE * g.lines.len() as f32;
    let total: f32 = all.iter().map(height).sum();
    let mut out: Vec<Vec<Group>> = (0..n).map(|_| Vec::new()).collect();
    let mut y = 0.0;
    for g in all {
        let mid = y + height(&g) / 2.0;
        y += height(&g);
        out[((mid / total * n as f32) as usize).min(n - 1)].push(g);
    }
    out
}

impl Shell {
    pub(super) fn sheet(&mut self, ui: &mut Ui) {
        let mut open = self.dialogs.sheet_open;
        let w = ui.window();
        let size = vec2((w.w - 60.0).min(980.0), 0.0);
        let n = match size.x {
            x if x > 860.0 => 3,
            x if x > 560.0 => 2,
            _ => 1,
        };
        let mut all = if open { groups(ui) } else { Vec::new() };
        if ui.is_touch() && self.shape != super::small::Shape::Full {
            // Phones have no keys.
            all.truncate(1);
        }
        let columns = columns(all, n);
        let tall = |c: &Vec<Group>| c.iter().map(|g| HEAD + LINE * g.lines.len() as f32).sum::<f32>();
        let content = columns.iter().map(tall).fold(0.0, f32::max);
        let size = vec2(size.x, (content + 86.0).min(w.h - 40.0));
        let title = if ui.is_touch() { "What fingers do" } else { "Keyboard shortcuts" };
        let again = ui.modal(title, size, &mut open, |ui, r| {
            let again = ui.command(Command::new("Close shortcuts").shortcut("?").hidden());
            let area = innards_ui::widgets::ScrollArea::new("shortcuts");
            area.show(ui, r, |ui, r| {
                const GAP: f32 = 30.0;
                let each = (r.w + GAP) / n as f32;
                for (i, c) in columns.iter().enumerate() {
                    let at = Rect { x: r.x + each * i as f32, w: each - GAP, ..r };
                    column(ui, at, c);
                }
                vec2(r.w, content)
            });
            again
        });
        self.dialogs.sheet_open = open && again != Some(true);
    }
}

fn column(ui: &mut Ui, mut r: Rect, groups: &[Group]) {
    r.h = f32::MAX;
    for g in groups {
        let head = r.take_top(HEAD - 8.0);
        ui.p.text_in(head, Align::Left, &g.name, &theme::engraved().color(theme::BONE_DIM));
        let hair = ui.p.hair();
        ui.p.hline(r.x, r.right(), head.bottom(), hair, theme::EDGE);
        r.skip_top(4.0);
        for Line { key, does: what, off } in &g.lines {
            let mut line = r.take_top(LINE);
            if g.gestures {
                let w = ui.p.text_in(line, Align::Left, key, &theme::small().color(theme::BONE));
                line.take_left((w + 10.0).max(126.0));
                let what = ui.p.ellipsize(what, &theme::small(), line.w);
                ui.p.text_in(line, Align::Left, &what, &theme::small().color(theme::BONE_DIM));
                continue;
            }
            let w = (ui.p.text_width(key, &theme::small().size(11.0)) + 10.0).max(18.0);
            // In words, as on other keyboards, they take more than usual.
            let mut keys = line.take_right(w.max(58.0));
            keys.x = keys.right() - w;
            ui.opacity(if *off { 0.45 } else { 1.0 }, |ui| {
                key_cap(ui, keys, key);
                let what = ui.p.ellipsize(what, &theme::body(), line.w);
                ui.p.text_in(line, Align::Left, &what, &theme::body().size(12.5));
            });
        }
        r.skip_top(4.0);
    }
}
