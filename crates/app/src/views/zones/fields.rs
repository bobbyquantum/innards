//! Everything about the chosen zone, below the keys.

use innards_dsp::Zone;
use innards_ui::theme;
use innards_ui::widgets::{Button, Dropdown, NumberField, Switch, Unit, ValueRange, section};
use innards_ui::{Align, Cursor, Edit, Icon, Rect, Sense, Tip, Ui, rect};

use super::{Scene, Zones};
use crate::desk::Desk;
use crate::parts::pick::Wish;
use crate::parts::sample_name;
use crate::parts::zones::At;

const ROW: f32 = 26.0;

/// What a field did: how the undo step is called, and the new value.
type Change = Box<dyn FnOnce(&mut Zone)>;

/// Rows of one group.
struct Group {
    r: Rect,
    label: f32,
}

impl Group {
    fn new(ui: &mut Ui, mut r: Rect, title: &str, label: f32) -> Self {
        section(&mut ui.p, r.take_top(20.0), title);
        r.skip_top(4.0);
        Self { r, label }
    }
    fn row(&mut self) -> Rect {
        let r = self.r.take_top(ROW);
        self.r.skip_top(4.0);
        r
    }
    fn labelled(&mut self, ui: &mut Ui, label: &str) -> Rect {
        let mut r = self.row();
        let w = self.label.min(r.w * 0.5);
        ui.p.text_in(r.take_left(w), Align::Left, label, &theme::small().color(theme::BONE_DIM));
        r
    }
}

impl Zones {
    /// `narrow`: the picture above the fields and not beside them.
    pub(super) fn fields(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, i: usize, r: Rect, narrow: bool) {
        let mut r = r;
        const GROUPS: f32 = 5.0;
        let gap = if narrow { 14.0 } else { 22.0 };
        let sound = if narrow { r.take_top(94.0) } else { r.take_left((r.w - GROUPS * (148.0 + gap)).max(200.0)) };
        if narrow {
            r.skip_top(8.0);
        } else {
            r.skip_left(gap);
        }
        self.sound(ui, desk, s, i, sound);
        let w = (r.w - gap * (GROUPS - 1.0)) / GROUPS;
        let mut next = |ui: &mut Ui, title: &str, label: f32| {
            let g = r.take_left(w);
            r.skip_left(gap);
            Group::new(ui, g, title, label)
        };
        let z = &s.zones[i];
        let mut out: Vec<(&'static str, Edit, Change)> = Vec::new();
        let mut number = |ui: &mut Ui, r: Rect, name: &'static str, f: NumberField, v: f32, set: fn(&mut Zone, f32)| {
            let hair = ui.p.hair();
            ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.6), hair, theme::EDGE);
            let mut v = v;
            let e = f.style(theme::number().color(theme::BONE)).show(ui, r, &mut v).edit;
            out.push((name, e, Box::new(move |z| set(z, v))));
        };

        let key = |name| NumberField::new(name).unit(Unit::Key).range(ValueRange::stepped(0.0, 127.0, 1.0));
        let mut g = next(ui, "Keys", 63.0);
        let at = g.labelled(ui, "From");
        number(ui, at, "Zone from", key("Lowest key").tip("Or drag the left edge of the zone."), z.lo as f32, |z, v| {
            z.lo = v as u8;
            z.hi = z.hi.max(z.lo);
        });
        let at = g.labelled(ui, "To");
        number(ui, at, "Zone to", key("Highest key").tip("Or drag the right edge of the zone."), z.hi as f32, |z, v| {
            z.hi = v as u8;
            z.lo = z.lo.min(z.hi);
        });
        let at = g.labelled(ui, "Own pitch");
        let root = key("Own pitch").tip("The key at which the recording sounds as it is. Other keys play it faster or slower.");
        number(ui, at, "Zone pitch", root, z.root, |z, v| z.root = v);

        let share = |name| NumberField::new(name).unit(Unit::Percent);
        let mut g = next(ui, "Struck", 52.0);
        let at = g.labelled(ui, "Softest");
        number(ui, at, "Zone strength", share("Softest").default(0.0).tip("Softer notes don't play this zone. Or drag its lower edge."), z.vel_lo, |z, v| {
            z.vel_lo = v.min(z.vel_hi - 0.01).max(0.0);
        });
        let at = g.labelled(ui, "Hardest");
        number(ui, at, "Zone strength", share("Hardest").default(1.0).tip("Harder notes don't play this zone. Or drag its upper edge."), z.vel_hi, |z, v| {
            z.vel_hi = v.max(z.vel_lo + 0.01).min(1.0);
        });
        let halve = Button::new("Soft and hard").tip("Split into soft and hard", "Two zones on the same keys, one for soft notes and one for hard ones. Then give one of them another sound.");
        let split = halve.show(ui, g.row()).clicked;

        let mut g = next(ui, "Sound", 44.0);
        let level = NumberField::new("Zone level").range(ValueRange::linear(-36.0, 24.0)).unit(Unit::Db).default(0.0);
        let at = g.labelled(ui, "Level");
        number(ui, at, "Zone level", level, z.gain_db, |z, v| z.gain_db = v);
        let pan = NumberField::new("Zone pan").range(ValueRange::linear(-1.0, 1.0)).unit(Unit::Pan).default(0.0);
        let at = g.labelled(ui, "Pan");
        number(ui, at, "Zone pan", pan, z.pan, |z, v| z.pan = v);
        let tune = NumberField::new("Zone tuning").range(ValueRange::linear(-24.0, 24.0)).unit(Unit::Semitones).default(0.0);
        let at = g.labelled(ui, "Tune");
        number(ui, at, "Zone tuning", tune, z.tune, |z, v| z.tune = v);

        let mut g = next(ui, "Part of it", 44.0);
        let at = g.labelled(ui, "Start");
        number(ui, at, "Zone start", share("Start").default(0.0).tip("Where in the recording it begins. Or drag the line in the picture."), z.start, |z, v| {
            z.start = v.min(z.end - 0.001).max(0.0);
        });
        let at = g.labelled(ui, "End");
        number(ui, at, "Zone end", share("End").default(1.0).tip("Where in the recording it ends. Or drag the line in the picture."), z.end, |z, v| {
            z.end = v.max(z.start + 0.001).min(1.0);
        });
        let mut switch = |ui: &mut Ui, r: Rect, name: &'static str, sw: Switch, on: bool, set: fn(&mut Zone, bool)| {
            let mut on = on;
            let e = sw.hue(s.hue).show(ui, r, &mut on).edit;
            out.push((name, e, Box::new(move |z| set(z, on))));
        };
        let back = Switch::new("Backwards").tip("Play the recording from its end to its beginning.");
        switch(ui, g.row(), "Play backwards", back, z.reverse, |z, on| z.reverse = on);

        let mut g = next(ui, "While it plays", 58.0);
        let full = Switch::new("To the end").tip("A short note plays all of it too, as drums do.");
        switch(ui, g.row(), "Play to the end", full, z.one_shot, |z, on| z.one_shot = on);
        let round = Switch::new("Repeats").tip("Goes round for as long as the note is held. Not together with “To the end”.");
        switch(ui, g.row(), "Repeat zone", round, z.looped && !z.one_shot, |z, on| {
            z.looped = on;
            z.one_shot &= !on;
        });
        let most = s.zones.iter().map(|z| z.choke.max(z.round_robin)).max().unwrap_or(0).max(8);
        let names: Vec<String> = std::iter::once("–".into()).chain((1..=most).map(|n| n.to_string())).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut group = |ui: &mut Ui, r: Rect, name: &'static str, tip: &str, v: u8, set: fn(&mut Zone, u8)| {
            let mut n = v as usize;
            let resp = Dropdown::new(name).show(ui, r, &mut n, &names);
            ui.tooltip(&resp, || Tip::new(name).text(tip));
            out.push((name, resp.edit, Box::new(move |z| set(z, n as u8))));
        };
        let at = g.labelled(ui, "Cuts off");
        group(ui, at, "Cuts off", "Zones with the same number cut each other off, as a closed hi-hat stops the open one.", z.choke, |z, n| z.choke = n);
        let at = g.labelled(ui, "Turns");
        group(ui, at, "Takes turns", "Zones on the same key and with the same number take turns, so that repeated notes don't sound like a machine.", z.round_robin, |z, n| z.round_robin = n);

        for (name, e, set) in out {
            if e.changed {
                self.change(desk, s, i, name, set);
            }
            if e.ended {
                self.stroke += 1;
                desk.seal();
            }
        }
        if split {
            self.split_by_strength(desk, s, i);
        }
    }

    /// The recording, with what is left out of it.
    fn sound(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, i: usize, r: Rect) {
        let mut r = r;
        let z = &s.zones[i];
        let mut head = r.take_top(ROW);
        r.skip_top(6.0);
        let bin = Button::icon(Icon::Trash).id("remove zone").ghost().tip_key("Remove zone", "The sound stays in the song.", "del");
        if bin.show(ui, head.take_right(ROW)).clicked {
            return self.remove(desk, s, i);
        }
        head.take_right(4.0);
        let hear = Button::icon(Icon::Play).id("hear zone").ghost().tip("Hear it", "Plays the zone as it is on its keys.");
        if hear.show(ui, head.take_right(ROW)).clicked {
            let key = z.root.round().clamp(z.lo as f32, z.hi as f32) as u8;
            desk.strike(s.track, innards_engine::Event::on(key, (z.vel_lo + z.vel_hi) * 0.5), 0.8);
        }
        head.take_right(6.0);
        let name = sample_name(&z.sample);
        let b = Button::new(&name).id("zone sound").with_icon(Icon::Waveform).align(Align::Left).menu_arrow();
        if b.tip("Replace sound", "Choose from the song, the factory or your disk.").show(ui, head).clicked {
            desk.pick = Some(Wish { to: s.sampler.at(At::Zone(i)), near: ui.p.to_window().apply_rect(head) });
        }

        let hair = ui.p.hair();
        ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.6), hair, theme::EDGE);
        let view = r.inset_xy(6.0, 4.0);
        let columns = (view.w * 1.5) as u32;
        if !self.wave.as_ref().is_some_and(|w| w.0 == z.sample && w.1 == columns && !w.2.is_empty()) {
            let peaks = desk.p.samples.get(&z.sample).map_or(Vec::new(), |s| {
                s.overview(0, s.len(), columns as usize).into_iter().map(|(a, b)| [a, b]).collect()
            });
            self.wave = Some((z.sample.clone(), columns, peaks));
        }
        let peaks = self.wave.as_ref().map_or(&[][..], |w| &w.2);
        if peaks.is_empty() {
            let text = if desk.supply.making(&z.sample) { "Making the sound…" } else { "This sound is missing. Drop another one here." };
            ui.p.text_in(view, Align::Center, text, &theme::small());
            return;
        }
        ui.p.wave(view, peaks, s.hue.base.alpha(0.35), s.hue.base.alpha(0.9));
        let x = |v: f32| view.x + view.w * v;
        ui.p.fill(rect(r.x, r.y, x(z.start) - r.x, r.h), 0.0, theme::FILM.alpha(0.75));
        ui.p.fill(rect(x(z.end), r.y, r.right() - x(z.end), r.h), 0.0, theme::FILM.alpha(0.75));
        for (end, v) in [(false, z.start), (true, z.end)] {
            let name = if end { "end line" } else { "start line" };
            let hit = rect(x(v) - 6.0, r.y, 12.0, r.h);
            let resp = ui.interact(ui.id(name), hit, Sense::DRAG_NOW);
            ui.name(name, hit);
            let on = resp.hovered || resp.held;
            if on {
                ui.set_cursor(Cursor::ResizeX);
            }
            ui.p.vline(x(v), r.y, r.bottom(), if on { 2.0 } else { 1.25 }, if on { theme::BONE } else { theme::BONE_DIM });
            if resp.held && resp.dragging {
                let to = ((resp.pointer.x - view.x) / view.w).clamp(0.0, 1.0);
                self.change(desk, s, i, if end { "Zone end" } else { "Zone start" }, |z| {
                    if end { z.end = to.max(z.start + 0.001) } else { z.start = to.min(z.end - 0.001) }
                });
            }
            if resp.released {
                self.stroke += 1;
                desk.seal();
            }
        }
    }
}
