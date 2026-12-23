//! Where everything goes on a faceplate. Sections are dealt into columns of
//! the given height so that the plate gets as narrow as its content allows;
//! what is left over goes to the pictures, and then to the view of the
//! wiring.

use innards_engine::{Curve, ParamSpec, View};
use innards_ui::{Rect, Ui, Vec2, rect, theme, vec2};

use super::anatomy::{Anatomy, Section};

/// Around the sections and between columns.
const PAD: f32 = 12.0;
const GAP: f32 = 16.0;
/// Between sections in a column, and between rows of controls.
const SECTION_GAP: f32 = 12.0;
const ROW_GAP: f32 = 6.0;
const TITLE: f32 = 18.0;
const LABEL: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Knob,
    /// A knob that is written as a number under its name.
    Number,
    Switch,
    Segmented,
    Dropdown,
    /// All names at once, as big buttons.
    Choice { columns: usize },
}

#[derive(Clone, Debug)]
pub struct Item {
    /// Index into the knobs of the patch.
    pub param: usize,
    pub control: Control,
    pub at: Rect,
}

#[derive(Clone, Debug)]
pub struct Placed {
    /// Index into the anatomy's sections.
    pub section: usize,
    pub at: Rect,
    pub title: Option<Rect>,
    pub display: Option<Rect>,
    pub items: Vec<Item>,
}

/// Everything relative to the top left of the plate's body.
#[derive(Clone, Debug)]
pub struct Plan {
    pub w: f32,
    pub h: f32,
    pub sections: Vec<Placed>,
    /// Edges between columns.
    pub rules: Vec<f32>,
    /// The boxes of the wiring beneath.
    pub boxes: Vec<Vec2>,
}

/// Controls that stay together: a knob, or small ones stacked as high.
struct Group {
    w: f32,
    h: f32,
    items: Vec<(usize, Control, f32, f32)>,
}

struct Measured {
    groups: Vec<Group>,
    /// Smallest size of the picture.
    display: Option<[f32; 2]>,
}

pub fn knob_size(full: bool) -> f32 {
    if full { 50.0 } else { 40.0 }
}

pub fn is_note(s: &ParamSpec) -> bool {
    s.curve == Curve::Steps && s.choices.is_empty() && s.name.contains("note") && s.max > 40.0
}

fn control(ui: &mut Ui, s: &ParamSpec, full: bool) -> (Control, f32, f32) {
    let label = ui.p.text_width(&s.name, &theme::engraved());
    let strong = theme::strong().size(theme::T_SMALL);
    match s.curve {
        Curve::Switch => {
            let w = ui.p.text_width(&s.name, &theme::body().size(12.5));
            (Control::Switch, w + 48.0, 24.0)
        }
        Curve::Steps if !s.choices.is_empty() => {
            let widest = s.choices.iter().map(|c| ui.p.text_width(c, &strong)).fold(0.0, f32::max);
            let n = s.choices.len();
            let row = n as f32 * (widest + 14.0) + 4.0;
            if n <= 4 && row <= 190.0 {
                (Control::Segmented, row.max(label + 6.0), LABEL + 22.0)
            } else {
                (Control::Dropdown, (widest + 54.0).clamp(84.0, 176.0).max(label + 6.0), LABEL + 22.0)
            }
        }
        _ => {
            let d = knob_size(full);
            (Control::Knob, (label + 14.0).max(d + if full { 20.0 } else { 14.0 }), d + 18.0)
        }
    }
}

fn groups(ui: &mut Ui, a: &Anatomy, params: &[usize], full: bool) -> Vec<Group> {
    let tall = knob_size(full) + 18.0;
    let mut out: Vec<Group> = Vec::new();
    for &i in params {
        let (c, w, h) = control(ui, &a.specs[i], full);
        let small = c != Control::Knob;
        if let Some(g) = out.last_mut()
            && small
            && g.items.iter().all(|i| i.1 != Control::Knob)
            && g.h + 2.0 + h <= tall + 2.0
        {
            g.items.push((i, c, g.h + 2.0, h));
            g.w = g.w.max(w);
            g.h += 2.0 + h;
            continue;
        }
        out.push(Group { w, h, items: vec![(i, c, 0.0, h)] });
    }
    // Columns that line up, unless one is much wider.
    let knob = |g: &Group| g.items[0].1 == Control::Knob;
    let widest = out.iter().filter(|g| knob(g)).map(|g| g.w).fold(0.0, f32::max);
    for g in out.iter_mut().filter(|g| knob(g)) {
        if widest <= g.w * 1.6 {
            g.w = widest;
        }
    }
    out
}

fn measure(ui: &mut Ui, a: &Anatomy, s: &Section, full: bool) -> Measured {
    let k = if full { 1.45 } else { 1.0 };
    let size = |w: f32, h: f32| Some([w * (1.0 + (k - 1.0) * 0.6), h * k]);
    let mut params = &s.params[..];
    let display = match s.view {
        View::Knobs => None,
        View::Selector => {
            let first = params.first().filter(|i| !a.specs[**i].choices.is_empty());
            first.map(|i| {
                params = &params[1..];
                let (columns, w) = choice_columns(ui, &a.specs[*i], full);
                let rows = a.specs[*i].choices.len().div_ceil(columns) as f32;
                [columns as f32 * w, rows * if full { 34.0 } else { 28.0 } + TITLE]
            })
        }
        View::Envelope => size(240.0, 76.0),
        View::Filter => size(176.0, 84.0),
        View::Scope => size(150.0, 72.0),
        View::Spectrum => size(190.0, 80.0),
        View::Eq => size(270.0, 104.0),
        View::Reduction => size(196.0, 84.0),
        View::Pitch => size(210.0, 92.0),
        View::Sample => size(230.0, 84.0),
        View::Pads => size(190.0, 128.0),
        View::Grains => size(176.0, 80.0),
        View::Steps => size(220.0, 84.0),
        View::Bands => size(190.0, 80.0),
        View::Circuit => size(230.0, 118.0),
        View::Space => size(176.0, 78.0),
        View::Voice => size(150.0, 84.0),
    };
    let mut g = groups(ui, a, params, full);
    // The envelope is drawn by hand; its numbers only need to be readable.
    if s.view == View::Envelope && !full {
        let mut number = |i: &usize| {
            let name = a.specs[*i].name.rsplit(' ').next().unwrap_or_default();
            let w = (ui.p.text_width(name, &theme::engraved()) + 12.0).max(60.0);
            Group { w, h: 30.0, items: vec![(*i, Control::Number, 0.0, 30.0)] }
        };
        g = params.iter().take(4).map(&mut number).collect();
        g.extend(groups(ui, a, &params[params.len().min(4)..], full));
    }
    Measured { groups: g, display }
}

fn choice_columns(ui: &mut Ui, s: &ParamSpec, full: bool) -> (usize, f32) {
    let st = theme::strong().size(12.5);
    let widest = s.choices.iter().map(|c| ui.p.text_width(c, &st)).fold(40.0, f32::max);
    let n = s.choices.len();
    let columns = match n {
        0..=3 => 1,
        4 if !full => 1,
        _ => 2,
    };
    (columns, widest + 26.0)
}

/// Split the groups into rows no wider than `w`; `None` if one doesn't fit.
fn rows(m: &Measured, w: f32) -> Option<Vec<std::ops::Range<usize>>> {
    let mut out = Vec::new();
    let (mut from, mut x) = (0, 0.0);
    for (i, g) in m.groups.iter().enumerate() {
        if g.w > w {
            return None;
        }
        if x + g.w > w + 0.5 && i > from {
            out.push(from..i);
            (from, x) = (i, 0.0);
        }
        x += g.w;
    }
    if from < m.groups.len() {
        out.push(from..m.groups.len());
    }
    Some(out)
}

fn row_h(m: &Measured, r: &std::ops::Range<usize>) -> f32 {
    m.groups[r.clone()].iter().map(|g| g.h).fold(0.0, f32::max)
}

fn height(m: &Measured, w: f32) -> Option<f32> {
    if m.display.is_some_and(|d| d[0] > w) {
        return None;
    }
    let rows = rows(m, w)?;
    let knobs = rows_h(m, &rows);
    let picture = m.display.map_or(TITLE, |d| d[1] + if rows.is_empty() { 0.0 } else { 8.0 });
    Some(picture + knobs)
}

/// Between a picture and controls beside it.
const BESIDE: f32 = 14.0;

/// Width of a section and of its controls when they stand beside the picture,
/// because below it they would leave a plate this low.
fn beside(m: &Measured, room: f32) -> Option<(f32, f32)> {
    let d = m.display.filter(|_| !m.groups.is_empty())?;
    let fits = |w: &f32| rows(m, *w).is_some_and(|r| rows_h(m, &r) <= room);
    let w = (0..120).map(|i| 54.0 + 6.0 * i as f32).find(fits)?;
    Some((d[0] + BESIDE + w, w))
}

fn rows_h(m: &Measured, rows: &[std::ops::Range<usize>]) -> f32 {
    rows.iter().map(|r| row_h(m, r)).sum::<f32>() + ROW_GAP * rows.len().saturating_sub(1) as f32
}

/// No plate is lower than this, below its header.
const LOWEST: f32 = 200.0;

/// Lay a plate out for a body `h` high and at least `least` wide.
pub fn plan(ui: &mut Ui, a: &Anatomy, h: f32, full: bool, least: f32) -> Plan {
    let m: Vec<Measured> = a.sections.iter().map(|s| measure(ui, a, s, full)).collect();
    let n = m.len();
    let room = h - PAD * 2.0;
    const STEP: f32 = 6.0;
    let widths: Vec<f32> = (0..180).map(|i| 54.0 + STEP * i as f32).collect();
    let need: Vec<Vec<Option<f32>>> = m.iter().map(|m| widths.iter().map(|w| height(m, *w)).collect()).collect();
    // Narrowest column holding sections i..j.
    let column = |i: usize, j: usize| -> Option<f32> {
        let gaps = SECTION_GAP * (j - i - 1) as f32;
        (0..widths.len())
            .find(|&k| need[i..j].iter().map(|n| n[k]).sum::<Option<f32>>().is_some_and(|s| s + gaps <= room))
            .map(|k| widths[k])
    };
    // best[j]: least width for the first j sections and where the last
    // column starts. A section too high for the plate gets its own column.
    let mut best: Vec<(f32, usize, f32)> = vec![(0.0, 0, 0.0)];
    for j in 1..=n {
        let mut b = (f32::MAX, j - 1, 200.0);
        for i in 0..j {
            let w = match column(i, j) {
                Some(w) => w,
                None if i + 1 == j => match beside(&m[i], room) {
                    Some((w, _)) => w,
                    None => m[i].display.map_or(300.0, |d| d[0].max(300.0)),
                },
                None => continue,
            };
            let total = best[i].0 + w + GAP;
            if total < b.0 {
                b = (total, i, w);
            }
        }
        best.push(b);
    }
    let mut columns = Vec::new();
    let mut j = n;
    while j > 0 {
        let (_, i, w) = best[j];
        columns.push((i, j, w));
        j = i;
    }
    columns.reverse();
    let count = columns.len().max(1) as f32;
    let total = columns.iter().map(|c| c.2).sum::<f32>() + GAP * (count - 1.0) + PAD * 2.0;
    let extra = (least - total).max(0.0) / count;

    let mut x = PAD;
    let mut out = Plan { w: total.max(least), h, sections: Vec::new(), rules: Vec::new(), boxes: Vec::new() };
    for (i, j, w) in columns {
        let w = w + extra;
        if x > PAD {
            out.rules.push(x - GAP * 0.5);
        }
        deal(&m, i..j, rect(x, PAD, w, room), &mut out.sections);
        x += w + GAP;
    }
    // In the dock plates share one height; with more room around they end
    // where their content does.
    let used = out.sections.iter().map(|s| s.at.bottom()).fold(0.0, f32::max) + PAD;
    out.h = if full { used.max(LOWEST).min(h) } else { h };
    let taken = out.taken(full);
    out.boxes = a.wiring.arrange(vec2(out.w, out.h), &taken);
    out
}

/// Place the sections of one column.
fn deal(m: &[Measured], range: std::ops::Range<usize>, r: Rect, out: &mut Vec<Placed>) {
    let first = range.start;
    if range.len() == 1
        && height(&m[first], r.w).is_none_or(|h| h > r.h + 0.5)
        && let Some((_, w)) = beside(&m[first], r.h)
    {
        let s = &m[first];
        let rows = rows(s, w).unwrap_or_default();
        let y = r.y + ((r.h - rows_h(s, &rows)) * 0.5).max(0.0);
        let mut items = Vec::new();
        controls(s, &rows, rect(r.right() - w, y, w, 0.0), 0.0, &mut items);
        let display = Some(rect(r.x, r.y, r.w - w - BESIDE, r.h));
        out.push(Placed { section: first, at: r, title: None, display, items });
        return;
    }
    let used: f32 = range.clone().filter_map(|i| height(&m[i], r.w)).sum::<f32>();
    let mut spare = (r.h - used - SECTION_GAP * (range.len() - 1) as f32).max(0.0);
    let pictures = range.clone().filter(|i| m[*i].display.is_some()).count();
    let grow = if pictures > 0 { spare / pictures as f32 } else { 0.0 };
    let mut y = r.y;
    let gaps: usize = range.clone().filter_map(|i| rows(&m[i], r.w)).map(|r| r.len().saturating_sub(1)).sum();
    // Pictures shouldn't get taller than wide.
    let grown = |i: usize| {
        m[i].display.map(|d| if d[1] > r.w { d[1] } else { (d[1] + grow).min(r.w * 0.82).max(d[1]) })
    };
    spare -= range.clone().filter_map(|i| Some(grown(i)? - m[i].display?[1])).sum::<f32>();
    let loose = (spare / (gaps + range.len()).max(1) as f32).clamp(0.0, 12.0);
    for i in range {
        let top = y;
        let s = &m[i];
        let title = s.display.is_none().then(|| rect(r.x, y, r.w, TITLE));
        let display = grown(i).map(|h| rect(r.x, y, r.w, h));
        let rows = rows(s, r.w).unwrap_or_default();
        y += display.map_or(TITLE, |d| d.h + if rows.is_empty() { 0.0 } else { 8.0 });
        let mut items = Vec::new();
        y = controls(s, &rows, rect(r.x, y, r.w, 0.0), loose, &mut items);
        out.push(Placed { section: i, at: rect(r.x, top, r.w, y - top), title, display, items });
        y += SECTION_GAP + loose;
    }
}

/// Rows of controls from the top of `r` down; returns where they end.
fn controls(s: &Measured, rows: &[std::ops::Range<usize>], r: Rect, loose: f32, items: &mut Vec<Item>) -> f32 {
    let mut y = r.y;
    for (k, row) in rows.iter().enumerate() {
        let used: f32 = s.groups[row.clone()].iter().map(|g| g.w).sum();
        let n = row.len() as f32;
        // A short last row keeps the pitch of the one above.
        let air = match k.checked_sub(1).map(|p| &rows[p]) {
            Some(above) if row.len() < above.len() => {
                let w: f32 = s.groups[above.clone()].iter().map(|g| g.w).sum();
                ((r.w - w) / above.len() as f32).min((r.w - used) / n)
            }
            _ => (r.w - used) / n,
        };
        let h = row_h(s, row);
        let mut x = r.x;
        for g in &s.groups[row.clone()] {
            let knob = matches!(g.items[0].1, Control::Knob | Control::Number);
            for (param, control, dy, ih) in &g.items {
                let pad = if knob { air } else { 0.0 };
                let cell = rect(x, y + (h - g.h) * 0.5 + dy, g.w + pad, *ih);
                // Leave a little between neighbours that fill their cell.
                let at = if knob { cell } else { rect(cell.x, cell.y, (g.w + air.min(24.0) - 8.0).max(g.w - 8.0), cell.h) };
                items.push(Item { param: *param, control: *control, at });
            }
            x += g.w + air;
        }
        y += h + if k + 1 < rows.len() { ROW_GAP + loose } else { 0.0 };
    }
    y
}

impl Plan {
    /// Where nothing beneath would be seen.
    fn taken(&self, full: bool) -> Vec<Rect> {
        let mut out = Vec::new();
        for s in &self.sections {
            out.extend(s.title.map(|t| rect(t.x, t.y, 70.0, 14.0)));
            out.extend(s.display);
            for i in &s.items {
                if i.control == Control::Knob {
                    let d = knob_size(full) + 4.0;
                    out.push(rect(i.at.center().x - d * 0.5, i.at.y - 2.0, d, d));
                    out.push(rect(i.at.x + 4.0, i.at.y + d, i.at.w - 8.0, 14.0));
                } else {
                    out.push(i.at);
                }
            }
        }
        out
    }

    /// Centre of every knob's dial, for the leads beneath.
    pub fn knobs(&self, count: usize, body: Rect, full: bool) -> Vec<Option<Vec2>> {
        let mut out = vec![None; count];
        for i in self.sections.iter().flat_map(|s| &s.items) {
            let r = i.at.translate(body.min());
            out[i.param] = Some(match i.control {
                Control::Knob => vec2(r.center().x, r.y + knob_size(full) * 0.5),
                Control::Switch => vec2(r.x + 13.0, r.center().y),
                _ => r.center(),
            });
        }
        out
    }
}
