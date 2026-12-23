//! Knobs, switches and lists of a faceplate, with automation and a menu.

use innards_engine::{Curve, ParamSpec, Unit as Quantity};
use innards_song::{NOTE_NAMES, Point, Target, proper_name};
use innards_ui::widgets::*;
use innards_ui::{Align, Edit, Icon, Paint, Placement, Rect, Response, Sense, Ui, rect, theme, vec2};

use super::Cx;
use super::layout::{Control, Item, is_note, knob_size};
use crate::desk::{Desk, Place};

pub fn range(s: &ParamSpec) -> ValueRange {
    match s.curve {
        Curve::Log if s.min > 0.0 => ValueRange::log(s.min, s.max),
        Curve::Log => ValueRange::power(s.min, s.max, 4.0),
        Curve::Steps | Curve::Switch => ValueRange::stepped(s.min, s.max, 1.0),
        Curve::Linear => ValueRange::linear(s.min, s.max),
    }
}

pub fn unit(s: &ParamSpec) -> Unit {
    match s.unit {
        Quantity::Percent => Unit::Percent,
        Quantity::Hz => Unit::Hz,
        Quantity::Seconds => Unit::Seconds,
        Quantity::Db => Unit::Db,
        Quantity::Semitones => Unit::Semitones,
        Quantity::Cents => Unit::Cents,
        Quantity::Ratio => Unit::Suffix(" : 1"),
        Quantity::Volts => Unit::Suffix(" V"),
        Quantity::Millis => Unit::Suffix(" ms"),
        Quantity::Metres => Unit::Suffix(" m"),
        Quantity::Ips => Unit::Suffix(" in/s"),
        Quantity::Beats => Unit::Suffix(" beats"),
        Quantity::None if s.curve == Curve::Steps => Unit::Count(""),
        Quantity::None => Unit::None,
    }
}

/// The value as people read it.
pub fn read(s: &ParamSpec, v: f32) -> String {
    if is_note(s) {
        let key = v.round().clamp(0.0, 127.0) as usize;
        return format!("{}{}", NOTE_NAMES[key % 12], key as i32 / 12 - 1);
    }
    if !s.choices.is_empty() || s.curve == Curve::Switch || s.unit == Quantity::Beats {
        return proper_name(&s.format(v));
    }
    unit(s).format(v)
}

/// Clear glass, so that the wiring never fights what stands on it.
pub fn clear(ui: &mut Ui, c: innards_ui::Vec2, radius: f32) {
    ui.p.circle(c, radius, Paint::radial(theme::PLATE.alpha(1.8), theme::PLATE.alpha(0.0), radius));
}

fn pill(ui: &mut Ui, r: Rect) {
    ui.p.fill(r, r.h * 0.5, theme::PLATE.alpha(0.82));
}

fn label(ui: &mut Ui, r: Rect, text: &str) {
    let w = ui.p.text_width(text, &theme::engraved());
    pill(ui, rect(r.x - 5.0, r.y, w + 10.0, 14.0));
    ui.p.text_in(rect(r.x, r.y, r.w, 13.0), Align::Left, text, &theme::engraved());
}

pub fn title(ui: &mut Ui, r: Rect, text: &str) {
    let w = ui.p.text_width(text, &theme::engraved().color(theme::BONE));
    pill(ui, rect(r.x - 5.0, r.y - 1.0, w + 10.0, 15.0));
    ui.p.text_in(rect(r.x, r.y, r.w, 13.0), Align::Left, text, &theme::engraved().color(theme::BONE.alpha(0.85)));
    let hair = ui.p.hair();
    if r.w - w > 24.0 {
        ui.p.hline(r.x + w + 10.0, r.right(), r.y + 6.5, hair, theme::EDGE);
    }
}

/// One control with everything around it.
pub fn show(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, item: &Item, r: Rect) {
    let i = item.param;
    let s = &cx.a.specs[i];
    let mut v = cx.values[i];
    let tip = s.doc.as_str();
    let (resp, edit) = match item.control {
        Control::Knob => {
            let d = knob_size(cx.full);
            clear(ui, vec2(r.center().x, r.y + d * 0.5), d * 0.8);
            let w = ui.p.text_width(&s.name, &theme::engraved()).max(40.0) + 10.0;
            pill(ui, Rect::from_center(vec2(r.center().x, r.y + d + 10.0), w, 15.0));
            let cell = r.centered(r.w - 12.0, r.h);
            let cell = rect(cell.x, r.y, cell.w, d + Knob::LABEL_H);
            let mut k = Knob::new(&s.name).range(range(s)).unit(unit(s)).default(s.default).hue(cx.hue).tip(tip);
            k = k.display(read(s, v));
            if let Some(a) = &cx.lanes[i] {
                k = k.mod_range(a.lo, a.hi);
                if let Some(now) = a.now {
                    k = k.modulated(now);
                }
            }
            let resp = k.show(ui, cell, &mut v);
            (resp, resp.edit)
        }
        Control::Number => {
            pill(ui, rect(r.x + 2.0, r.y, r.w - 4.0, r.h));
            ui.p.text_in(rect(r.x, r.y + 1.0, r.w, 12.0), Align::Center, short(&s.name), &theme::engraved());
            let f = NumberField::new(&s.name).range(range(s)).unit(unit(s)).default(s.default).tip(tip);
            let resp = f.align(Align::Center).show(ui, rect(r.x, r.y + 13.0, r.w, 17.0), &mut v);
            (resp, resp.edit)
        }
        Control::Switch => {
            pill(ui, rect(r.x - 4.0, r.y + 2.0, r.w + 4.0, r.h - 4.0));
            let mut on = v > 0.5;
            let resp = Switch::new(&s.name).hue(cx.hue).tip(tip).show(ui, r, &mut on);
            v = on as u8 as f32;
            (resp, resp.edit)
        }
        Control::Segmented | Control::Dropdown => {
            label(ui, r, &s.name);
            let names: Vec<String> = s.choices.iter().map(|c| proper_name(c)).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let mut chosen = (v - s.min).round().max(0.0) as usize;
            let body = rect(r.x, r.y + 14.0, r.w, 22.0);
            ui.p.fill(body, theme::R_CONTROL, theme::PLATE);
            let shown = if item.control == Control::Dropdown {
                Dropdown::new(&s.name).show(ui, body, &mut chosen, &names)
            } else {
                Segmented::new(&s.name).hue(cx.hue).show(ui, body, &mut chosen, &names)
            };
            v = s.min + chosen as f32;
            let head = ui.interact(ui.id((&s.name, "label")), rect(r.x, r.y, r.w, 14.0), Sense::CLICK);
            ui.name(&s.name, rect(r.x, r.y, r.w, 14.0));
            ui.tooltip(&head, || innards_ui::Tip::new(&s.name).value(read(s, v)).text(tip));
            (head, shown.edit)
        }
        Control::Choice { columns } => {
            let n = s.choices.len();
            let count = n.div_ceil(columns);
            let mut edit = Edit::NONE;
            for (k, name) in s.choices.iter().enumerate() {
                let cell = r.col(k / count, columns, 6.0).row(k % count, count, 4.0);
                let on = (v - s.min).round() as usize == k;
                ui.p.fill(cell, theme::R_CONTROL, theme::PLATE.alpha(0.8));
                if Button::new(&proper_name(name)).id((&s.name, k)).framed().on(on).hue(cx.hue).show(ui, cell).clicked && !on {
                    v = s.min + k as f32;
                    edit = Edit::ONCE;
                }
            }
            let under = ui.interact(ui.id((&s.name, "choice")), rect(0.0, 0.0, 0.0, 0.0), Sense::CLICK);
            (under, edit)
        }
    };
    cx.turn(desk, i, v, edit);
    menu(ui, desk, cx, i, &resp, r);
    if !matches!(item.control, Control::Knob)
        && let Some(a) = &cx.lanes[i]
    {
        // Something else is turning this.
        let at = vec2(r.right() - 2.0, r.y + 6.0);
        ui.p.with_glow(if a.now.is_some() { 1.0 } else { 0.0 }, |p| p.circle(at, 2.0, cx.hue.base));
    }
}

/// `filter attack` → `attack`.
fn short(name: &str) -> &str {
    name.rsplit(' ').next().unwrap_or(name)
}

/// What a right-click on a control offers.
pub fn menu(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, i: usize, resp: &Response, r: Rect) {
    let s = &cx.a.specs[i];
    let typing = resp.id.with("type a value");
    let target = Target::Param { device: cx.id, name: s.name.clone() };
    let lane = desk.p.track(cx.track).and_then(|t| t.lane(&target)).map(|l| l.off);
    let (mut entry, mut reset, mut automate, mut off, mut remove) = (false, false, false, false, false);
    let default = read(s, s.default);
    ui.context_menu(resp, |m| {
        m.heading(&s.name);
        if s.choices.is_empty() && s.curve != Curve::Switch {
            entry = m.item_with(Icon::Pencil, "Type a value…", "");
        }
        reset = m.item_with(Icon::Undo, &format!("Back to {default}"), "");
        m.separator();
        match lane {
            None => automate = m.item_with(Icon::Automation, "Automate", ""),
            Some(is_off) => {
                automate = m.item_with(Icon::Automation, "Show automation", "");
                off = m.check("Automation on", !is_off);
                remove = m.item_with(Icon::Trash, "Remove automation", "");
            }
        }
    });
    if entry {
        *ui.state::<String>(typing) = read(s, cx.values[i]).replace('−', "-");
        ui.open_popup(typing, r);
        ui.set_focus(TextField::with_id(typing.with("field")).id(ui));
    }
    type_value(ui, desk, cx, i, typing);
    if reset {
        cx.turn(desk, i, s.default, Edit::ONCE);
    }
    if automate {
        let (value, now) = (cx.values[i], desk.cursor);
        desk.edit(&format!("Automate {}", s.name), |p| {
            if let Some(t) = p.track_mut(cx.track) {
                t.show_automation = true;
                let lane = t.lane_mut(target.clone());
                if lane.points.is_empty() {
                    lane.insert(Point { tick: now, value, bend: 0.0, hold: false });
                }
            }
        });
        desk.go([] as [Place; 0]);
    } else if off || remove {
        let name = if remove { "Remove automation" } else { "Switch automation" };
        desk.edit(name, |p| {
            if let Some(t) = p.track_mut(cx.track) {
                if remove {
                    t.automation.retain(|l| l.target != target);
                } else {
                    let lane = t.lane_mut(target.clone());
                    lane.off = !lane.off;
                }
            }
        });
    }
}

fn type_value(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, i: usize, id: innards_ui::Id) {
    if !ui.is_open(id) {
        return;
    }
    let s = &cx.a.specs[i];
    let mut text = std::mem::take(ui.state::<String>(id));
    let done = ui.popover(id, vec2(152.0, 52.0), Placement::Below, |ui, r| {
        TextField::with_id(id.with("field")).placeholder("Value").show(ui, r, &mut text).status
    });
    match done {
        Some(TextStatus::Submitted) => {
            if let Some(v) = parse(s, &text) {
                cx.turn(desk, i, v, Edit::ONCE);
            }
            ui.close_popup(id);
        }
        Some(TextStatus::Cancelled) => ui.close_popup(id),
        _ => {}
    }
    *ui.state::<String>(id) = text;
}

fn parse(s: &ParamSpec, text: &str) -> Option<f32> {
    let text = text.trim();
    let note = (0..128).find(|k| is_note(s) && read(s, *k as f32).eq_ignore_ascii_case(text));
    let v = note.map(|k| k as f32).or_else(|| unit(s).parse(text))?;
    Some(range(s).snap(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_and_parse_back() {
        let hz = ParamSpec::new("cutoff", 1000.0, 20.0, 20_000.0).log().unit(Quantity::Hz);
        assert_eq!(parse(&hz, &read(&hz, 2500.0)), Some(2500.0));
        assert_eq!(parse(&hz, "2.5k"), Some(2500.0));
        assert_eq!(parse(&hz, "90000"), Some(20_000.0));
        let note = ParamSpec::new("note", 48.0, 24.0, 84.0).steps();
        assert_eq!(read(&note, 48.0), "C3");
        assert_eq!(parse(&note, "a3"), Some(57.0));
        let s = ParamSpec::new("time", 0.1, 0.0, 2.0).log().unit(Quantity::Seconds);
        assert_eq!(parse(&s, "250"), Some(0.25));
    }
}
