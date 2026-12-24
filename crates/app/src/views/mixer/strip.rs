//! The parts of a channel: fader, pan, sends, mute and solo. The rack ends
//! in the same parts.

use innards_song::{MASTER, Project, Send, Strip, Target, Track, TrackKind};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::*;
use innards_ui::{Align, Cursor, Edit, Icon, Rect, Sense, Tip, Ui, rect, vec2};

use crate::desk::{Desk, Place, id_of};
use crate::parts::hand::Hand;
use crate::parts::{dive, hue_of, lanes, links, tight_name};

/// Quietest and loudest a fader goes.
const FADER: (f32, f32) = (-60.0, 6.0);
pub const ROW: f32 = 20.0;

pub fn db(v: f32) -> String {
    if v <= -59.9 { "−∞".into() } else { format!("{v:.1}").replace('-', "−") }
}

fn strip_of(p: &mut Project, id: u64) -> Option<&mut Strip> {
    p.track_mut(id).map(|t| &mut t.strip)
}

/// Change the strip of a track.
pub fn change(desk: &mut Desk, hand: &mut Hand, id: u64, what: &str, edit: Edit, f: impl FnOnce(&mut Strip)) {
    if edit.changed || edit.ended {
        hand.change(desk, what, id_of(&(id, what)), edit, |p| {
            if let Some(s) = strip_of(p, id) {
                f(s);
            }
        });
    }
}

/// Fader with its scale, meter and numbers. `group` moves along by the same
/// number of dB.
pub fn level(ui: &mut Ui, desk: &mut Desk, hand: &mut Hand, t: &Track, group: &[u64], r: Rect) {
    let hue = hue_of(t);
    let mut r = r;
    let numbers = r.take_bottom(17.0);
    r.take_bottom(3.0);
    let wide = r.w > 54.0;
    let mut meter = r.take_right(if wide { 15.0 } else { 11.0 });
    meter.y += 7.0;
    meter.h -= 14.0;
    r.take_right(4.0);
    let mut gain = t.strip.gain_db;
    let label = format!("{} volume", t.name);
    let f = Fader::new(&label).id("level").hue(hue).tip(lanes::note(t.lane(&Target::Gain)));
    let f = if wide { f } else { f.no_scale() };
    let resp = f.show(ui, r, &mut gain);
    move_faders(desk, hand, t.id, group, gain, resp.edit);
    if let Some(now) = lanes::moved(desk, t, &Target::Gain) {
        // Where automation has it, beside where it was left.
        let way = Fader::travel(r);
        let gutter = if wide { 18.0 } else { 0.0 };
        let at = vec2(r.x + gutter + (r.w - gutter) * 0.5, way.bottom() - way.h * ValueRange::FADER.position(now));
        ui.p.with_glow(1.2, |p| p.circle(at, 2.5, hue.bright));
    }
    lanes::offer(ui, desk, &resp, t.id, &Target::Gain);
    lanes::mark(ui, desk, t.id, &Target::Gain, resp.id, vec2(r.right() - 5.0, r.y + 4.0));
    let down = if t.lane(&Target::Gain).is_some() { 20.0 } else { 4.0 };
    links::mark(ui, desk, t.id, &Target::Gain, resp.id, vec2(r.right() - 5.0, r.y + down));
    let m = desk.level(t.id);
    let levels = [0, 1].map(|i| Level { peak: m.peak[i], rms: m.rms[i] });
    Meter::new("meter").hue(hue).show(ui, meter, &levels);

    // Volume on the left, highest peak so far on the right.
    let id = ui.id("highest");
    let now = to_db(m.peak[0].max(m.peak[1]));
    let was = *ui.state::<f32>(id);
    // The state starts at 0, which no silent track has reached.
    let mut top = if was == 0.0 { DB_SILENCE } else { was };
    top = top.max(now);
    let half = numbers.w * 0.5;
    let n = theme::number().size(theme::T_TINY);
    ui.p.text_in(rect(numbers.x, numbers.y, half, numbers.h), Align::Left, &db(t.strip.gain_db), &n.color(theme::BONE));
    let peak = rect(numbers.x + half, numbers.y, half, numbers.h);
    let resp = ui.interact(id.with("click"), peak, Sense::CLICK);
    ui.name(&format!("peak {}", t.name), peak);
    let c = if top > 0.0 { theme::HOT } else { theme::BONE_DIM };
    if top > DB_SILENCE + 0.5 {
        ui.p.text_in(peak, Align::Right, &db(top), &n.color(c));
    }
    ui.tooltip(&resp, || Tip::new("Highest peak").value(format!("{} dB", db(top))).text("Click to start again."));
    if resp.clicked {
        top = DB_SILENCE;
    }
    *ui.state::<f32>(id) = if top == 0.0 { -0.001 } else { top };
}

/// Everybody in the group moves by as much as the one that is held.
pub fn move_faders(desk: &mut Desk, hand: &mut Hand, id: u64, group: &[u64], gain: f32, edit: Edit) {
    if !(edit.changed || edit.ended) {
        return;
    }
    let Some(was) = desk.p.track(id).map(|t| t.strip.gain_db) else { return };
    let by = gain - was;
    let all: Vec<u64> = if group.contains(&id) { group.to_vec() } else { vec![id] };
    let what = if all.len() > 1 { "Volumes" } else { "Volume" };
    hand.change(desk, what, id_of(&(id, "volume")), edit, |p| {
        for t in all {
            if let Some(s) = strip_of(p, t) {
                s.gain_db = if t == id { gain } else { (s.gain_db + by).clamp(FADER.0, FADER.1) };
            }
        }
    });
}

/// Pan as a line with the position lit from the middle.
pub fn pan(ui: &mut Ui, desk: &mut Desk, hand: &mut Hand, t: &Track, r: Rect) {
    let mut v = t.strip.pan;
    let mut slider = Slider::new("Pan").id(("pan", t.id)).range(ValueRange::linear(-1.0, 1.0)).unit(Unit::Pan).default(0.0).hue(hue_of(t));
    if let Some(now) = lanes::moved(desk, t, &Target::Pan) {
        slider = slider.modulated(now);
    }
    let resp = slider.tip(lanes::note(t.lane(&Target::Pan))).show(ui, r, &mut v);
    change(desk, hand, t.id, "Pan", resp.edit, |s| s.pan = v);
    lanes::offer(ui, desk, &resp, t.id, &Target::Pan);
    lanes::mark(ui, desk, t.id, &Target::Pan, resp.id, vec2(r.x + 32.0, r.y + 7.0));
    let aside = if t.lane(&Target::Pan).is_some() { 47.0 } else { 32.0 };
    links::mark(ui, desk, t.id, &Target::Pan, resp.id, vec2(r.x + aside, r.y + 7.0));
}

pub fn width(ui: &mut Ui, desk: &mut Desk, hand: &mut Hand, t: &Track, r: Rect) {
    let mut v = t.strip.width;
    let edit = Slider::new("Width").id(("width", t.id)).range(ValueRange::linear(0.0, 2.0)).unit(Unit::Percent).default(1.0).hue(hue_of(t)).show(ui, r, &mut v).edit;
    change(desk, hand, t.id, "Width", edit, |s| s.width = v);
}

/// Mute and solo for everybody in the group.
pub fn mute_solo(ui: &mut Ui, desk: &mut Desk, t: &Track, group: &[u64], r: Rect) {
    let all: Vec<u64> = if group.contains(&t.id) { group.to_vec() } else { vec![t.id] };
    let show = |ui: &mut Ui, r: Rect, on: bool, letter: &str, tip: &str, hue: Hue| {
        let b = Button::new(letter).id((letter, t.id)).framed().on(on).hue(hue);
        let resp = b.tip(tip, "").show(ui, r);
        ui.name(&format!("{tip} {}", t.name), r);
        resp.clicked
    };
    let has_solo = t.id != MASTER;
    let half = if has_solo { r.col(0, 2, 4.0) } else { r };
    let quiet = Hue { base: theme::WARN, ..theme::NEUTRAL };
    if show(ui, half, t.strip.mute, "M", "Mute", quiet) {
        let on = !t.strip.mute;
        desk.edit(if on { "Mute" } else { "Unmute" }, |p| all.iter().for_each(|id| if let Some(s) = strip_of(p, *id) { s.mute = on }));
    }
    if has_solo && show(ui, r.col(1, 2, 4.0), t.strip.solo, "S", "Solo", hue_of(t)) {
        let on = !t.strip.solo;
        // Alone, unless ⌘ is held: then together with the others.
        let together = ui.mods().cmd;
        desk.edit(if on { "Solo" } else { "Solo off" }, |p| {
            if on && !together {
                let ids: Vec<u64> = p.tracks.iter().filter(|t| t.strip.solo).map(|t| t.id).collect();
                ids.iter().for_each(|id| if let Some(s) = strip_of(p, *id) { s.solo = false });
            }
            all.iter().for_each(|id| if let Some(s) = strip_of(p, *id) { s.solo = on });
        });
    }
}

/// Buses this track can send to without going in circles.
fn buses(p: &Project, t: &Track) -> Vec<u64> {
    p.valid_outputs(t.id)
}

/// One line per send, and one for a new one. Returns the height used.
pub fn sends(ui: &mut Ui, desk: &mut Desk, hand: &mut Hand, t: &Track, r: Rect, most: usize) -> f32 {
    let mut y = r.y;
    // The last line says how many don't fit.
    let shown = if t.sends.len() > most { most.saturating_sub(1) } else { t.sends.len() };
    for (i, s) in t.sends.iter().enumerate().take(shown) {
        let row = rect(r.x, y, r.w, ROW);
        send(ui, desk, hand, t, i, s, row);
        y += ROW;
    }
    if shown < t.sends.len() && most > 0 {
        let row = rect(r.x, y, r.w, ROW);
        y += ROW;
        let resp = add_row(ui, ("more sends", t.id), row, &format!("{} more", t.sends.len() - shown));
        let names = || t.sends[shown..].iter().filter_map(|s| desk.p.track(s.to)).map(|b| b.name.clone()).collect::<Vec<_>>().join(", ");
        ui.tooltip(&resp, || Tip::new(names()).text("Click for the large mixer, which has more room."));
        if resp.clicked && *desk.place() != Place::Mixer {
            dive(ui, desk, Place::Mixer, row);
        }
    }
    let free: Vec<u64> = buses(&desk.p, t).into_iter().filter(|b| !t.sends.iter().any(|s| s.to == *b)).collect();
    if t.sends.len() < most.min(15) && t.id != MASTER {
        let row = rect(r.x, y, r.w, ROW);
        y += ROW;
        let resp = add_row(ui, ("add send", t.id), row, "Send");
        ui.name(&format!("add send {}", t.name), row);
        ui.tooltip(&resp, || Tip::new("Send").text("Give part of the sound to a bus, for a shared reverb or echo."));
        let menu = ui.id(("send menu", t.id));
        if resp.clicked {
            ui.toggle_popup(menu, row);
        }
        let mut to = None;
        let mut new: Option<&Shared> = None;
        ui.menu(menu, |m| {
            m.heading("Send to");
            for b in &free {
                if let Some(b) = desk.p.track(*b)
                    && m.row(MenuRow { text: &b.name, hue: Some(theme::hue(b.hue)), ..Default::default() })
                {
                    to = Some(b.id);
                }
            }
            if !free.is_empty() {
                m.separator();
            }
            for s in SHARED {
                if m.item_with(s.icon, &format!("New {}", s.name.to_lowercase()), "") {
                    new = Some(s);
                }
            }
        });
        if new.is_some() || to.is_some() {
            let hue = desk.next_hue();
            desk.edit("Add send", |p| {
                let to = to.unwrap_or_else(|| shared_bus(p, new, hue));
                if let Some(t) = p.track_mut(t.id) {
                    t.sends.push(Send { to, gain_db: -12.0, pre: false });
                }
            });
        }
    }
    y - r.y
}

/// What several tracks usually share through a bus.
struct Shared {
    name: &'static str,
    icon: Icon,
    device: Option<&'static str>,
}

const SHARED: &[Shared] = &[
    Shared { name: "Reverb", icon: Icon::Fx, device: Some("hall") },
    Shared { name: "Echo", icon: Icon::Fx, device: Some("echo") },
    Shared { name: "Bus", icon: Icon::Plus, device: None },
];

/// A bus with the effect on it, which gives nothing but the effect: the sound
/// itself goes its own way.
fn shared_bus(p: &mut Project, what: Option<&Shared>, hue: f32) -> u64 {
    let patch = what.and_then(|s| Some((s.name, innards_devices::patch(s.device?)?)));
    let Some((name, patch)) = patch else {
        let n = p.tracks.iter().filter(|t| t.kind == TrackKind::Bus).count();
        return p.add_track(&format!("Bus {}", n + 1), TrackKind::Bus, hue);
    };
    let bus = p.add_track(name, TrackKind::Bus, hue);
    let id = p.add_insert(bus, &patch);
    if let Some(d) = p.device_mut(id) {
        d.params.insert("mix".into(), 1.0);
    }
    bus
}

/// A quiet line with a plus.
pub fn add_row(ui: &mut Ui, id: impl std::hash::Hash, r: Rect, text: &str) -> innards_ui::Response {
    let resp = ui.interact(ui.id(id), r, Sense::CLICK);
    let c = ui.hover_mix(&resp, theme::BONE_FAINT, theme::BONE);
    if resp.hovered {
        ui.set_cursor(Cursor::Pointer);
        ui.p.fill(r.inset_xy(0.0, 1.0), theme::R_CONTROL, theme::BONE.alpha(0.06));
    }
    ui.p.icon(Icon::Plus, vec2(r.x + 9.0, r.center().y), 9.0, c);
    ui.p.text_in(rect(r.x + 18.0, r.y, r.w - 18.0, r.h), Align::Left, text, &theme::small().color(c));
    resp
}

fn send(ui: &mut Ui, desk: &mut Desk, hand: &mut Hand, t: &Track, i: usize, s: &Send, r: Rect) {
    let Some(bus) = desk.p.track(s.to).map(|b| (b.name.clone(), theme::hue(b.hue))) else { return };
    let (name, hue) = bus;
    let r = r.inset_xy(0.0, 1.0);
    let range = ValueRange::FADER;
    let resp = ui.interact(ui.id(("send", t.id, i)), r, Sense::CLICK | Sense::DRAG_NOW | Sense::NUDGE);
    ui.name(&format!("send {} {}", t.name, name), r);
    let at = range.position(s.gain_db);
    let on = ui.animate_bool(resp.id.with("hover"), resp.hovered || resp.held);
    ui.p.fill(r, theme::R_CONTROL, theme::BONE.alpha(0.04 + 0.04 * on));
    ui.p.with_clip(r, theme::R_CONTROL, |p| {
        p.fill(rect(r.x, r.y, r.w * at, r.h), 0.0, hue.base.alpha(0.20 + 0.10 * on));
        p.with_glow(0.5, |p| p.fill(rect(r.x, r.bottom() - 1.5, r.w * at, 1.5), 0.0, hue.base));
    });
    let mut text = r.inset_xy(6.0, 0.0);
    let n = theme::number().size(theme::T_TINY);
    let number = if resp.held || resp.hovered || r.w > 92.0 { db(s.gain_db) } else { String::new() };
    let w = ui.p.text_in(text, Align::Right, &number, &n);
    text.take_right(w + if w > 0.0 { 5.0 } else { 0.0 });
    // Whether it listens before the fader. Behind it, as usual, that is only
    // mentioned when one looks.
    let mark = if s.pre || (on > 0.0 && r.w > 60.0) { text.take_right(24.0) } else { Rect::default() };
    if mark.w > 0.0 {
        text.take_right(4.0);
    }
    let target = Target::Send(i);
    if t.link(&target).is_some() {
        let at = text.take_left(13.0).center();
        links::mark(ui, desk, t.id, &target, resp.id, vec2(at.x - 1.5, at.y));
    }
    ui.p.text_in(text, Align::Left, &name, &theme::small().color(theme::BONE.alpha(0.9)));
    if resp.hovered || resp.held {
        ui.set_cursor(Cursor::ResizeX);
    }
    let fine = if ui.mods().shift { 0.2 } else { 1.0 };
    let wheel = ui.scroll_on(resp.id).y;
    let by = if resp.dragging { resp.drag.x / r.w * fine } else { wheel * 0.002 };
    let mut edit = Edit { began: resp.drag_started, changed: by != 0.0, ended: resp.drag_stopped || (wheel != 0.0 && !resp.held) };
    let mut v = range.value((at + by).clamp(0.0, 1.0));
    if resp.double_clicked {
        (v, edit) = (0.0, Edit::ONCE);
    }
    let id = t.id;
    if edit.changed || edit.ended {
        hand.change(desk, "Send level", id_of(&("send", id, i)), edit, |p| {
            if let Some(s) = p.track_mut(id).and_then(|t| t.sends.get_mut(i)) {
                s.gain_db = v;
            }
        });
    }
    if let Some(now) = lanes::moved(desk, t, &target) {
        let x = r.x + r.w * range.position(now);
        ui.p.with_glow(1.2, |p| p.vline(x, r.y + 2.0, r.bottom() - 2.0, 1.5, hue.bright));
    }
    let (mut pre, mut remove, mut automation, mut link) = (false, false, None, None);
    if mark.w > 0.0 {
        let q = mark.centered(mark.w, 13.0);
        let m = ui.interact(ui.id(("pre", t.id, i)), q, Sense::CLICK);
        ui.name(&format!("pre {} {}", t.name, name), q);
        let c = if s.pre { hue.bright } else { ui.hover_mix(&m, theme::BONE_FAINT, theme::BONE).alpha(on) };
        ui.p.stroke(q, 2.0, ui.p.hair(), c.alpha(0.7));
        ui.p.text_in(q, Align::Center, "PRE", &theme::engraved().size(8.0).color(c));
        if m.hovered {
            ui.set_cursor(Cursor::Pointer);
        }
        let text = if s.pre { "It takes the sound before the fader: the fader doesn't change what is sent." } else { "Click to take the sound before the fader." };
        ui.tooltip(&m, || Tip::new("Before the fader").value(if s.pre { "On" } else { "Off" }).text(text));
        pre = m.clicked;
    }
    ui.context_menu(&resp, |m| {
        m.heading(&format!("Send to {name}"));
        automation = lanes::knob_rows(m, t.lane(&target));
        link = links::rows(m, t.link(&target));
        m.separator();
        pre |= m.check("Before the fader", s.pre);
        remove = m.item_with(Icon::Trash, "Remove send", "");
    });
    if let Some(act) = automation {
        lanes::knob_act(desk, id, &target, act);
    }
    if let Some(act) = link {
        links::act(desk, id, &target, act);
    }
    if pre {
        desk.edit("Change send", |p| {
            if let Some(s) = p.track_mut(id).and_then(|t| t.sends.get_mut(i)) {
                s.pre = !s.pre;
            }
        });
    }
    if remove {
        desk.edit("Remove send", |p| {
            if let Some(t) = p.track_mut(id) {
                t.remove_send(i);
            }
        });
    }
    ui.tooltip(&resp, || Tip::new(format!("Send to {name}")).value(format!("{} dB", db(s.gain_db))).text("Drag sideways; double-click for 0 dB; right-click to automate it and for more."));
}

/// Where the channel goes.
pub fn output(ui: &mut Ui, desk: &mut Desk, t: &Track, r: Rect) {
    if t.id == MASTER {
        return;
    }
    let to = t.output.and_then(|o| desk.p.track(o));
    let (name, hue) = to.map_or(("Master".to_string(), theme::NEUTRAL), |b| (b.name.clone(), theme::hue(b.hue)));
    let resp = ui.interact(ui.id(("output", t.id)), r, Sense::CLICK);
    ui.name(&format!("output {}", t.name), r);
    let c = ui.hover_mix(&resp, theme::BONE_DIM, theme::BONE);
    if resp.hovered {
        ui.set_cursor(Cursor::Pointer);
        ui.p.fill(r, theme::R_CONTROL, theme::BONE.alpha(0.06));
    }
    let mut x = r.inset_xy(6.0, 0.0);
    ui.p.circle(vec2(x.x + 2.0, x.center().y), 2.5, hue.base);
    x.take_left(10.0);
    let arrow = x.take_right(10.0).center();
    ui.p.icon(Icon::ChevronDown, arrow, 8.0, c);
    tight_name(ui, x, &name, &theme::small().color(c));
    ui.tooltip(&resp, || Tip::new("Goes to").value(name.clone()));
    let menu = ui.id(("outputs", t.id));
    if resp.clicked {
        ui.toggle_popup(menu, r);
    }
    let mut pick = None;
    ui.menu(menu, |m| {
        m.heading("Goes to");
        if m.check("Master", t.output.is_none()) {
            pick = Some(None);
        }
        for b in buses(&desk.p, t) {
            let Some(b) = desk.p.track(b) else { continue };
            let on = t.output == Some(b.id);
            if m.row(MenuRow { text: &b.name, hue: Some(theme::hue(b.hue)), checked: on.then_some(true), ..Default::default() }) {
                pick = Some(Some(b.id));
            }
        }
    });
    if let Some(to) = pick.filter(|to| *to != t.output) {
        desk.edit("Change output", |p| {
            if let Some(t) = p.track_mut(t.id) {
                t.output = to;
            }
        });
    }
}
