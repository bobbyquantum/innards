//! The devices of a track in the order the sound takes, joined by live
//! cables: instrument, effects, and what the channel does with it.

pub mod add;
pub mod chain;

use innards_devices::Preset;
use innards_engine::Patch;
use innards_song::{MASTER, Project, Track, TrackKind};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::*;
use innards_ui::{
    Align, Cable, CableKind, Command, Cursor, Icon, Rect, Sense, Tip, Ui, Vec2, jack, rect, vec2,
};
use std::sync::Arc;

use super::mixer::strip;
use crate::desk::{Clipboard, Desk, Place};
use crate::parts::catalogue::wants_instrument;
use crate::parts::hand::Hand;
use crate::parts::payload::{DevicePayload, OrganPayload, UserDevicePayload};
use crate::parts::plate::{Act, DeviceMove, Plates, Seat};
use crate::parts::{dive, hue_of, track_icon};
use add::{Adder, Purpose};
use chain::Spot;

/// Between two plates: a cable and a "+".
const GAP: f32 = 44.0;
const MARGIN: f32 = 16.0;
const SOURCE: f32 = 104.0;
const OUT: f32 = 176.0;

#[derive(Default)]
pub struct Rack {
    plates: Plates,
    hand: Hand,
    adder: Adder,
    /// Scroll to this device when it is next laid out.
    reveal: Option<u64>,
    last: Option<u64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Item {
    /// What comes in: clips, or other tracks.
    Source,
    Device(u64),
    /// No instrument yet.
    Empty,
    Out,
}

struct Placed {
    item: Item,
    r: Rect,
    /// Height of the jacks.
    jack: f32,
    /// Top and height of the row it is in.
    row: (f32, f32),
}

impl Rack {
    /// Esc first lets go of what is being dragged.
    pub fn wants_escape(&self) -> bool {
        self.hand.busy()
    }

    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, track: u64, full: bool) {
        self.hand.frame(ui, desk);
        let p = desk.p.clone();
        let Some(t) = p.track(track) else { return };
        self.plates.forget_all_but(|id| p.device(id).is_some());
        if desk.sel.device != self.last {
            self.last = desk.sel.device;
            self.reveal = self.last;
        }
        let ground = ui.interact(ui.id("rack"), r, Sense::CLICK);
        ui.name("rack", rect(r.x, r.bottom() - 4.0, r.w, 4.0));
        if ground.clicked {
            desk.sel.device = None;
            self.last = None;
        }
        let mut paste = false;
        ui.context_menu(&ground, |m| {
            let has = matches!(desk.clipboard, Clipboard::Device(_));
            paste = m.row(MenuRow { text: "Paste device", icon: Some(Icon::Paste), shortcut: "cmd+v", disabled: !has, ..Default::default() });
        });
        if paste {
            chain::paste(desk, track, None);
        }

        let items = items(t);
        let size = vec2(r.w - MARGIN * 2.0, r.h - MARGIN * 1.5);
        let (placed, total) = if full { self.rows(ui, desk, t, &items, r.size()) } else { self.line(ui, desk, &items, size.y) };
        let to = self.reveal.and_then(|id| placed.iter().find(|p| p.item == Item::Device(id))).map(|p| p.r.inset(-MARGIN));
        self.reveal = None;
        let area = ScrollArea::new(("rack", track, full)).scroll_to(to);
        // The plate of a singer is wider than many windows.
        let area = if !full { area.horizontal() } else if total.x > r.w { area.both() } else { area };
        let mut act = None;
        area.show(ui, r, |ui, content| {
            let at = content.min();
            // Little content sits in the middle when there is room for it.
            let middle = if full { vec2(((r.w - total.x) * 0.5).max(0.0), ((r.h - total.y) * 0.5).max(0.0)) } else { Vec2::ZERO };
            let placed: Vec<Placed> = placed.iter().map(|p| Placed { item: p.item, r: p.r.translate(at + middle), jack: p.jack + at.y + middle.y, row: (p.row.0 + at.y + middle.y, p.row.1) }).collect();
            self.cables(ui, desk, t, &placed, r);
            for p in &placed {
                if !p.r.intersect(r).is_empty() {
                    let a = self.item(ui, desk, t, p, full);
                    act = act.or(a);
                }
            }
            self.gaps(ui, desk, t, &placed, r);
            total
        });
        if let Some((id, a)) = act {
            self.act(ui, desk, track, id, a, r);
        }
        self.adder.show(ui, desk);
        self.commands(ui, desk, track, r, full);
    }

    /// One row, scrolling sideways.
    fn line(&mut self, ui: &mut Ui, desk: &Desk, items: &[Item], h: f32) -> (Vec<Placed>, Vec2) {
        let mut x = MARGIN;
        let y = MARGIN * 0.5;
        let mut out = Vec::new();
        for item in items {
            let w = self.size(ui, desk, *item, h, false).x;
            out.push(Placed { item: *item, r: rect(x, y, w, h), jack: y + h * 0.52, row: (y, h) });
            x += w + GAP;
        }
        (out, vec2(x - GAP + MARGIN, h))
    }

    fn size(&mut self, ui: &mut Ui, desk: &Desk, item: Item, h: f32, full: bool) -> Vec2 {
        let low = |w: f32| vec2(w, if full { h.min(380.0) } else { h });
        match item {
            Item::Source => low(SOURCE),
            Item::Empty => low(240.0),
            Item::Out => low(OUT),
            Item::Device(id) => self.plates.get(id).size(ui, desk, id, h, full),
        }
    }

    /// Rows that fill the stage, as tall as they can be.
    fn rows(&mut self, ui: &mut Ui, desk: &Desk, _t: &Track, items: &[Item], size: Vec2) -> (Vec<Placed>, Vec2) {
        let mut best = None;
        for h in [640.0, 560.0, 460.0, 380.0, 320.0] {
            let (mut x, mut y, mut widest) = (MARGIN + 8.0, MARGIN, 0.0f32);
            let mut out: Vec<Placed> = Vec::new();
            for item in items {
                let Vec2 { x: w, y: own } = self.size(ui, desk, *item, h, true);
                if x + w + MARGIN > size.x && x > MARGIN + 8.0 {
                    (x, y) = (MARGIN + 8.0, y + h + 36.0);
                }
                out.push(Placed { item: *item, r: rect(x, y + (h - own) * 0.5, w, own), jack: y + h * 0.5, row: (y, h) });
                x += w + GAP;
                widest = widest.max(x - GAP + MARGIN);
            }
            let total = vec2(widest, y + h + MARGIN);
            let (wide, high) = (total.x > size.x, total.y > size.y);
            // Rather further down than a plate that is cut off at the side.
            let far = if wide { 1.5 * total.x / size.x } else { 0.0 } + if high { total.y / size.y } else { 0.0 };
            if best.as_ref().is_none_or(|b: &(f32, _)| far <= b.0) {
                best = Some((far, (out, total)));
            }
            if !wide && !high {
                break;
            }
        }
        best.unwrap_or_default().1
    }

    fn cables(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, placed: &[Placed], view: Rect) {
        let hue = hue_of(t);
        let mut samples = [0.0f32; 512];
        for (k, pair) in placed.windows(2).enumerate() {
            let (a, b) = (&pair[0], &pair[1]);
            let seen = rect(a.r.right() - 8.0, a.row.0, b.r.x - a.r.right() + 16.0, a.row.1);
            if seen.intersect(view).is_empty() && a.row.0 == b.row.0 {
                continue;
            }
            // The last cable carries what leaves the last device.
            let from = placed[..=k].iter().rev().find_map(|p| match p.item {
                Item::Device(id) => Some(id),
                _ => None,
            });
            let mut live = false;
            if let Some(id) = from {
                let on = desk.p.device(id).is_some_and(|d| !d.1.bypass);
                let [input, output] = self.plates.get(id).ends(desk, id);
                let tap = if on { output } else { input };
                live = tap.is_some_and(|s| desk.probe(id, s, &mut samples));
            } else if a.item == Item::Source
                && let Item::Device(id) = b.item
            {
                let [input, _] = self.plates.get(id).ends(desk, id);
                live = input.is_some_and(|s| desk.probe(id, s, &mut samples));
            }
            if live {
                crate::parts::plate::wiring::level(&mut samples);
            }
            let (from, to) = (vec2(a.r.right(), a.jack), vec2(b.r.x, b.jack));
            let signal: &[f32] = if live { &samples } else { &[] };
            if a.row.0 == b.row.0 {
                Cable::new(from, to, hue).kind(CableKind::Mono).signal(signal).swing(6.0).width(2.0).draw(&mut ui.p);
            } else {
                // To the next row: out at the right, along the space between
                // the rows, in at the left.
                let mid = (a.row.0 + a.row.1 + b.row.0) * 0.5;
                let (right, left) = (from.x + 22.0, to.x - 16.0);
                let path = [from, vec2(right, from.y), vec2(right, mid), vec2(left, mid), vec2(left, to.y), to];
                ui.p.with_glow(0.35, |p| p.polyline(&path, (2.0, hue.base.alpha(0.7))));
            }
            for at in [from, to] {
                jack(&mut ui.p, at, 5.0, hue, true, 0.0);
            }
        }
    }

    fn item(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, p: &Placed, full: bool) -> Option<(u64, Act)> {
        match p.item {
            Item::Device(id) => {
                let plate = self.plates.get(id);
                let act = plate.show(ui, desk, &mut self.hand, id, Seat { r: p.r, jack: p.jack, row: p.row.1, full });
                return act.map(|a| (id, a));
            }
            Item::Source => source(ui, desk, t, p.r),
            Item::Empty => {
                let r = p.r;
                let resp = slot(ui, r, "no instrument", "Choose an instrument");
                if resp.clicked {
                    self.adder.open(ui, desk, Purpose::Add { track: t.id, spot: Spot::Instrument }, r);
                }
            }
            Item::Out => self.out(ui, desk, t, p.r),
        }
        None
    }

    /// The end of the chain: what the mixer does with it.
    fn out(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, r: Rect) {
        let hair = ui.p.hair();
        ui.p.plate(r, theme::R_PLATE, theme::PLATE.alpha(0.55), hair.max(0.75), theme::EDGE);
        let mut r = r.inset(10.0);
        let mut right = r.take_right(66.0);
        r.take_right(10.0);
        let h = right.h.min(330.0);
        right.h = h;
        strip::level(ui, desk, &mut self.hand, t, &[], right);
        let title = r.take_top(16.0);
        ui.p.text_in(title, Align::Left, "channel", &theme::engraved().color(theme::BONE.alpha(0.85)));
        r.take_top(4.0);
        strip::mute_solo(ui, desk, t, &[], r.take_top(22.0));
        r.take_top(8.0);
        strip::pan(ui, desk, &mut self.hand, t, r.take_top(28.0));
        r.take_top(4.0);
        strip::width(ui, desk, &mut self.hand, t, r.take_top(28.0));
        r.take_top(6.0);
        let foot = r.take_bottom(22.0);
        strip::output(ui, desk, t, foot);
        r.take_bottom(4.0);
        let most = (r.h / strip::ROW) as usize;
        if most > 0 {
            strip::sends(ui, desk, &mut self.hand, t, r, most);
        }
    }

    /// The "+" between plates, and where a dragged device would go.
    fn gaps(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, placed: &[Placed], view: Rect) {
        let moving = ui.dragged::<DeviceMove>().map(|d| d.0);
        let stock = ui.dragged::<DevicePayload>();
        let own = ui.dragged::<UserDevicePayload>();
        let organ = ui.dragged::<OrganPayload>();
        let carrying = moving.is_some() || stock.is_some() || own.is_some() || organ.is_some();
        let across = |p: &Placed| rect(p.r.x, p.row.0, p.r.w, p.row.1);
        // (insert index, x, the plate's part of the row)
        let mut turns = Vec::new();
        let mut spots: Vec<(usize, f32, Rect)> = Vec::new();
        let mut index = 0;
        for pair in placed.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if matches!(a.item, Item::Device(id) if t.inserts.iter().any(|d| d.id == id)) {
                index += 1;
            }
            let x = if a.row.0 == b.row.0 { (a.r.right() + b.r.x) * 0.5 } else { a.r.right() + 22.0 };
            if a.row.0 != b.row.0 {
                turns.push(index);
            }
            spots.push((index, x, across(a)));
            if carrying && a.row.0 != b.row.0 {
                // The same place, seen from the start of the next row.
                spots.push((index, b.r.x - 16.0, across(b)));
            }
        }
        for (i, x, r) in &spots {
            if carrying {
                break;
            }
            // Beside the cable: at the end of a row it turns down.
            let c = vec2(*x, r.y + r.h * 0.5 + if turns.contains(i) { -20.0 } else { 20.0 });
            let b = Rect::from_center(c, 22.0, 22.0);
            let button = Button::icon(Icon::Plus).id(("add", *i)).tip("Add an effect here", "");
            if button.show(ui, b).clicked {
                self.adder.open(ui, desk, Purpose::Add { track: t.id, spot: Spot::Insert(*i) }, b);
            }
            ui.name(&format!("add at {i}"), b);
        }
        if !carrying {
            return;
        }
        let near = |at: Vec2| {
            let far = |s: &&(usize, f32, Rect)| {
                let dy = if at.y < s.2.y { s.2.y - at.y } else { (at.y - s.2.bottom()).max(0.0) };
                (at.x - s.1).abs() + dy * 4.0
            };
            spots.iter().min_by(|a, b| far(a).total_cmp(&far(b))).copied()
        };
        let moved = ui.drop_target::<DeviceMove>("move", view);
        let stocked = ui.drop_target::<DevicePayload>("stock", view);
        let owned = ui.drop_target::<UserDevicePayload>("own", view);
        let given = ui.drop_target::<OrganPayload>("organ", view);
        let over = moved.over.is_some() || stocked.over.is_some() || owned.over.is_some() || given.over.is_some();
        let Some((at, x, r)) = near(moved.pointer) else { return };
        if over {
            let instrument = match (&moving, &stock) {
                (Some(id), _) => desk.p.device(*id).is_some_and(|d| d.1.patch.inputs.is_empty()),
                (_, Some(d)) => innards_devices::find(&d.id).is_some_and(|d| !d.is_effect()),
                _ if organ.is_some() => {
                    let kept = organ.as_ref().and_then(|o| Some(desk.packs.at(&o.0)?.organs.get(o.1)?.is_instrument()));
                    kept.unwrap_or(false)
                }
                _ => false,
            };
            let first = placed.iter().find(|p| p.item == Item::Empty || matches!(p.item, Item::Device(id) if t.instrument.as_ref().is_some_and(|d| d.id == id)));
            match first.filter(|_| instrument) {
                Some(p) => ui.p.with_glow(0.6, |q| q.stroke(p.r.inset(-3.0), theme::R_PLATE + 3.0, 1.5, theme::DYE)),
                None if instrument => {}
                None => ui.p.with_glow(0.8, |p| p.fill(rect(x - 1.0, r.y, 2.0, r.h), 1.0, theme::DYE)),
            }
            ui.set_cursor(if ui.mods().alt { Cursor::Copy } else { Cursor::Grabbing });
        }
        if let Some(d) = moved.dropped {
            chain::carry(desk, d.0, t.id, at, ui.mods().alt);
        }
        if let Some(d) = stocked.dropped {
            drop_stock(desk, t.id, at, &d);
        }
        if let Some(o) = given.dropped {
            desk.put_organ(&o.0, o.1, crate::desk::Room::At { track: t.id, at });
        }
        if let Some(d) = owned.dropped {
            let saved = desk.library.devices().into_iter().find(|s| s.path == d.0);
            match saved.map(|s| desk.load_own(&s)) {
                Some(Ok(patch)) => add(desk, t.id, at, &patch, None),
                Some(Err(e)) => desk.complain(format!("Can't open this device: {e}")),
                None => desk.complain("This device is no longer in your library."),
            }
        }
    }

    fn act(&mut self, ui: &mut Ui, desk: &mut Desk, track: u64, id: u64, a: Act, view: Rect) {
        let Some(d) = desk.p.device(id).map(|d| d.1.clone()) else { return };
        match a {
            Act::Select => {
                chain::select(desk, track, Some(id));
                self.last = Some(id);
            }
            Act::Grab => ui.start_drag(DeviceMove(id), d.name, theme::hue(desk.p.track(track).map_or(0.0, |t| t.hue))),
            Act::Zones => {
                if let Some(s) = crate::parts::zones::Sampler::in_device(&desk.p, id) {
                    dive(ui, desk, crate::views::zones::place(&s), view);
                }
            }
            Act::Open => dive(ui, desk, Place::Patch { device: id, path: vec![] }, view),
            Act::Pin => desk.toggle_pin(&Place::Patch { device: id, path: vec![] }),
            Act::Duplicate => chain::duplicate(desk, id),
            Act::Copy => chain::copy(desk, id),
            Act::Paste => chain::paste(desk, track, Some(id)),
            Act::Replace => self.adder.open(ui, desk, Purpose::Replace { device: id }, Rect::from_center(ui.pointer().unwrap_or(view.center()), 2.0, 2.0)),
            Act::Inside => {
                super::patch::inside::move_in(desk, id, None);
            }
            Act::Give => desk.giving = Some(crate::desk::Giving::One(id)),
            Act::Remove => chain::remove(desk, id),
        }
    }

    /// Commands for the selected device; keys work while the pointer is here
    /// or the rack fills the stage.
    fn commands(&mut self, ui: &mut Ui, desk: &mut Desk, track: u64, r: Rect, full: bool) {
        let here = full || ui.hovers("rack area", r);
        let chosen = desk.sel.device.filter(|id| desk.p.device(*id).is_some_and(|d| d.0.id == track));
        let c = |name: &'static str| Command::new(name).category("Device").enabled(chosen.is_some());
        let next = ui.command(c("Next preset").shortcut("cmd+]").icon(Icon::ChevronRight));
        let previous = ui.command(c("Previous preset").shortcut("cmd+[").icon(Icon::ChevronLeft));
        let key = |c: Command<'static>, s: &'static str| if here { c.shortcut(s) } else { c };
        let open = ui.command(key(c("Open the wiring").icon(Icon::DiveIn), "cmd+down"));
        let bypass = ui.command(c("Bypass device").icon(Icon::Power));
        let copy = ui.command(key(c("Copy device").icon(Icon::Copy), "cmd+c"));
        let behind = chosen.is_some_and(|id| desk.p.track(track).is_some_and(|t| t.instrument.is_some() && t.inserts.iter().any(|d| d.id == id)));
        let inside = ui.command(c("Move into the voice").icon(Icon::Layers).enabled(behind));
        let double = ui.command(key(c("Duplicate device").icon(Icon::Duplicate), "cmd+d"));
        let delete = ui.command(key(c("Delete device").icon(Icon::Trash), "backspace"));
        let has = matches!(desk.clipboard, Clipboard::Device(_));
        let paste = Command::new("Paste device").category("Device").icon(Icon::Paste).enabled(has);
        if ui.command(key(paste, "cmd+v")) {
            chain::paste(desk, track, chosen);
        }
        let Some(id) = chosen else { return };
        if next || previous {
            self.plates.step_preset(desk, id, if next { 1 } else { -1 });
        }
        if bypass {
            desk.edit("Bypass", |p| {
                if let Some(d) = p.device_mut(id) {
                    d.bypass = !d.bypass;
                }
            });
        }
        for (hit, a) in [(open, Act::Open), (copy, Act::Copy), (double, Act::Duplicate), (inside, Act::Inside), (delete, Act::Remove)] {
            if hit {
                self.act(ui, desk, track, id, a, r);
            }
        }
    }

    /// Controls beside the dock's tabs.
    pub fn head(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, track: u64) {
        let p = desk.p.clone();
        let Some(t) = p.track(track) else { return };
        let hue = hue_of(t);
        let mut x = r.inset_xy(10.0, 0.0);
        let big = x.take_right(24.0).centered(24.0, 22.0);
        if Button::icon(Icon::DiveIn).id("all devices").tip("All devices, larger", "Fills the window with this track's devices.").show(ui, big).clicked {
            dive(ui, desk, Place::Track(track), r);
        }
        x.take_right(8.0);
        // On phones the name is beside this already.
        if !desk.dock_alone {
            ui.p.icon(track_icon(t), vec2(x.x + 7.0, x.center().y), 13.0, hue.base);
            x.take_left(20.0);
            let w = ui.p.text_in(x, Align::Left, &t.name, &theme::strong());
            x.take_left(w + 14.0);
        }
        // Dots for the devices: a map of the chain when it is longer than
        // the window, and a short way to change its order.
        let chips = x;
        // Where the insert with each index begins, in the row of dots.
        let mut turns = vec![x.x];
        for d in t.devices() {
            if x.w < 22.0 {
                break;
            }
            let c = x.take_left(20.0).centered(20.0, 20.0);
            let resp = ui.interact(ui.id(("jump", d.id)), c, Sense::CLICK | Sense::DRAG);
            ui.name(&format!("go to {}", d.name), c);
            let on = desk.sel.device == Some(d.id);
            let icon = crate::parts::patch_icon(&d.patch);
            let color = if d.bypass { theme::BONE_FAINT } else if on { theme::BONE } else { ui.hover_mix(&resp, theme::BONE_DIM, theme::BONE) };
            if on {
                ui.p.fill(c, theme::R_CONTROL, theme::BONE.alpha(0.12));
            }
            ui.p.icon(icon, c.center(), 12.0, color);
            if resp.hovered {
                ui.set_cursor(Cursor::Pointer);
            }
            ui.tooltip(&resp, || Tip::new(crate::parts::title(&d.name)).text("Click to show it, drag to move it in the chain."));
            if t.instrument.as_ref().is_some_and(|i| i.id == d.id) {
                turns = vec![c.right()];
            } else {
                turns.push(c.right());
                if resp.drag_started {
                    ui.start_drag(DeviceMove(d.id), d.name.clone(), hue);
                }
            }
            if resp.clicked {
                chain::select(desk, track, Some(d.id));
                self.last = None;
            }
        }
        self.reorder(ui, desk, t, rect(chips.x, chips.y, x.x - chips.x, chips.h), &turns);
        // Always in reach, however wide the devices are.
        if x.w >= 24.0 {
            let c = x.take_left(24.0).centered(22.0, 20.0);
            ui.name("add to chain", c);
            if Button::icon(Icon::Plus).id("add to chain").tip("Add an effect", "At the end of the chain.").show(ui, c).clicked {
                let spot = Spot::Insert(t.inserts.len());
                self.adder.open(ui, desk, Purpose::Add { track, spot }, c);
            }
        }
    }

    /// A device dropped among the dots goes there in the chain.
    fn reorder(&self, ui: &mut Ui, desk: &mut Desk, t: &Track, r: Rect, turns: &[f32]) {
        let target = ui.drop_target::<DeviceMove>("reorder", r);
        if target.over.is_none() && target.dropped.is_none() {
            return;
        }
        let far = |i: &usize| (turns[*i] - target.pointer.x).abs();
        let Some(at) = (0..turns.len()).min_by(|a, b| far(a).total_cmp(&far(b))) else { return };
        ui.p.with_glow(0.8, |p| p.fill(rect(turns[at] - 1.0, r.y + 2.0, 2.0, r.h - 4.0), 1.0, theme::DYE));
        if let Some(d) = target.dropped {
            chain::carry(desk, d.0, t.id, at, ui.mods().alt);
        }
    }
}

fn items(t: &Track) -> Vec<Item> {
    let mut out = Vec::new();
    match (&t.instrument, wants_instrument(t.kind)) {
        (Some(d), _) => out.push(Item::Device(d.id)),
        (None, true) => out.push(Item::Empty),
        _ => out.push(Item::Source),
    }
    out.extend(t.inserts.iter().map(|d| Item::Device(d.id)));
    out.push(Item::Out);
    out
}

fn add(desk: &mut Desk, track: u64, at: usize, patch: &Arc<Patch>, preset: Option<&Preset>) {
    if chain::add(desk, track, at, patch, preset).is_none() {
        desk.complain("An instrument needs an instrument track.");
    }
}

pub fn drop_stock(desk: &mut Desk, track: u64, at: usize, d: &DevicePayload) {
    let Some(patch) = innards_devices::patch(&d.id) else { return };
    let preset = d.preset.as_ref().and_then(|n| (innards_devices::find(&d.id)?.presets)().into_iter().find(|p| p.name == *n));
    add(desk, track, at, &patch, preset.as_ref());
}

/// An empty place that asks to be filled.
fn slot(ui: &mut Ui, r: Rect, name: &str, text: &str) -> innards_ui::Response {
    let resp = ui.interact(ui.id(name), r, Sense::CLICK);
    ui.name(name, r);
    let on = ui.animate_bool(resp.id.with("hover"), resp.hovered);
    ui.p.fill(r, theme::R_PLATE, theme::PLATE.alpha(0.3 + 0.3 * on));
    ui.p.stroke(r, theme::R_PLATE, 1.0, theme::EDGE.mix(theme::BONE_DIM, on));
    ui.p.icon(Icon::Plus, r.center() - vec2(0.0, 12.0), 18.0, theme::BONE_DIM.mix(theme::BONE, on));
    ui.p.text_in(r.translate(vec2(0.0, 12.0)), Align::Center, text, &theme::body().color(theme::BONE_DIM.mix(theme::BONE, on)));
    if resp.hovered {
        ui.set_cursor(Cursor::Pointer);
    }
    resp
}

/// Where the sound of an audio track or bus comes from.
fn source(ui: &mut Ui, desk: &mut Desk, t: &Track, r: Rect) {
    let r = Rect { y: r.y + r.h * 0.52 - 48.0, h: 96.0, ..r };
    let hue: Hue = hue_of(t);
    let hair = ui.p.hair();
    ui.p.plate(r, theme::R_PLATE, theme::PLATE.alpha(0.55), hair.max(0.75), theme::EDGE);
    ui.p.with_glow(0.5, |p| p.icon(track_icon(t), vec2(r.center().x, r.y + 28.0), 20.0, hue.base));
    let text = match t.kind {
        TrackKind::Audio => match t.clips.len() {
            0 if desk.recording_on().is_some_and(|(id, _)| id == t.id) => "Recording".into(),
            0 => "No clips yet".into(),
            1 => "One clip".into(),
            n => format!("{n} clips"),
        },
        _ if t.id == MASTER => "Everything".into(),
        _ => from(&desk.p, t.id),
    };
    if t.kind != TrackKind::Audio {
        ui.p.paragraph(rect(r.x + 8.0, r.y + 48.0, r.w - 16.0, 40.0), Align::Center, &text, &theme::small());
        return;
    }
    ui.p.text_in(rect(r.x, r.y + 44.0, r.w, 16.0), Align::Center, &text, &theme::small());
    let on = desk.singer() == Some(t.id);
    let at = rect(r.x + 6.0, r.y + 64.0, r.w - 12.0, 24.0);
    let b = Button::new(if on { "Hearing you" } else { "Hear me" }).id((t.id, "hear me")).solid().on(on).hue(hue);
    if b.tip_key("Hear yourself", crate::views::arrange::heads::HEAR, "shift+h").show(ui, at).clicked {
        desk.hear_live(t.id);
    }
    ui.name("hear me", at);
}

fn from(p: &Project, bus: u64) -> String {
    let feeds = |t: &&Arc<Track>| t.output == Some(bus) || t.sends.iter().any(|s| s.to == bus);
    let names: Vec<&str> = p.tracks.iter().filter(feeds).map(|t| t.name.as_str()).collect();
    match names[..] {
        [] => "Nothing is sent here yet".into(),
        [a] => a.into(),
        [a, b] => format!("{a} and {b}"),
        [a, ..] => format!("{a} and {} more", names.len() - 1),
    }
}

#[cfg(test)]
pub(crate) mod tests;
