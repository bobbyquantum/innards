//! All channels side by side, and what comes out of them on the right.

mod analyser;
pub mod strip;

use innards_song::{Device, Group, MASTER, Project, Track, TrackKind};
use innards_ui::theme;
use innards_ui::widgets::*;
use innards_ui::{Command, Cursor, Icon, Rect, Sense, Tip, Ui, rect, vec2};

use super::rack::add::{Adder, Purpose};
use super::rack::chain::{self, Spot};
use super::patch::problems;
use super::rack::drop_stock;
use crate::desk::{Desk, Place};
use crate::parts::hand::Hand;
use crate::parts::payload::DevicePayload;
use crate::parts::plate::DeviceMove;
use crate::parts::{dive, groups, hue_of, tight_name, title, track_icon};
use analyser::Analyser;

const GAP: f32 = 6.0;
const SLOT: f32 = 20.0;
/// Enough height for one column with everything below each other.
const TALL: f32 = 420.0;

/// Width of a strip in two columns.
const OPEN: f32 = 172.0;
/// The card of a group.
const CARD: f32 = 76.0;

enum Item<'a> {
    Channel(&'a Track, Look),
    Group(&'a Group),
}

/// How much a channel strip shows.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// Everything below each other: the full stage.
    Tall,
    /// Two columns: the dock while all channels fit.
    Low,
    /// Level, pan, and devices as lights: the dock with many channels. The
    /// selected one shows as much as the low ones.
    Slim,
}

#[derive(Default)]
pub struct Mixer {
    hand: Hand,
    adder: Adder,
    analyser: Analyser,
    /// Channels that move together.
    chosen: Vec<u64>,
    /// Where ⇧ counts from.
    anchor: Option<u64>,
    rename: Option<(u64, String)>,
    /// The field isn't shown yet: focus can only be given to what is there.
    fresh: bool,
}

impl Mixer {
    pub fn wants_escape(&self) -> bool {
        self.busy() || self.chosen.len() > 1
    }

    /// A fader or knob is being held.
    pub fn busy(&self) -> bool {
        self.hand.busy()
    }

    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect) {
        self.hand.frame(ui, desk);
        let p = desk.p.clone();
        self.chosen.retain(|id| p.track(*id).is_some());
        // The selection of the rest of the program leads.
        if let Some(t) = desk.sel.track
            && !self.chosen.contains(&t)
        {
            self.chosen = vec![t];
        }
        if self.chosen.len() > 1 && !self.hand.busy() && *desk.place() == Place::Mixer && ui.key_pressed(innards_ui::Key::Escape) {
            ui.consume_key(innards_ui::Key::Escape);
            self.chosen = desk.sel.track.into_iter().collect();
        }
        let tall = r.h >= TALL;
        let mut r = r.inset_xy(12.0, if tall { 12.0 } else { 8.0 });
        // Channels come first: with many of them everything gets narrower.
        let seen = p.tracks.iter().filter(|t| !p.is_hidden(t)).count();
        let strips = |w: f32| (seen + 1) as f32 * (w + GAP) + p.groups.len() as f32 * (CARD + GAP);
        let wide = if tall { 300.0 } else { 420.0 };
        let (look, w, side) = match tall {
            true if strips(112.0) + wide < r.w => (Look::Tall, 112.0, wide),
            true => (Look::Tall, 98.0, if r.w < 1200.0 { 240.0 } else { wide }),
            false if strips(OPEN) + wide < r.w => (Look::Low, OPEN, wide),
            false => (Look::Slim, 84.0, if r.w < 1200.0 { 250.0 } else { wide }),
        };
        if r.w > side * 2.2 {
            let side = r.take_right(side);
            r.take_right(12.0);
            self.analyser.show(ui, desk, side, tall);
        }
        let master = p.master.clone();
        let fixed = r.take_right(w);
        r.take_right(GAP * 2.0);
        self.channel(ui, desk, &master, fixed, look);
        self.strips(ui, desk, &p, r, w, look);
        self.adder.show(ui, desk);
        self.commands(ui, desk);
    }

    fn strips(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, r: Rect, w: f32, look: Look) {
        if p.tracks.is_empty() {
            return super::hint(ui, r, "Add a track in the song and its channel appears here.");
        }
        // Buses stand together at the end.
        let (buses, others): (Vec<_>, Vec<_>) = p.tracks.iter().partition(|t| t.kind == TrackKind::Bus);
        let mut x = 0.0;
        let mut places = Vec::new();
        // Behind the channels of open groups, from where to where.
        let mut fields: Vec<(&Group, f32, f32)> = Vec::new();
        for (k, part) in [others, buses].into_iter().enumerate() {
            if k == 1 && !part.is_empty() && x > 0.0 {
                x += GAP * 2.0;
            }
            for t in part {
                if let Some(g) = t.group.and_then(|g| p.group(g)) {
                    if fields.last().is_none_or(|f| f.0.id != g.id) {
                        places.push((Item::Group(g), x, CARD));
                        x += CARD + GAP;
                        fields.push((g, x - CARD - GAP, x));
                    }
                    if g.folded {
                        continue;
                    }
                }
                // Slim ones unfold when they are selected: there are the
                // devices, the sends and the width.
                let (w, look) = if look == Look::Slim && desk.sel.track == Some(t.id) { (OPEN, Look::Low) } else { (w, look) };
                places.push((Item::Channel(t, look), x, w));
                x += w + GAP;
                if let Some(f) = fields.last_mut().filter(|f| Some(f.0.id) == t.group) {
                    f.2 = x;
                }
            }
        }
        let to = desk.sel.track.and_then(|id| places.iter().find(|p| matches!(p.0, Item::Channel(t, _) if t.id == id))).map(|p| rect(p.1, 0.0, p.2, 1.0));
        let last = ui.id("shown");
        let moved = *ui.state::<Option<u64>>(last) != desk.sel.track;
        *ui.state::<Option<u64>>(last) = desk.sel.track;
        ScrollArea::new("strips").horizontal().scroll_to(to.filter(|_| moved)).show(ui, r, |ui, content| {
            for (g, from, to) in fields.iter().filter(|f| !f.0.folded) {
                let field = rect(content.x + from, content.y, to - from - GAP, content.h);
                ui.p.fill(field, theme::R_PLATE, theme::hue(g.hue).base.alpha(0.1));
            }
            for (item, x, w) in &places {
                let c = rect(content.x + x, content.y, *w, content.h);
                if c.intersect(r).is_empty() {
                    continue;
                }
                match item {
                    Item::Channel(t, look) => self.channel(ui, desk, t, c, *look),
                    Item::Group(g) => self.card(ui, desk, g, c),
                }
            }
            vec2(x - GAP, r.h)
        });
    }

    /// A group: its name, how loud it is, and what goes for all its channels.
    fn card(&mut self, ui: &mut Ui, desk: &mut Desk, g: &Group, r: Rect) {
        ui.scope(("group", g.id), |ui| {
            let hue = theme::hue(g.hue);
            let resp = ui.interact(ui.id("ground"), r, Sense::CLICK);
            ui.name(&format!("group {}", g.name), rect(r.x, r.bottom() - 4.0, r.w, 4.0));
            let all: Vec<u64> = desk.p.members(g.id).map(|t| t.id).collect();
            let lit = ui.animate_bool(resp.id.with("on"), all.len() > 1 && all == self.chosen);
            let hair = ui.p.hair();
            ui.p.plate(r, theme::R_PLATE, theme::PLATE.mix(hue.base, 0.12).alpha(0.9), hair.max(0.75), theme::EDGE.mix(theme::BONE, 0.7 * lit));
            ui.p.fill(rect(r.x + 10.0, r.y + 1.0, r.w - 20.0, 2.0), 1.0, hue.base);
            let mut x = r.inset_xy(8.0, 6.0);
            tight_name(ui, x.take_top(24.0), &g.name, &theme::strong().size(12.5));
            let at = x.take_top(22.0);
            let icon = if g.folded { Icon::ChevronRight } else { Icon::ChevronLeft };
            let tip = if g.folded { "Show its channels" } else { "Fold its channels away" };
            let fold = Button::new(&all.len().to_string()).id("fold").with_icon(icon).tip(tip, "").show(ui, at);
            ui.name(&format!("fold group {}", g.name), at);
            if fold.clicked || resp.double_clicked {
                desk.fold_group(g.id, !g.folded);
            }
            let mut line = x.take_bottom(22.0);
            line.take_right((line.w - 47.0).max(0.0) * 0.5);
            groups::buttons(ui, desk, g, &mut line, 22.0);
            x.take_bottom(6.0);
            x.take_top(8.0);
            Meter::new(ui.id("level")).hue(hue).show(ui, x.centered(14.0, x.h), &groups::level(desk, g.id));
            if resp.clicked && !g.folded && let Some(first) = all.first() {
                desk.select_track(*first);
                self.anchor = Some(*first);
                self.chosen = all;
            }
            ui.tooltip(&resp, || Tip::new(&g.name).text(if g.folded { "Double-click to unfold." } else { "Click to choose all its channels: then their faders move together. Double-click to fold." }));
        });
    }

    fn channel(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, r: Rect, look: Look) {
        ui.scope(("channel", t.id), |ui| {
            let hue = hue_of(t);
            let resp = ui.interact(ui.id("ground"), r, Sense::CLICK);
            ui.name(&format!("channel {}", t.name), rect(r.x, r.bottom() - 4.0, r.w, 4.0));
            let on = self.chosen.contains(&t.id);
            let lit = ui.animate_bool(resp.id.with("on"), on);
            let hair = ui.p.hair();
            let edge = theme::EDGE.mix(theme::BONE, lit * if desk.sel.track == Some(t.id) { 1.0 } else { 0.55 });
            ui.p.plate(r, theme::R_PLATE, theme::PLATE.alpha(0.55 + 0.35 * lit), hair.max(0.75), edge);
            // Its colour, as a light at the top edge.
            let heard = !t.strip.mute;
            ui.p.with_glow(if heard { 0.7 } else { 0.0 }, |p| {
                p.fill(rect(r.x + 10.0, r.y + 1.0, r.w - 20.0, 2.0), 1.0, if heard { hue.base } else { hue.dim })
            });
            if resp.pressed {
                self.choose(ui, desk, t.id);
            }
            let mut x = r.inset_xy(8.0, 6.0);
            self.title(ui, desk, t, x.take_top(24.0));
            if resp.double_clicked {
                dive(ui, desk, Place::Track(t.id), r);
            }
            x.take_top(4.0);
            let group = self.chosen.clone();
            match look {
                Look::Tall => self.tall(ui, desk, t, &group, x),
                Look::Low => self.low(ui, desk, t, &group, x),
                Look::Slim => self.slim(ui, desk, t, &group, x),
            }
        });
    }

    fn choose(&mut self, ui: &Ui, desk: &mut Desk, id: u64) {
        let m = ui.mods();
        let order: Vec<u64> = {
            let (b, a): (Vec<_>, Vec<_>) = desk.p.tracks.iter().partition(|t| t.kind == TrackKind::Bus);
            a.into_iter().chain(b).filter(|t| !desk.p.is_hidden(t)).map(|t| t.id).chain([MASTER]).collect()
        };
        let at = |id: Option<u64>| order.iter().position(|o| Some(*o) == id);
        if m.shift
            && let (Some(a), Some(b)) = (at(self.anchor.or(desk.sel.track)), at(Some(id)))
        {
            self.chosen = order[a.min(b)..=a.max(b)].to_vec();
        } else if m.cmd {
            match self.chosen.iter().position(|c| *c == id) {
                Some(i) if self.chosen.len() > 1 => {
                    self.chosen.remove(i);
                    let next = self.chosen[0];
                    desk.select_track(next);
                    return;
                }
                Some(_) => {}
                None => self.chosen.push(id),
            }
            self.anchor = Some(id);
        } else {
            self.chosen = vec![id];
            self.anchor = Some(id);
        }
        desk.select_track(id);
    }

    fn title(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, r: Rect) {
        if let Some((id, text)) = &mut self.rename
            && *id == t.id
        {
            if std::mem::take(&mut self.fresh) {
                ui.set_focus(TextField::new("channel name").id(ui));
            }
            let f = TextField::new("channel name").show(ui, r, text);
            if f.finished() || f.status == TextStatus::Cancelled {
                let name = std::mem::take(text).trim().to_string();
                self.rename = None;
                if f.finished() && !name.is_empty() && name != t.name {
                    desk.edit("Rename track", |p| {
                        if let Some(t) = p.track_mut(t.id) {
                            t.name = name;
                        }
                    });
                }
            }
            return;
        }
        let mut x = r;
        let icon = x.take_left(16.0);
        let loud = t.devices().find_map(|d| Some((d, problems::held_down(ui, desk, d.id)?)));
        let sign = loud.map(|_| x.take_right(18.0));
        ui.p.icon(track_icon(t), vec2(icon.x + 6.0, icon.center().y), 12.0, hue_of(t).base);
        tight_name(ui, x, &t.name, &theme::strong().size(12.5));
        let resp = ui.interact(ui.id("title"), r, Sense::CLICK);
        ui.name(&format!("title {}", t.name), r);
        if resp.pressed {
            self.choose(ui, desk, t.id);
        }
        if resp.double_clicked && t.id != MASTER {
            self.rename = Some((t.id, t.name.clone()));
            self.fresh = true;
            ui.request_redraw();
        }
        if let (Some((d, peak)), Some(at)) = (loud, sign) {
            too_loud(ui, desk, t, d, peak, at);
        }
        ui.tooltip(&resp, || Tip::new(t.name.clone()).text("Click to select, with ⇧ or ⌘ for several. Double-click the name to change it."));
    }

    /// Everything below each other.
    fn tall(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, group: &[u64], r: Rect) {
        let mut x = r;
        // All strips keep the room the fullest one needs.
        let need = |f: fn(&Track) -> usize| desk.p.all_tracks().map(|t| f(t)).max().unwrap_or(0);
        let rows = need(|t| t.inserts.len() + 2).min(((r.h * 0.34) / SLOT) as usize).max(3);
        let sends = need(|t| t.sends.len() + 1).min(((r.h * 0.2) / strip::ROW) as usize).max(1);
        self.inserts(ui, desk, t, x.take_top(rows as f32 * SLOT));
        x.take_top(8.0);
        strip::sends(ui, desk, &mut self.hand, t, x.take_top(sends as f32 * strip::ROW), sends);
        x.take_top(8.0);
        strip::pan(ui, desk, &mut self.hand, t, x.take_top(28.0));
        x.take_top(4.0);
        strip::width(ui, desk, &mut self.hand, t, x.take_top(28.0));
        x.take_top(8.0);
        strip::output(ui, desk, t, x.take_bottom(23.0));
        x.take_bottom(4.0);
        strip::mute_solo(ui, desk, t, group, x.take_bottom(22.0));
        x.take_bottom(6.0);
        strip::level(ui, desk, &mut self.hand, t, group, x);
    }

    /// Two columns: devices and sends on the left, the level on the right.
    fn low(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, group: &[u64], r: Rect) {
        let mut x = r;
        // In a small window every line counts.
        let gap = if r.h < 190.0 { 3.0 } else { 6.0 };
        let right = x.take_right(64.0);
        x.take_right(8.0);
        strip::level(ui, desk, &mut self.hand, t, group, right);
        strip::output(ui, desk, t, x.take_bottom(23.0));
        x.take_bottom(3.0);
        strip::mute_solo(ui, desk, t, group, x.take_bottom(22.0));
        x.take_bottom(gap);
        if x.h > 150.0 {
            strip::width(ui, desk, &mut self.hand, t, x.take_bottom(28.0));
            x.take_bottom(2.0);
        }
        strip::pan(ui, desk, &mut self.hand, t, x.take_bottom(28.0));
        x.take_bottom(gap);
        // Sends also get the room that the devices leave.
        let left = (x.h - (gap - 3.0) - SLOT * (t.devices().count() + 1) as f32).max(x.h * 0.45);
        let sends = if t.id == MASTER { 0 } else { (t.sends.len() + 1).min((left / strip::ROW) as usize) };
        if sends > 0 {
            strip::sends(ui, desk, &mut self.hand, t, x.take_bottom(sends as f32 * strip::ROW), sends);
            x.take_bottom(gap - 3.0);
        }
        self.inserts(ui, desk, t, x);
    }

    fn slim(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, group: &[u64], r: Rect) {
        let mut x = r;
        let lights = x.take_top(14.0);
        for (i, d) in t.devices().take((lights.w / 12.0) as usize).enumerate() {
            power(ui, desk, t, d, rect(lights.x + 12.0 * i as f32 - 2.0, lights.y, 12.0, lights.h));
        }
        x.take_top(4.0);
        strip::mute_solo(ui, desk, t, group, x.take_bottom(22.0));
        x.take_bottom(6.0);
        strip::pan(ui, desk, &mut self.hand, t, x.take_bottom(28.0));
        x.take_bottom(4.0);
        strip::level(ui, desk, &mut self.hand, t, group, x);
        // Dropped devices go to the end of the chain.
        let moved = ui.drop_target::<DeviceMove>("moved", r);
        let stock = ui.drop_target::<DevicePayload>("stock", r);
        if moved.over.is_some() || stock.over.is_some() {
            ui.p.with_glow(0.8, |p| p.stroke(r.inset(-3.0), theme::R_PLATE, 1.5, theme::DYE));
        }
        if let Some(d) = moved.dropped {
            chain::carry(desk, d.0, t.id, t.inserts.len(), ui.mods().alt);
        }
        if let Some(d) = stock.dropped {
            drop_stock(desk, t.id, t.inserts.len(), &d);
        }
    }

    /// The devices as small rows: light, name; drag them about.
    fn inserts(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, r: Rect) {
        let rows = (r.h / SLOT) as usize;
        let all: Vec<&Device> = t.devices().collect();
        let lead = t.instrument.is_some() as usize;
        // The last row is for adding, or says how many don't fit.
        let shown = if all.len() < rows { all.len() } else { rows.saturating_sub(1) };
        let row = |i: usize| rect(r.x, r.y + SLOT * i as f32, r.w, SLOT);
        for (i, d) in all.iter().take(shown).enumerate() {
            self.slot(ui, desk, t, d, row(i));
        }
        let last = row(shown);
        if rows > 0 {
            let hidden = all.len() - shown;
            let text = if hidden > 0 { format!("{hidden} more") } else { "Effect".into() };
            let resp = strip::add_row(ui, "add effect", last, &text);
            ui.name(&format!("add effect {}", t.name), last);
            ui.tooltip(&resp, || Tip::new("Add an effect"));
            if resp.clicked {
                chain::select(desk, t.id, None);
                self.adder.open(ui, desk, Purpose::Add { track: t.id, spot: Spot::Insert(t.inserts.len()) }, last);
            }
        }
        let move_ = ui.drop_target::<DeviceMove>("moved", r);
        let stock = ui.drop_target::<DevicePayload>("stock", r);
        let y = move_.pointer.y;
        let at = (((y - r.y) / SLOT).round().max(0.0) as usize).clamp(lead, shown);
        if move_.over.is_some() || stock.over.is_some() {
            let y = r.y + SLOT * at as f32;
            ui.p.with_glow(0.8, |p| p.fill(rect(r.x, y - 1.0, r.w, 2.0), 1.0, theme::DYE));
            ui.set_cursor(if ui.mods().alt { Cursor::Copy } else { Cursor::Grabbing });
        }
        if let Some(d) = move_.dropped {
            chain::carry(desk, d.0, t.id, at - lead, ui.mods().alt);
        }
        if let Some(d) = stock.dropped {
            drop_stock(desk, t.id, at - lead, &d);
        }
    }

    fn slot(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, d: &Device, r: Rect) {
        let r = r.inset_xy(0.0, 1.0);
        let hue = hue_of(t);
        let resp = ui.interact(ui.id(("slot", d.id)), r, Sense::CLICK | Sense::DRAG);
        ui.name(&format!("slot {}", d.id), r);
        let on = desk.sel.device == Some(d.id);
        let hover = ui.animate_bool(resp.id.with("hover"), resp.hovered);
        let hair = ui.p.hair();
        let edge = theme::EDGE.mix(theme::BONE_DIM, if on { 1.0 } else { 0.4 * hover });
        ui.p.plate(r, theme::R_CONTROL, theme::PLATE_HI.alpha(0.5 + 0.4 * hover), hair, edge);
        let lamp = rect(r.x, r.y, 18.0, r.h);
        power(ui, desk, t, d, lamp);
        let text = rect(r.x + 18.0, r.y, r.w - 22.0, r.h);
        let color = if d.bypass { theme::BONE_FAINT } else { theme::BONE.alpha(0.8 + 0.2 * hover) };
        tight_name(ui, text, &title(&d.name), &theme::small().color(color));
        ui.tooltip(&resp, || Tip::new(title(&d.name)).value(d.preset.as_deref().map_or(String::new(), innards_song::proper_name)).text("Double-click for its wiring. Drag to move it, with ⌥ to copy."));
        if resp.pressed {
            self.chosen = vec![t.id];
            chain::select(desk, t.id, Some(d.id));
        }
        if resp.drag_started {
            ui.start_drag(DeviceMove(d.id), d.name.clone(), hue);
        }
        if resp.double_clicked {
            dive(ui, desk, Place::Patch { device: d.id, path: vec![] }, r);
        }
        let (mut open, mut double, mut replace, mut remove) = (false, false, false, false);
        ui.context_menu(&resp, |m| {
            open = m.item_with(Icon::DiveIn, "Open the wiring", "");
            double = m.item_with(Icon::Duplicate, "Duplicate", "");
            replace = m.item_with(Icon::Loop, "Replace…", "");
            m.separator();
            remove = m.item_with(Icon::Trash, "Delete", "");
        });
        if open {
            dive(ui, desk, Place::Patch { device: d.id, path: vec![] }, r);
        }
        if double {
            chain::duplicate(desk, d.id);
        }
        if replace {
            self.adder.open(ui, desk, Purpose::Replace { device: d.id }, r);
        }
        if remove {
            chain::remove(desk, d.id);
        }
    }

    fn commands(&mut self, ui: &mut Ui, desk: &mut Desk) {
        let c = |name: &'static str| Command::new(name).category("Mixer");
        let many = !self.chosen.is_empty();
        if ui.command(c("Volume to 0 dB").enabled(many).icon(Icon::Fader)) {
            let all = self.chosen.clone();
            desk.edit("Volume to 0 dB", |p| {
                for id in all {
                    if let Some(t) = p.track_mut(id) {
                        t.strip.gain_db = 0.0;
                    }
                }
            });
        }
        if ui.command(c("No solo, no mute").enabled(desk.p.tracks.iter().any(|t| t.strip.solo || t.strip.mute))) {
            desk.edit("No solo, no mute", |p| {
                let ids: Vec<u64> = p.all_tracks().filter(|t| t.strip.solo || t.strip.mute).map(|t| t.id).collect();
                for id in ids {
                    if let Some(t) = p.track_mut(id) {
                        (t.strip.solo, t.strip.mute) = (false, false);
                    }
                }
            });
        }
        if ui.command(c("Reset loudness").icon(Icon::Undo)) {
            self.analyser.reset();
        }
    }
}

/// A device of this channel is held down for being far too loud: a sign
/// beside the name, with what helps behind it.
fn too_loud(ui: &mut Ui, desk: &mut Desk, t: &Track, d: &Device, peak: f32, at: Rect) {
    let (text, fix) = problems::loudness(&d.patch, peak);
    let resp = ui.interact(ui.id("too loud"), at, Sense::CLICK);
    ui.name(&format!("too loud {}", t.name), at);
    let glow = 0.6 + 0.8 * resp.hovered as u8 as f32;
    ui.p.with_glow(glow, |p| p.icon(Icon::Warning, at.center(), 14.0, theme::WARN));
    ui.tooltip(&resp, || Tip::new(title(&d.name)).text(format!("{text} Click to see what helps.")));
    if resp.hovered {
        ui.set_cursor(Cursor::Pointer);
    }
    let menu = ui.id("too loud menu");
    if resp.clicked {
        ui.toggle_popup(menu, at);
    }
    let (mut mend, mut open) = (false, false);
    ui.menu(menu, |m| {
        m.heading(&title(&d.name));
        mend = fix.is_some_and(|f| m.item_with(Icon::Check, f, ""));
        open = m.item_with(Icon::DiveIn, "Open the wiring", "");
    });
    if mend {
        problems::calm(ui, desk, d.id, peak);
    }
    if open {
        dive(ui, desk, Place::Patch { device: d.id, path: vec![] }, at);
    }
}

/// The light of a device, which is also its switch.
fn power(ui: &mut Ui, desk: &mut Desk, t: &Track, d: &Device, r: Rect) {
    let resp = ui.interact(ui.id(("power", d.id)), r, Sense::CLICK);
    ui.name(&format!("power {}", d.id), r);
    if d.bypass {
        let color = ui.hover_mix(&resp, theme::BONE_FAINT, theme::BONE);
        ui.p.ring(r.center(), 2.75, 1.0, color);
    } else {
        let glow = 0.8 + resp.hovered as u8 as f32;
        ui.p.with_glow(glow, |p| p.circle(r.center(), 2.75, hue_of(t).base));
    }
    let does = if d.bypass { "Switch on" } else { "Bypass" };
    ui.tooltip(&resp, || Tip::new(title(&d.name)).text(if d.bypass { "Click to switch it on." } else { "Click to bypass it." }));
    if resp.clicked {
        desk.edit(does, |p| {
            if let Some(d) = p.device_mut(d.id) {
                d.bypass = !d.bypass;
            }
        });
    }
}

#[cfg(test)]
mod tests;
