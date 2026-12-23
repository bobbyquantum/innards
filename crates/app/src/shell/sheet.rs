//! The sheet with all shortcuts, opened with `?`.

use innards_ui::theme;
use innards_ui::{Align, Command, Rect, Ui, vec2};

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
/// Headings in reading order; others follow.
const ORDER: [&str; 6] = ["Transport", "File", "Edit", "Track", "View", "App"];

const LINE: f32 = 23.0;
const HEAD: f32 = 34.0;

struct Group {
    name: String,
    /// Things to do with the hand rather than keys.
    gestures: bool,
    /// Key and what it does.
    lines: Vec<(String, String)>,
}

fn groups(ui: &Ui) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for c in ui.commands() {
        let Some(s) = &c.shortcut else { continue };
        let name = if c.category.is_empty() { "Here" } else { &c.category };
        let line = (s.to_string(), c.name.clone());
        match out.iter_mut().find(|g| g.name == name) {
            Some(g) => g.lines.push(line),
            None => out.push(Group { name: name.into(), gestures: false, lines: vec![line] }),
        }
    }
    let place = |g: &Group| ORDER.iter().position(|o| *o == g.name).unwrap_or(ORDER.len());
    out.sort_by_key(place);
    let mouse = GESTURES.iter().map(|(k, t)| (k.to_string(), t.to_string())).collect();
    out.push(Group { name: "Mouse and trackpad".into(), gestures: true, lines: mouse });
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
        let n = if size.x > 860.0 { 3 } else { 2 };
        let columns = if open { columns(groups(ui), n) } else { Vec::new() };
        let tall = |c: &Vec<Group>| c.iter().map(|g| HEAD + LINE * g.lines.len() as f32).sum::<f32>();
        let content = columns.iter().map(tall).fold(0.0, f32::max);
        let size = vec2(size.x, (content + 86.0).min(w.h - 40.0));
        let again = ui.modal("Keyboard shortcuts", size, &mut open, |ui, r| {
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
        for (key, what) in &g.lines {
            let mut line = r.take_top(LINE);
            if g.gestures {
                let w = ui.p.text_in(line, Align::Left, key, &theme::small().color(theme::BONE));
                line.take_left((w + 10.0).max(126.0));
                let what = ui.p.ellipsize(what, &theme::small(), line.w);
                ui.p.text_in(line, Align::Left, &what, &theme::small().color(theme::BONE_DIM));
                continue;
            }
            let mut keys = line.take_right(58.0);
            let st = theme::small().size(11.0);
            let w = (ui.p.text_width(key, &st) + 10.0).max(18.0);
            keys.x = keys.right() - w;
            key_cap(ui, keys, key);
            let what = ui.p.ellipsize(what, &theme::body(), line.w);
            ui.p.text_in(line, Align::Left, &what, &theme::body().size(12.5));
        }
        r.skip_top(4.0);
    }
}
