//! The bar at the top: song, transport, clock, levels.

use innards_song::{MASTER, PPQ, SCALES, TrackKind};
use innards_ui::theme;
use innards_ui::widgets::{Button, Level, Menu, Meter, NumberField, Palette, Unit, ValueRange};
use innards_ui::{Align, Icon, Rect, Response, Sense, Tip, Ui, rect, vec2};

use super::dialogs::Ask;
use super::{SHOW_KEY, Shell};
use crate::desk::Wish;

impl Shell {
    pub(super) fn top(&mut self, ui: &mut Ui, r: Rect) {
        let home = self.desk.depth().len() < 2;
        ui.window_drag_area(r);
        if !home {
            ui.p.fill(r, 0.0, theme::FILM.alpha(0.72));
            let hair = ui.p.hair();
            ui.p.hline(r.x, r.right(), r.bottom(), hair, theme::EDGE);
        }

        let mut left = r;
        left.skip_left(ui.titlebar_buttons().right().max(14.0) + 6.0);
        let mut taken = left.x;
        if !home {
            let start = left.x;
            self.back(ui, &mut left);
            let name = left.x - start + self.song_name(ui, left);
            // In the middle, but never over the name.
            let least = start + name + 12.0;
            // Narrow windows do without the key and the time signature.
            let right = RIGHT_W - if ui.is_touch() { 32.0 } else { 0.0 };
            let mut cells = CELLS.len();
            while cells > 2 && least + transport_w(cells) > r.right() - right {
                cells -= 1;
            }
            let w = transport_w(cells);
            let x = (r.center().x - w / 2.0).min(r.right() - right - w).max(least);
            self.transport(ui, rect(x, r.y, w, r.h), cells);
            taken = x + w;
        }
        self.right_side(ui, r, home, taken);
    }

    /// Inside something: the way out, for those who don't know esc or the
    /// pictures at the side yet.
    fn back(&mut self, ui: &mut Ui, r: &mut Rect) {
        let depth = self.desk.depth();
        let [.., up, _] = depth else { return };
        if depth.len() < 3 {
            return;
        }
        let to = format!("Back to {}", crate::parts::place_name(&self.desk, up));
        // Narrow windows need the room for the transport.
        let (w, b) = match r.w > 1200.0 {
            true => (66.0, Button::new("Back").with_icon(Icon::ChevronLeft)),
            false => (28.0, Button::icon(Icon::ChevronLeft).id("back")),
        };
        let b = b.tip_key(&to, "Or click a picture below.", "esc");
        if b.show(ui, r.take_left(w).centered(w, 28.0)).clicked {
            self.desk.surface();
        }
        r.skip_left(12.0);
    }

    /// Returns the width it takes.
    fn song_name(&mut self, ui: &mut Ui, mut r: Rect) -> f32 {
        let name = self.desk.p.name.clone();
        let left = r.x;
        // Beside it: undo and redo, the transport, and the load with its buttons.
        let free = r.w - if ui.is_touch() { 30.0 } else { 88.0 } - TRANSPORT_W - 190.0;
        let wish = r.w * 0.15;
        let save = [SAVE_W, SAVE_W - 34.0, 0.0].into_iter().zip([wish, 90.0, 0.0]).find(|(w, name)| free >= w + name).map_or(0.0, |s| s.0);
        let room = wish.min(free - save).max(60.0);
        let shown = ui.p.ellipsize(&name, &theme::strong(), room);
        let w = ui.p.text_width(&shown, &theme::strong());
        let at = rect(r.x - 6.0, r.center().y - 14.0, w + 12.0, 28.0);
        let resp = ui.interact(ui.id("song name"), at, Sense::CLICK | Sense::TAB);
        ui.name("song name", at);
        let hover = ui.animate_bool(resp.id.with("hover"), resp.hovered);
        ui.p.fill(at, theme::R_CONTROL, theme::BONE.alpha(0.07 * hover));
        ui.p.text_in(r, Align::Left, &shown, &theme::strong());
        ui.focus_ring(&resp, at, theme::R_CONTROL);
        ui.tooltip(&resp, || Tip::new(name.clone()).text("Click for its name, artist and notes."));
        self.about.name_at = Some(at);
        self.about.open |= resp.clicked || (resp.focused && ui.key_pressed(innards_ui::Key::Enter));
        if self.desk.is_dirty() {
            let dot = rect(r.x + w + 3.0, r.y, 12.0, r.h);
            ui.p.circle(dot.center(), 2.2, theme::BONE_DIM);
            let hover = ui.interact(ui.id("unsaved"), dot, Sense::HOVER);
            ui.tooltip(&hover, || Tip::new("Not saved yet").shortcut("cmd+s"));
        }
        r.skip_left(w + 20.0);
        if save > 0.0 {
            self.save_buttons(ui, r.take_left(save));
            r.skip_left(6.0);
        }
        // For fingers they are in the strip.
        if ui.is_touch() {
            return r.x - left;
        }
        let undo = self.desk.can_undo().map(|s| format!("Undo: {s}"));
        let redo = self.desk.can_redo().map(|s| format!("Redo: {s}"));
        let b = Button::icon(Icon::Undo).enabled(undo.is_some()).tip_key(undo.as_deref().unwrap_or("Undo"), "", "cmd+z");
        if b.show(ui, r.take_left(28.0).centered(28.0, 28.0)).clicked {
            self.desk.undo();
        }
        let b = Button::icon(Icon::Redo).enabled(redo.is_some());
        let b = b.tip_key(redo.as_deref().unwrap_or("Redo"), "", "cmd+shift+z");
        if b.show(ui, r.take_left(28.0).centered(28.0, 28.0)).clicked {
            self.desk.redo();
        }
        r.x - left
    }

    /// Save, and beside it what else can be done with the whole song.
    fn save_buttons(&mut self, ui: &mut Ui, r: Rect) {
        let waker = ui.waker();
        let mut x = r.centered(r.w, 28.0);
        let more = x.take_right(16.0);
        let b = match r.w < SAVE_W {
            true => Button::icon(Icon::Save).id("save song"),
            false => Button::new("Save").with_icon(Icon::Save).id("save song"),
        };
        let text = match (self.desk.is_dirty(), self.desk.has_place()) {
            (true, true) => "There are changes that aren't saved.",
            (_, false) => "It has no file of its own yet.",
            _ => "Everything is saved.",
        };
        // Only what is worth a click stands out.
        let b = if self.desk.is_dirty() { b } else { b.ghost() };
        let resp = b.named("Save song").tip_key("Save the song", text, "cmd+s").show(ui, x);
        if resp.clicked {
            self.dialogs.save(&mut self.desk, waker.clone());
        }
        let resp = ui.interact(ui.id("song menu button"), more, Sense::CLICK | Sense::TAB);
        ui.name("Song menu", more);
        let c = ui.hover_mix(&resp, theme::BONE_DIM, theme::BONE);
        ui.p.icon(Icon::ChevronDown, more.center(), 9.0, c);
        ui.focus_ring(&resp, more, theme::R_CONTROL);
        ui.tooltip(&resp, || Tip::new("Save as, export, open"));
        let id = ui.id("song menu");
        if resp.clicked || (resp.focused && ui.key_pressed(innards_ui::Key::Enter)) {
            ui.toggle_popup(id, r.centered(r.w, 28.0));
        }
        let mut chosen = None;
        ui.menu(id, |m| {
            let mut item = |m: &mut Menu, icon, text, key, what| {
                if m.item_with(icon, text, key) {
                    chosen = Some(what);
                }
            };
            item(m, Icon::Save, "Save", "cmd+s", Do::Save);
            item(m, Icon::Save, "Save as…", "cmd+shift+s", Do::SaveAs);
            if innards_host::WEB {
                item(m, Icon::File, "Download song", "", Do::Download);
            }
            item(m, Icon::Export, "Export audio…", "cmd+e", Do::Export);
            m.separator();
            item(m, Icon::File, "Open a song…", "cmd+o", Do::Open);
            item(m, Icon::Info, "Name, artist and notes", "", Do::About);
        });
        match chosen {
            Some(Do::Save) => self.dialogs.save(&mut self.desk, waker),
            Some(Do::SaveAs) => self.dialogs.save_as(&self.desk, waker),
            Some(Do::Download) => crate::handover::download_song(&mut self.desk),
            Some(Do::Export) => self.dialogs.export_open = true,
            Some(Do::Open) => self.dialogs.guard(&mut self.desk, Ask::Open(Wish::Browse)),
            Some(Do::About) => self.about.open = true,
            None => {}
        }
    }

    fn transport(&mut self, ui: &mut Ui, r: Rect, cells: usize) {
        let mut row = r.flow_x(3.0);
        let mut cell = |w: f32| row.next_centered(w, 30.0);
        self.transport_buttons(ui, &mut cell);
        cell(4.0);
        self.readout(ui, cell(readout_w(cells)), cells);
    }

    /// `cell` gives the next place, so wide.
    pub(super) fn transport_buttons(&mut self, ui: &mut Ui, cell: &mut dyn FnMut(f32) -> Rect) {
        let playing = self.desk.playing();
        let b = Button::icon(Icon::Rewind).tip_key("To the start", "", "enter");
        if b.show(ui, cell(30.0)).clicked {
            self.desk.locate(0);
        }
        let icon = if playing { Icon::Stop } else { Icon::Play };
        let play = Button::icon(icon).id("play").on(playing).tip_key("Play / stop", "Stops where it started.", "space");
        let at = cell(38.0);
        self.play_at = Some(at);
        if play.show(ui, at).clicked {
            self.desk.toggle_play();
        }
        self.record_button(ui, cell(34.0));
        let looping = Button::icon(Icon::Loop).on(self.desk.p.loop_on);
        if looping.tip_key("Loop", "Drag over the ruler to set the range.", "l").show(ui, cell(30.0)).clicked {
            self.desk.toggle_loop();
        }
        let b = Button::icon(Icon::Follow).on(self.desk.follow);
        if b.tip_key("Follow the playhead", "The view moves along while playing.", "f").show(ui, cell(30.0)).clicked {
            self.desk.follow = !self.desk.follow;
        }
        let b = Button::icon(Icon::Metronome).on(self.desk.metronome).tip_key("Metronome", "", "k");
        if b.show(ui, cell(30.0)).clicked {
            self.desk.set_metronome(!self.desk.metronome);
        }
        let at = cell(COUNT_W - 3.0);
        self.count_in(ui, Rect { x: at.x - 3.0, ..at });
    }

    /// Red at all times, so that nobody has to look for it. Filled while it
    /// records, with a ring on every beat.
    pub(super) fn record_button(&mut self, ui: &mut Ui, at: Rect) {
        let recording = self.desk.is_recording();
        let on = recording || self.desk.is_about_to_record();
        let track = self.desk.sel.track.and_then(|t| self.desk.p.track(t));
        let what = match track.map(|t| (t.kind, &t.name)) {
            _ if on => "Once more ends it. What was recorded stays on the track.".into(),
            Some((TrackKind::Instrument, name)) => format!("The notes you play, on \u{201c}{name}\u{201d}, and every knob you move meanwhile."),
            Some((TrackKind::Audio, name)) => format!("The microphone, on \u{201c}{name}\u{201d}, and every knob you move meanwhile."),
            _ => "First select a track: an instrument for notes, an audio track for the microphone.".into(),
        };
        let b = Button::icon(Icon::Record).on(on).solid().hue(theme::DYE_HUE);
        let resp = b.tip_key("Record", &what, "r").show(ui, at);
        ui.name("Record", at);
        if !on {
            let size = if at.h < 34.0 { 20.0 } else { 24.0 };
            let c = ui.hover_mix(&resp, theme::DYE.alpha(0.9), theme::DYE);
            ui.p.icon(Icon::Record, at.center(), size, c);
        }
        if resp.clicked {
            self.desk.record();
        }
        if recording {
            let at_beat = self.desk.counting().map_or(self.desk.now(), |left| -left);
            let beat = (at_beat / PPQ as f64).rem_euclid(1.0) as f32;
            ui.p.with_glow(1.5, |p| p.ring(at.center(), at.h * 0.5 + beat * 6.0, 1.2, theme::DYE.alpha(0.8 * (1.0 - beat))));
        }
    }

    /// Beside the metronome: how many bars of it come before a recording.
    fn count_in(&mut self, ui: &mut Ui, r: Rect) {
        let bars = self.desk.count_in();
        let resp = ui.interact(ui.id("count-in"), r, Sense::CLICK | Sense::TAB);
        ui.name("Count-in", r);
        let menu = ui.id("count-in menu");
        let c = ui.hover_mix(&resp, theme::BONE_DIM, theme::BONE);
        let mut x = r;
        ui.p.icon(Icon::ChevronDown, x.take_right(10.0).center(), 8.0, c);
        if bars > 0 {
            ui.p.text_in(x, Align::Right, &bars.to_string(), &theme::number().size(11.0).color(c));
        }
        ui.focus_ring(&resp, r, theme::R_CONTROL);
        ui.tooltip(&resp, || {
            Tip::new(format!("Count-in: {}", COUNTS[bars as usize].to_lowercase())).text("Metronome before a recording starts.")
        });
        if resp.clicked || (resp.focused && ui.key_pressed(innards_ui::Key::Enter)) {
            ui.toggle_popup(menu, r);
        }
        ui.menu(menu, |m| {
            m.heading("Count-in before recording");
            for (i, name) in COUNTS.into_iter().enumerate() {
                if m.check(name, i == bars as usize) {
                    self.desk.set_count_in(i as u8);
                }
            }
        });
    }

    /// Where we are, how fast, in what time and key: one plate, four windows.
    pub(super) fn readout(&mut self, ui: &mut Ui, r: Rect, cells: usize) {
        let hair = ui.p.hair();
        ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.75), hair, theme::EDGE);
        let mut x = r;
        for (i, w) in CELLS.into_iter().enumerate().take(cells) {
            let c = x.take_left(w);
            match i {
                0 => self.clock(ui, c),
                1 => self.tempo(ui, c),
                2 => self.signature(ui, c),
                _ => self.key(ui, c),
            }
            if i + 1 < cells {
                ui.p.vline(c.right(), r.y + 6.0, r.bottom() - 6.0, hair, theme::EDGE);
            }
        }
    }

    pub(super) fn clock(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.desk.now().max(0.0);
        let (beats, unit) = self.desk.p.signature;
        let beat = PPQ as f64 * 4.0 / unit as f64;
        let bar = beat * beats as f64;
        let places = [(t / bar) as i64 + 1, (t % bar / beat) as i64 + 1, (t % beat / (beat / 4.0)) as i64 + 1];
        if let Some(left) = self.desk.counting() {
            return self.countdown(ui, r, left, beat, beats as usize);
        }
        // A breath of light on every beat.
        let pulse = if self.desk.playing() { 1.0 - ((t % beat / beat) as f32 * 2.5).min(1.0) } else { 0.0 };
        let st = theme::number().size(20.0);
        // Every number has its place, so that nothing jumps about.
        let digit = ui.p.text_width("0", &st);
        let lit = theme::BONE.mix(theme::DYE, pulse * 0.35);
        let widths = [digit * 3.0, digit, digit];
        let gap = 9.0;
        let mut x = r.centered(widths.iter().sum::<f32>() + 2.0 * gap, r.h);
        for (i, (n, w)) in places.into_iter().zip(widths).enumerate() {
            let c = if i == 0 { lit } else { lit.alpha(0.86 - 0.22 * i as f32) };
            let at = x.take_left(w);
            // Not every font has digits of one width: rather a little further
            // to the left than cut off.
            let at = if i == 0 { rect(at.x - digit, at.y, at.w + digit, at.h) } else { at };
            ui.p.with_glow(if i < 2 { pulse * 0.6 } else { 0.0 }, |p| p.text_in(at, Align::Right, &n.to_string(), &st.color(c)));
            if i < 2 {
                let dot = x.take_left(gap);
                ui.p.circle(vec2(dot.center().x, r.center().y + 5.5), 1.1, theme::BONE_DIM);
            }
        }
        ui.name("clock", r);
        let hover = ui.interact(ui.id("clock"), r, Sense::HOVER);
        let s = self.desk.p.tempo_map().seconds(t);
        ui.tooltip(&hover, || Tip::new(format!("{}:{:06.3}", s as i64 / 60, s % 60.0)).text("Bar, beat, sixteenth."));
    }

    /// In place of the clock while a recording is counted in: how many beats
    /// are left, and a row of lights for each bar that go out one by one.
    fn countdown(&mut self, ui: &mut Ui, r: Rect, left: f64, beat: f64, in_bar: usize) {
        let n = (left / beat - 1e-3).ceil().max(1.0) as usize;
        let fresh = (left / beat - (n - 1) as f64).clamp(0.0, 1.0) as f32;
        let mut x = r.inset_xy(12.0, 0.0);
        let st = theme::number().size(20.0).color(theme::DYE);
        ui.p.with_glow(0.3 + fresh * 1.2, |p| p.text_in(x.take_left(28.0), Align::Center, &n.to_string(), &st));
        x.take_left(8.0);
        let rows = (self.desk.count_in() as usize).max(n.div_ceil(in_bar));
        let step = (x.w / in_bar as f32).min(11.0);
        for i in 0..rows * in_bar {
            let (row, col) = (i / in_bar, i % in_bar);
            let y = r.center().y + (row as f32 - (rows - 1) as f32 * 0.5) * 9.0;
            // The last beats are at the end.
            let on = rows * in_bar - i <= n;
            let c = if on { theme::DYE } else { theme::BONE_FAINT };
            let now = rows * in_bar - i == n;
            ui.p.with_glow(if now { fresh * 1.5 } else { 0.0 }, |p| {
                p.circle(vec2(x.x + (col as f32 + 0.5) * step, y), (step * 0.24).min(2.4), c);
            });
        }
        ui.name("counting in", r);
    }

    fn set_tempo(&mut self, bpm: f64) {
        let now = self.desk.now();
        self.desk.drag("Tempo", 1, |p| {
            let i = p.tempo.iter().rposition(|t| t.tick as f64 <= now).unwrap_or(0);
            let next = p.tempo.get(i + 1).copied();
            if let Some(t) = p.tempo.get_mut(i) {
                // In a glide it already goes faster or slower than it began.
                let u = next.filter(|n| t.glide && n.tick > t.tick).map_or(0.0, |n| (now - t.tick as f64) / (n.tick - t.tick) as f64);
                let run = next.map_or(0.0, |n| (n.bpm - t.bpm) * u);
                t.bpm = (bpm - run).clamp(30.0, 300.0);
            }
        });
    }

    /// Another tempo from the playhead on; the field is ready for its number.
    pub(super) fn change_tempo_here(&mut self, ui: &mut Ui) {
        let bar = self.desk.p.bar();
        let at = if self.desk.playing() { (self.desk.now() / bar as f64).round() as i64 * bar } else { self.desk.cursor };
        if at <= 0 {
            return self.desk.notice("Put the playhead where the tempo is to change");
        }
        crate::views::arrange::add_tempo(&mut self.desk, at);
        if let Some(id) = self.tempo_id.filter(|_| !self.desk.playing()) {
            ui.set_focus(id);
        }
        let n = at / bar + 1;
        self.desk.notice(format!("Another tempo from bar {n} on. Type it, or drag the number."));
    }

    fn tempo(&mut self, ui: &mut Ui, mut r: Rect) {
        let mut bpm = self.desk.p.tempo_map().bpm_at(self.desk.now()) as f32;
        let tap = r.take_right(30.0);
        let field = NumberField::new("Tempo").unit(Unit::Tenths).range(ValueRange::stepped(30.0, 300.0, 0.1)).travel(1600.0);
        let resp = field.tip("Beats per minute. Drag, or point at it and type. Right-click to change it from the playhead on.").show(ui, r, &mut bpm);
        self.tempo_id = Some(resp.id);
        let (mut here, mut tap_it) = (false, false);
        ui.context_menu(&resp, |m| {
            here = m.item_with(Icon::Tempo, "Change tempo here", "");
            tap_it = m.item_with(Icon::Metronome, "Tap the tempo", "shift+t");
        });
        if here {
            self.change_tempo_here(ui);
        }
        if tap_it {
            self.tap(ui.time());
        }
        if resp.changed() {
            self.set_tempo(bpm as f64);
        }
        if resp.edit.ended {
            self.desk.seal();
        }
        // Lights up with every tap.
        let id = ui.id("tap");
        let since = self.taps.last().map_or(1.0, |t| (ui.time() - t) as f32);
        if since < 0.4 {
            ui.request_redraw();
        }
        let light = (1.0 - since / 0.4).max(0.0);
        let resp = ui.interact(id, tap, Sense::CLICK | Sense::TAB);
        ui.name("Tap tempo", tap);
        let color = ui.hover_mix(&resp, theme::BONE_DIM, theme::BONE).mix(theme::DYE, light);
        ui.p.with_glow(light, |p| p.text_in(tap, Align::Center, "TAP", &theme::engraved().size(theme::T_TINY).color(color)));
        ui.tooltip(&resp, || Tip::new("Tap the tempo").text("Click in time, four times or more.").shortcut("shift+t"));
        if resp.pressed {
            self.tap(ui.time());
        }
    }

    /// One tap; from the second on they set the tempo.
    pub(super) fn tap(&mut self, now: f64) {
        if self.taps.last().is_some_and(|t| now - t > 2.2) {
            self.taps.clear();
            self.desk.seal();
        }
        self.taps.push(now);
        let n = self.taps.len();
        // The last eight count.
        let first = n.saturating_sub(9);
        if n - first > 1 {
            let each = (now - self.taps[first]) / (n - 1 - first) as f64;
            let bpm = (60.0 / each).clamp(30.0, 300.0);
            // Nobody taps tenths.
            self.set_tempo(if n > 4 { bpm.round() } else { (bpm * 10.0).round() / 10.0 });
        }
    }

    fn signature(&mut self, ui: &mut Ui, r: Rect) {
        let (beats, unit) = self.desk.p.signature;
        let text = format!("{beats}/{unit}");
        let resp = cell_button(ui, "Time signature", r, &text, "Beats in a bar, and which note is a beat.");
        let id = ui.id("signature menu");
        if resp.clicked {
            ui.toggle_popup(id, r);
        }
        let mut new = (beats, unit);
        ui.menu(id, |m| {
            for s in [(4, 4), (3, 4), (6, 8), (2, 4), (5, 4), (7, 8), (12, 8)] {
                if m.check(&format!("{}/{}", s.0, s.1), s == (beats, unit)) {
                    new = s;
                }
            }
            m.separator();
            m.submenu("Beats in a bar", |m| {
                for n in 1..=16 {
                    if m.check(&n.to_string(), n == beats) {
                        new.0 = n;
                    }
                }
            });
            m.submenu("One beat is", |m| {
                for (n, name) in [(2, "a half note"), (4, "a quarter note"), (8, "an eighth note"), (16, "a sixteenth note")] {
                    if m.check(name, n == unit) {
                        new.1 = n;
                    }
                }
            });
        });
        if new != (beats, unit) {
            self.desk.edit("Time signature", |p| p.signature = new);
        }
    }

    fn key(&mut self, ui: &mut Ui, r: Rect) {
        let name = self.desk.p.key.name();
        let resp = cell_button(ui, "Key of the song", r, &name, "For the piano roll, autotune and chords.");
        let id = ui.id("song key menu");
        if resp.clicked {
            ui.toggle_popup(id, r);
        }
        let mut key = self.desk.p.key;
        ui.menu(id, |m| {
            m.submenu("Root", |m| {
                for root in 0..12 {
                    let k = innards_song::Key { root, ..key };
                    if m.check(k.spell(root), key.root == root) {
                        key.root = root;
                    }
                }
            });
            m.separator();
            for (i, s) in SCALES.iter().enumerate() {
                if m.check(s.0, key.scale == i as u8) {
                    key.scale = i as u8;
                }
            }
        });
        if key != self.desk.p.key {
            self.desk.edit("Key", |p| p.key = key);
        }
    }

    pub(super) fn right_side(&mut self, ui: &mut Ui, mut r: Rect, home: bool, taken: f32) {
        r.take_right(10.0);
        let icon = |r: &mut Rect| r.take_right(32.0).centered(30.0, 30.0);
        let b = Button::icon(Icon::Search).tip_key("Do anything", "Commands, devices, presets, songs by name.", "cmd+k");
        // For fingers it is in the strip.
        if home || !ui.is_touch() {
            let at = icon(&mut r);
            self.search_at = Some(at);
            if b.show(ui, at).clicked {
                Palette::open(ui);
            }
        }
        let b = Button::icon(Icon::Settings).tip_key("Settings", "", "cmd+,");
        if b.show(ui, icon(&mut r)).clicked {
            self.dialogs.settings_open = true;
        }
        if home {
            return;
        }
        let b = Button::icon(Icon::Sampler).on(self.browser_open).tip_key("Browser", "Devices, presets, samples.", "cmd+b");
        if b.show(ui, icon(&mut r)).clicked {
            self.browser_open = !self.browser_open;
        }
        let b = Button::icon(Icon::Eye).tip_key("Visualiser", "The song as a stage: its lanes, its singers, its words.", SHOW_KEY);
        let at = icon(&mut r);
        ui.name("visualiser button", at);
        if b.show(ui, at).clicked {
            self.show.open();
        }
        let (lo, hi) = self.keys.range();
        let tip = format!(
            "Letters play {} to {}. Z and X change the octave, C and V the strength, R records.",
            self.desk.p.key.note_name(lo),
            self.desk.p.key.note_name(hi)
        );
        let b = Button::icon(Icon::Piano).on(self.keys.on).tip_key("Play with the letter keys", &tip, "cmd+shift+k");
        let at = icon(&mut r);
        self.piano_at = Some(at);
        if b.show(ui, at).clicked {
            self.keys.on = !self.keys.on;
        }
        r.take_right(10.0);
        self.load(ui, r.take_right(30.0));
        r.take_right(12.0);
        let m = self.desk.level(MASTER);
        let channels = [0, 1].map(|c| Level { peak: m.peak[c], rms: m.rms[c] });
        // As much as the transport leaves.
        let w = (r.right() - taken - 14.0).min(110.0);
        if w >= 24.0 {
            Meter::new("master").graded().horizontal().show(ui, r.take_right(w).centered(w, 10.0), &channels);
        }
        r.take_right(12.0);
        if r.right() - taken > 130.0 {
            self.ear.draw(ui, r.take_right(120.0).centered(120.0, 28.0));
        }
    }

    /// How much of its time the sound engine needs. Quiet as long as all is
    /// well.
    pub(super) fn load(&mut self, ui: &mut Ui, r: Rect) {
        // The engine's number is a peak that falls slowly; only its steps
        // need smoothing, or short overloads would go unseen.
        let load = ui.animate_with(ui.id("load"), 0.0, self.desk.studio.load(), 12.0);
        let color = match load {
            l if l > 0.95 => theme::HOT,
            l if l > 0.7 => theme::WARN,
            _ => theme::BONE_DIM,
        };
        let mut x = r.centered(r.w, 20.0);
        let bar = x.take_bottom(3.0);
        let st = theme::number().size(11.0).color(color);
        ui.p.text_in(x, Align::Center, &format!("{:.0}%", load * 100.0), &st);
        ui.p.fill(bar, 1.5, theme::BONE.alpha(0.10));
        let full = Rect { w: bar.w * load.min(1.0), ..bar };
        ui.p.with_glow(((load - 0.7) * 3.0).clamp(0.0, 1.0), |p| p.fill(full, 1.5, color));
        ui.name("load", r);
        let hover = ui.interact(ui.id("load"), r, Sense::HOVER);
        let what = match load {
            l if l > 0.95 => "Too much to do: it will crackle. Right-click a busy track and turn it into audio.",
            l if l > 0.7 => "Getting busy. Above 100% it crackles.",
            _ => "The share of its time the sound engine needs. Plenty left.",
        };
        ui.tooltip(&hover, || Tip::new(format!("Engine: {:.0}% busy", load * 100.0)).text(what));
    }
}

/// The choices of bars to count in, from 0.
const COUNTS: [&str; 3] = ["None", "1 bar", "2 bars"];
/// The save button with its word, and the arrow beside it.
const SAVE_W: f32 = 84.0;

/// What the menu beside the save button offers.
enum Do {
    Save,
    SaveAs,
    Download,
    Export,
    Open,
    About,
}

const COUNT_W: f32 = 25.0;

/// Clock, tempo, signature, key.
const CELLS: [f32; 4] = [104.0, 86.0, 48.0, 92.0];
/// With the first `n` cells.
pub(super) fn readout_w(n: usize) -> f32 {
    CELLS[..n].iter().sum()
}
/// Its buttons, the count-in and the readout.
const TRANSPORT_W: f32 = 6.0 * 33.0 + 4.0 + COUNT_W + 15.0 + CELLS[0] + CELLS[1] + CELLS[2] + CELLS[3];
fn transport_w(cells: usize) -> f32 {
    TRANSPORT_W - readout_w(CELLS.len()) + readout_w(cells)
}
/// The buttons at the right with the load.
const RIGHT_W: f32 = 210.0;

/// A window of the readout that opens a menu.
fn cell_button(ui: &mut Ui, name: &str, r: Rect, text: &str, tip: &str) -> Response {
    let resp = ui.interact(ui.id(name), r, Sense::CLICK | Sense::TAB);
    ui.name(name, r);
    let hover = ui.animate_bool(resp.id.with("hover"), resp.hovered);
    ui.p.fill(r.inset(2.0), theme::R_CONTROL - 1.0, theme::BONE.alpha(0.07 * hover));
    let st = theme::body().color(theme::BONE_DIM.mix(theme::BONE, 0.45 + 0.55 * hover));
    let shown = ui.p.ellipsize(text, &st, r.w - 10.0);
    ui.p.text_in(r, Align::Center, &shown, &st);
    ui.tooltip(&resp, || Tip::new(name).text(tip));
    ui.focus_ring(&resp, r, theme::R_CONTROL);
    let key = resp.focused && ui.key_pressed(innards_ui::Key::Enter);
    Response { clicked: resp.clicked || key, ..resp }
}
