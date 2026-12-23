//! The bar at the top: song, transport, clock, levels.

use innards_song::{MASTER, PPQ, SCALES};
use innards_ui::theme::{self, NEUTRAL};
use innards_ui::widgets::{Button, Level, Meter, NumberField, Palette, Unit, ValueRange};
use innards_ui::{Align, Icon, Rect, Tip, Ui, rect};

use super::Shell;

impl Shell {
    pub(super) fn top(&mut self, ui: &mut Ui, r: Rect) {
        ui.p.fill(r, 0.0, theme::FILM.alpha(0.72));
        let hair = ui.p.hair();
        ui.p.hline(r.x, r.right(), r.bottom(), hair, theme::EDGE);
        ui.window_drag_area(r);

        let mut left = r;
        left.skip_left(ui.titlebar_buttons().right().max(14.0) + 6.0);
        let home = self.desk.depth().len() < 2;
        if home {
            ui.p.text_in(left, Align::Left, "innards", &theme::engraved().size(theme::T_BODY).color(theme::BONE));
        } else {
            self.song_name(ui, left);
            let w = 470.0_f32.min(r.w * 0.5);
            self.transport(ui, rect(r.center().x - w / 2.0, r.y, w, r.h));
        }
        self.right_side(ui, r, home);
    }

    fn song_name(&mut self, ui: &mut Ui, mut r: Rect) {
        let name = self.desk.p.name.clone();
        let room = (r.w * 0.22).max(60.0);
        let shown = ui.p.ellipsize(&name, &theme::strong(), room);
        let w = ui.p.text_in(r, Align::Left, &shown, &theme::strong());
        if self.desk.is_dirty() {
            ui.p.circle(innards_ui::vec2(r.x + w + 9.0, r.center().y), 2.2, theme::BONE_DIM);
        }
        r.skip_left(w + 20.0);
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
    }

    fn transport(&mut self, ui: &mut Ui, r: Rect) {
        let mut row = r.flow_x(4.0);
        let mut cell = |w: f32| row.next_centered(w, 30.0);
        let (playing, recording) = (self.desk.playing(), self.desk.is_recording());

        let b = Button::icon(Icon::Rewind).tip_key("To the start", "", "enter");
        if b.show(ui, cell(30.0)).clicked {
            self.desk.locate(0);
        }
        let icon = if playing { Icon::Stop } else { Icon::Play };
        let play = Button::icon(icon).id("play").on(playing).tip_key("Play / stop", "Stops where it started.", "space");
        if play.show(ui, cell(36.0)).clicked {
            self.desk.toggle_play();
        }
        let at = cell(30.0);
        let red = innards_ui::theme::Hue { base: theme::DYE, ..NEUTRAL };
        let tip = "Notes on an instrument track, the microphone on an audio track.";
        if Button::icon(Icon::Record).on(recording).hue(red).tip_key("Record", tip, "r").show(ui, at).clicked {
            self.desk.record();
        }
        if recording {
            let beat = (self.desk.now() / PPQ as f64).fract() as f32;
            ui.p.with_glow(1.5, |p| p.ring(at.center(), 9.0 + beat * 5.0, 1.2, theme::DYE.alpha(0.8 * (1.0 - beat))));
        }
        let looping = Button::icon(Icon::Loop).on(self.desk.p.loop_on);
        if looping.tip_key("Loop", "Drag over the ruler to set the range.", "l").show(ui, cell(30.0)).clicked {
            self.desk.toggle_loop();
        }
        let b = Button::icon(Icon::Metronome).on(self.desk.metronome).tip_key("Metronome", "", "k");
        if b.show(ui, cell(30.0)).clicked {
            self.desk.set_metronome(!self.desk.metronome);
        }
        self.clock(ui, cell(112.0));
        self.tempo(ui, cell(64.0));
        self.key(ui, cell(110.0));
    }

    fn clock(&mut self, ui: &mut Ui, r: Rect) {
        let t = self.desk.now().max(0.0);
        let (beats, unit) = self.desk.p.signature;
        let beat = PPQ as f64 * 4.0 / unit as f64;
        let bar = beat * beats as f64;
        let text = format!(
            "{:>3}.{}.{}",
            (t / bar) as i64 + 1,
            (t % bar / beat) as i64 + 1,
            (t % beat / (beat / 4.0)) as i64 + 1
        );
        // A breath of light on every beat.
        let pulse = if self.desk.playing() { 1.0 - ((t % beat / beat) as f32 * 2.5).min(1.0) } else { 0.0 };
        let st = theme::number().size(21.0).color(theme::BONE.mix(theme::DYE, pulse * 0.35));
        ui.p.with_glow(pulse * 0.7, |p| p.text_in(r, Align::Center, &text, &st));
        ui.name("clock", r);
        let hover = ui.interact(ui.id("clock"), r, innards_ui::Sense::HOVER);
        let s = self.desk.p.tempo_map().seconds(t);
        ui.tooltip(&hover, || Tip::new(format!("{}:{:06.3}", s as i64 / 60, s % 60.0)).text("Bar, beat, sixteenth."));
    }

    fn tempo(&mut self, ui: &mut Ui, r: Rect) {
        let now = self.desk.now();
        let mut bpm = self.desk.p.tempo_map().bpm_at(now) as f32;
        let field = NumberField::new("Tempo").unit(Unit::None).range(ValueRange::stepped(30.0, 300.0, 0.1)).travel(1600.0);
        let resp = field.tip("Beats per minute. Drag, or double-click to type.").show(ui, r, &mut bpm);
        if resp.changed() {
            self.desk.drag("Tempo", 1, |p| {
                let i = p.tempo.iter().rposition(|t| t.tick as f64 <= now).unwrap_or(0);
                if let Some(t) = p.tempo.get_mut(i) {
                    t.bpm = bpm as f64;
                }
            });
        }
        if resp.edit.ended {
            self.desk.seal();
        }
    }

    fn key(&mut self, ui: &mut Ui, r: Rect) {
        let name = self.desk.p.key.name();
        let b = Button::new(&name).id("song key").ghost().tip("Key of the song", "For the piano roll, autotune and chords.");
        let resp = b.show(ui, r);
        let id = ui.id("song key menu");
        if resp.clicked {
            ui.toggle_popup(id, r);
        }
        let mut key = self.desk.p.key;
        ui.menu(id, |m| {
            m.submenu("Root", |m| {
                for (i, n) in innards_song::NOTE_NAMES.iter().enumerate() {
                    if m.check(n, key.root == i as u8) {
                        key.root = i as u8;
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

    fn right_side(&mut self, ui: &mut Ui, mut r: Rect, home: bool) {
        r.take_right(10.0);
        let icon = |r: &mut Rect| r.take_right(32.0).centered(30.0, 30.0);
        let b = Button::icon(Icon::Search).tip_key("Do anything", "Commands, devices, presets, songs by name.", "cmd+k");
        if b.show(ui, icon(&mut r)).clicked {
            Palette::open(ui);
        }
        if home {
            return;
        }
        let b = Button::icon(Icon::Sampler).on(self.browser_open).tip_key("Browser", "Devices, presets, samples.", "cmd+b");
        if b.show(ui, icon(&mut r)).clicked {
            self.browser_open = !self.browser_open;
        }
        let (lo, hi) = self.keys.range();
        let tip = format!(
            "Letters play {} to {}. Z and X change the octave, C and V the strength.",
            innards_song::note_name(lo),
            innards_song::note_name(hi)
        );
        let b = Button::icon(Icon::Piano).on(self.keys.on).tip_key("Play with the letter keys", &tip, "cmd+shift+k");
        if b.show(ui, icon(&mut r)).clicked {
            self.keys.on = !self.keys.on;
        }
        r.take_right(8.0);
        self.load(ui, r.take_right(36.0));
        let m = self.desk.level(MASTER);
        let channels = [0, 1].map(|c| Level { peak: m.peak[c], rms: m.rms[c] });
        Meter::new("master").graded().horizontal().show(ui, r.take_right(110.0).centered(110.0, 10.0), &channels);
        r.take_right(10.0);
        if r.w > 900.0 {
            self.ear.draw(ui, r.take_right(120.0).centered(120.0, 28.0));
        }
    }

    fn load(&mut self, ui: &mut Ui, r: Rect) {
        let load = self.desk.studio.load();
        let color = if load > 0.85 { theme::HOT } else { theme::BONE_DIM };
        ui.p.text_in(r, Align::Center, &format!("{:.0}%", load * 100.0), &theme::number().color(color));
        let hover = ui.interact(ui.id("load"), r, innards_ui::Sense::HOVER);
        let ms = self.desk.studio.latency() as f32 / self.desk.studio.sample_rate() * 1000.0;
        let out = format!("Playing through {}. The mix is delayed by {ms:.0} ms to keep every track in time.", self.desk.output_name());
        ui.tooltip(&hover, || Tip::new("Sound engine load").text(&out));
    }
}
