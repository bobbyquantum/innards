//! The command palette, and the fuzzy matching behind it.

use crate::geom::{Rect, rect, vec2};
use crate::gfx::{Align, Icon, TextStyle};
use crate::theme;
use crate::ui::{CommandInfo, Id, Key, Sense, Ui};
use crate::widgets::scroll::{ScrollArea, list};
use crate::widgets::text_field::TextField;

/// How well `query` matches `text`, and which characters matched. All of
/// its characters must appear in order; starts of words and runs count more.
pub fn fuzzy(query: &str, text: &str) -> Option<(i32, Vec<usize>)> {
    let t: Vec<char> = text.chars().collect();
    let q: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    if q.is_empty() {
        return Some((0, Vec::new()));
    }
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let word_start = |i: usize| {
        i == 0 || !t[i - 1].is_alphanumeric() || (t[i].is_uppercase() && t[i - 1].is_lowercase())
    };
    // Among equals, short names first.
    let rank = |score: i32| score * 8 - (t.len() as i32).min(60) / 4;
    // What was typed, in one piece at the start of a word, beats any
    // scattered letters.
    let whole: Vec<char> = query.trim().chars().map(lower).collect();
    let starts = |i: &usize| word_start(*i) && t[*i..].iter().zip(&whole).all(|(a, b)| lower(*a) == *b);
    if whole.len() > 1
        && let Some(i) = (0..(t.len() + 1).saturating_sub(whole.len())).find(starts)
    {
        let score = 14 * whole.len() as i32 - (i as i32).min(6);
        return Some((rank(score), (i..i + whole.len()).collect()));
    }
    // best[i] = best score of matching q[..=j] with q[j] at t[i].
    const NO: i32 = i32::MIN / 2;
    let mut from: Vec<Vec<usize>> = Vec::with_capacity(q.len());
    let mut best = vec![NO; t.len()];
    for (j, c) in q.iter().enumerate() {
        let mut next = vec![NO; t.len()];
        let mut back = vec![0; t.len()];
        let mut lead = (NO, 0);
        for i in 0..t.len() {
            if i > 0 && best[i - 1] > lead.0 {
                lead = (best[i - 1], i - 1);
            }
            if lower(t[i]) != *c {
                continue;
            }
            let here = 1 + if word_start(i) { 8 } else { 0 };
            if j == 0 {
                next[i] = here - (i as i32).min(6);
                continue;
            }
            let run = if i > 0 { best[i - 1] + 5 } else { NO };
            let (score, prev) = if run >= lead.0 {
                (run, i.wrapping_sub(1))
            } else {
                lead
            };
            if score > NO / 2 {
                next[i] = score + here;
                back[i] = prev;
            }
        }
        from.push(back);
        best = next;
    }
    let (mut i, score) = best
        .iter()
        .copied()
        .enumerate()
        .max_by_key(|(i, s)| (*s, std::cmp::Reverse(*i)))?;
    if score <= NO / 2 {
        return None;
    }
    let mut hits = vec![0; q.len()];
    for j in (0..q.len()).rev() {
        hits[j] = i;
        i = from[j][i];
    }
    Some((rank(score), hits))
}

/// Something to pick besides the commands: devices, presets, tracks.
#[derive(Clone, Debug)]
pub struct PaletteItem {
    pub name: String,
    pub category: String,
    pub icon: Option<Icon>,
    /// Other words that find it, the best first; not shown.
    pub also: String,
}

/// ⌘K: do anything by name.
///
/// ```no_run
/// # use innards_ui::*;
/// # use innards_ui::widgets::*;
/// # fn demo(ui: &mut Ui, devices: &[PaletteItem]) {
/// if ui.command(Command::new("Command palette").shortcut("cmd+k").hidden()) {
///     Palette::open(ui);
/// }
/// // Lists everything declared with `ui.command` plus these:
/// if let Some(i) = Palette::show(ui, devices) {
///     println!("add {}", devices[i].name);
/// }
/// # }
/// ```
pub struct Palette;

#[derive(Default)]
struct State {
    query: String,
    current: usize,
    moved: bool,
}

struct Hit {
    /// Index into the extra items, or a command.
    source: Result<usize, CommandInfo>,
    name: String,
    category: String,
    icon: Option<Icon>,
    keys: String,
    score: i32,
    marks: Vec<usize>,
}

const ROW: f32 = 34.0;
/// The column of shortcuts.
const KEYS_W: f32 = 56.0;

impl Palette {
    fn id() -> Id {
        Id::new("command palette")
    }

    pub fn open(ui: &mut Ui) {
        let id = Self::id();
        *ui.state::<State>(id) = State::default();
        ui.open_modal(id);
    }
    pub fn is_open(ui: &Ui) -> bool {
        ui.is_open(Self::id())
    }

    /// Show it if open. Returns the index of a picked extra item; picked
    /// commands make their [`Ui::command`] return true instead.
    pub fn show(ui: &mut Ui, extra: &[PaletteItem]) -> Option<usize> {
        let id = Self::id();
        if !ui.is_open(id) {
            return None;
        }
        let mut s = std::mem::take(ui.state::<State>(id));
        let hits = search(&s.query, ui.commands(), extra);
        let rows = hits.len().clamp(1, 9);
        let size = vec2(600.0, 58.0 + rows as f32 * ROW + 8.0);
        let top = ui.window().h * 0.18;
        let picked = ui.modal_plate(id, size, Some(top), |ui, r| {
            let mut inner = r;
            let head = inner.take_top(52.0).inset_xy(18.0, 0.0);
            let field = TextField::with_id(id.with("query"))
                .bare()
                .keep_focus()
                .icon(Icon::Search)
                .placeholder("Do anything")
                .style(theme::body().size(theme::T_TITLE));
            ui.set_focus(id.with("query"));
            // The field would use the arrow keys.
            let step = arrows(ui);
            let f = field.show(ui, head, &mut s.query);
            let hair = ui.p.hair();
            ui.p.hline(r.x, r.right(), inner.y, hair, theme::BONE_FAINT.alpha(0.5));
            inner.take_top(6.0);
            inner.take_bottom(6.0);
            if f.changed() {
                s.current = 0;
                s.moved = true;
                ui.request_redraw();
            }
            let n = hits.len();
            if n == 0 {
                let text = format!("Nothing is called “{}”", s.query.trim());
                let st = theme::body().color(theme::BONE_DIM);
                ui.p.text_in(inner.inset_xy(18.0, 0.0), Align::Left, &text, &st);
                return None;
            }
            if step != 0 {
                s.current = (s.current as i32 + step).rem_euclid(n as i32) as usize;
                s.moved = true;
            }
            s.current = s.current.min(n - 1);
            let mut picked = f.submitted().then_some(s.current);
            let show =
                std::mem::take(&mut s.moved).then(|| rect(0.0, ROW * s.current as f32, 1.0, ROW));
            let area = ScrollArea::new("palette rows").scroll_to(show);
            list(ui, area, inner.inset_xy(6.0, 0.0), n, ROW, |ui, i, row| {
                let resp = ui.interact(ui.id("row"), row, Sense::CLICK);
                ui.name(&hits[i].name, row);
                if resp.hovered && ui.pointer_moved() {
                    s.current = i;
                }
                draw_hit(ui, row, &hits[i], i == s.current, &hits, i);
                if resp.clicked {
                    picked = Some(i);
                }
            });
            picked
        });
        *ui.state::<State>(id) = s;
        let hit = hits.into_iter().nth(picked.flatten()?)?;
        ui.close_popup(id);
        ui.clear_focus();
        match hit.source {
            Ok(i) => Some(i),
            Err(c) => {
                ui.invoke(c.id);
                None
            }
        }
    }
}

fn arrows(ui: &mut Ui) -> i32 {
    let mut step = 0;
    for (key, d) in [(Key::Down, 1), (Key::Up, -1)] {
        if ui.take_raw_key(key) {
            step += d;
        }
    }
    step
}

fn search(query: &str, commands: &[CommandInfo], extra: &[PaletteItem]) -> Vec<Hit> {
    let from_commands = commands.iter().map(|c| Hit {
        source: Err(c.clone()),
        name: c.name.clone(),
        category: c.category.clone(),
        icon: c.icon,
        keys: c.shortcut.map(|s| s.to_string()).unwrap_or_default(),
        score: 0,
        marks: Vec::new(),
    });
    let other = |h: &Hit| h.source.as_ref().ok().and_then(|i| by_another_name(query, &extra[*i].also));
    let from_extra = extra.iter().enumerate().map(|(i, e)| Hit {
        source: Ok(i),
        name: e.name.clone(),
        category: e.category.clone(),
        icon: e.icon,
        keys: String::new(),
        score: 0,
        marks: Vec::new(),
    });
    let mut hits: Vec<Hit> = from_commands
        .chain(from_extra)
        .filter_map(|mut h| {
            let (named, other) = (fuzzy(query, &h.name), other(&h));
            if let Some((score, marks)) = named.filter(|n| other.is_none_or(|o| n.0 >= o)) {
                (h.score, h.marks) = (score, marks);
            } else if let Some(score) = other {
                h.score = score;
            } else {
                // "file save" also finds "Save" in "File".
                let both = format!("{} {}", h.category, h.name);
                h.score = fuzzy(query, &both)?.0 - 40;
            }
            Some(h)
        })
        .collect();
    if !query.trim().is_empty() {
        hits.sort_by_key(|h| -h.score);
    }
    hits
}

/// All of the query, at the start of one of the other words: nearly as good
/// as the name, the further back the less.
pub fn by_another_name(query: &str, also: &str) -> Option<i32> {
    let q = query.trim().to_lowercase();
    if q.chars().count() < 2 {
        return None;
    }
    let at = also.split(' ').position(|w| w.starts_with(&q))? as i32;
    Some((14 * q.chars().count() as i32 - 4) * 8 - 16 * at)
}

fn draw_hit(ui: &mut Ui, r: Rect, h: &Hit, current: bool, all: &[Hit], i: usize) {
    if current {
        ui.p.fill(r, theme::R_CONTROL, theme::BONE.alpha(0.10));
        let mark = rect(r.x, r.y + 9.0, 2.0, r.h - 18.0);
        ui.p.fill(mark, 1.0, theme::DYE);
    }
    let mut x = r.inset_xy(14.0, 0.0);
    let lead = x.take_left(26.0);
    let dim = if current {
        theme::BONE
    } else {
        theme::BONE_DIM
    };
    if let Some(icon) = h.icon {
        ui.p.icon(icon, vec2(lead.x + 8.0, lead.center().y), 16.0, dim);
    }
    // Fingers have no shortcuts.
    if !ui.is_touch() {
        let keys = x.take_right(KEYS_W);
        ui.p.text_in(keys, Align::Right, &h.keys, &theme::small().color(dim));
    }
    // The category only where it changes, like headings.
    if i == 0 || all[i - 1].category != h.category || current {
        let w =
            ui.p.text_in(x, Align::Right, &h.category, &theme::engraved());
        x.take_right(w + 14.0);
    }
    if h.marks.is_empty() {
        // Found by its category.
        let quiet = h.score != 0 && !current;
        let c = theme::BONE.alpha(if quiet { 0.72 } else { 1.0 });
        ui.p.text_in(x, Align::Left, &h.name, &theme::body().color(c));
    } else {
        marked_text(ui, x, &h.name, &h.marks, &theme::body());
    }
}

/// Text with the matched characters set off.
fn marked_text(ui: &mut Ui, r: Rect, text: &str, marks: &[usize], style: &TextStyle) {
    let xs = ui.p.caret_positions(text, style);
    let y = ui.p.baseline_in(r, style);
    let rest = style.color(theme::BONE.alpha(0.72));
    let hit = style.color(crate::Color::WHITE);
    ui.p.with_clip(r, 0.0, |p| {
        for (i, c) in text.chars().enumerate() {
            let marked = marks.contains(&i);
            let mut buf = [0; 4];
            let st = if marked { &hit } else { &rest };
            p.text(r.x + xs[i], y, c.encode_utf8(&mut buf), st);
            if marked {
                p.fill(
                    rect(r.x + xs[i], y + 3.0, xs[i + 1] - xs[i], 1.0),
                    0.0,
                    theme::DYE,
                );
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_prefers_words_and_runs() {
        let score = |q, t| fuzzy(q, t).map(|m| m.0);
        assert!(score("rev", "Reverb") > score("rev", "Forever"));
        assert!(score("ad", "Add device") > score("ad", "Load"));
        assert!(score("sp", "Save project") > score("sp", "Display"));
        assert!(score("warm", "low, warm coil") > score("warm", "warehouse (metal)"));
        assert_eq!(score("xyz", "Save"), None);
        assert_eq!(fuzzy("sp", "Save project").unwrap().1, vec![0, 5]);
        assert_eq!(fuzzy("", "x").unwrap(), (0, vec![]));
    }
}
