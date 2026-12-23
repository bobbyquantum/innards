//! The strip above the waveform and the controls below it.

use innards_song::file::FACTORY;
use innards_song::{Content, proper_name};
use innards_ui::theme;
use innards_ui::widgets::{Button, NumberField, ScrollArea, Segmented, Slider, Switch, TextField, TextStatus, Unit, ValueRange, section};
use innards_ui::{Align, Icon, Path, Rect, Tip, Ui, rect, vec2};

use super::ops::{Op, longest_blend};
use super::subject::{Subject, Window};
use super::{Found, SampleView, clock, facts, faint};
use crate::desk::{Desk, Place};
use crate::sung::Wanted;
use crate::versions;

/// Height of the controls under the waveform.
pub const HEIGHT: f32 = 146.0;
const ROW: f32 = 26.0;
const GAP: f32 = 4.0;

/// Rows of one section, from top to bottom.
struct Rows(Rect);

impl Rows {
    /// `w` is the usual width and the one in narrow windows.
    fn new(ui: &mut Ui, area: &mut Rect, w: (f32, f32), tight: bool, title: &str) -> Self {
        let mut r = area.take_left(if tight { w.1 } else { w.0 });
        area.skip_left(if tight { 14.0 } else { 20.0 });
        section(&mut ui.p, r.take_top(20.0), title);
        r.skip_top(4.0);
        Self(r)
    }
    fn next(&mut self) -> Rect {
        let r = self.0.take_top(ROW);
        self.0.skip_top(GAP);
        r
    }
    /// A word on the left; the rest for a control.
    fn labelled(&mut self, ui: &mut Ui, label: &str, w: f32) -> Rect {
        let mut r = self.next();
        ui.p.text_in(r.take_left(w), Align::Left, label, &faint());
        r
    }
}

/// A number in a dark well.
fn number(ui: &mut Ui, r: Rect, field: NumberField, v: &mut f32) -> innards_ui::Response {
    let hair = ui.p.hair();
    ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.6), hair, theme::EDGE);
    field.style(theme::number().color(theme::BONE)).align(Align::Center).show(ui, r, v)
}

impl SampleView {
    pub(super) fn strip(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, r: Rect, small: bool) {
        let hair = ui.p.hair();
        ui.p.hline(r.x, r.right(), r.bottom(), hair, theme::EDGE);
        let mut r = r.inset_xy(if small { 6.0 } else { 12.0 }, if small { 2.0 } else { 8.0 });
        let h = r.h;
        let on = self.player.is_on();
        let play = Button::icon(if on { Icon::Stop } else { Icon::Play }).id("hear").ghost().on(on).hue(s.hue);
        if play.tip_key("Hear it", "The selection, or from the cursor on.", "p").show(ui, r.take_left(h)).clicked {
            self.play_or_stop(desk, s);
        }
        r.skip_left(8.0);

        let fit = Button::icon(Icon::Fit).id("fit").ghost();
        if fit.tip_key("Show everything", "Scroll over the waveform to zoom in.", "w").show(ui, r.take_right(h)).clicked {
            self.show_all(s, small);
        }
        r.take_right(4.0);
        let pitch = Button::icon(Icon::Voice).id("sung").ghost().on(self.prefs.pitch).hue(s.hue);
        if pitch.tip_key("Sung notes", "Follow the pitch of a voice or solo instrument, over the notes of the song's key.", "n").show(ui, r.take_right(h)).clicked {
            self.prefs.pitch = !self.prefs.pitch;
        }
        r.take_right(4.0);
        let spectrogram = Button::icon(Icon::Layers).id("spectrogram").ghost().on(self.prefs.spectrogram).hue(s.hue);
        if spectrogram.tip_key("Spectrogram", "Show which frequencies sound when, above the waveform.", "s").show(ui, r.take_right(h)).clicked {
            self.prefs.spectrogram = !self.prefs.spectrogram;
        }
        r.take_right(12.0);
        if self.prefs.pitch && !small {
            let sing = Button::new("Sing this with a voice").framed();
            let sing = sing.tip("Sing this with a voice", "A new track where a singer performs the same melody, just as it was sung.");
            let at = r.take_right(sing.width(ui, h));
            if sing.show(ui, at).clicked {
                self.hear(desk, s, Wanted::Voice);
            }
            r.take_right(12.0);
        }
        if let Some(w) = s.clip.as_ref().filter(|_| small) {
            self.ways_on(ui, desk, s, w.id, &mut r);
        }

        let name = r.take_left(ui.p.text_width(&s.title(), &theme::title()).clamp(60.0, r.w * 0.45) + 14.0);
        match &s.clip {
            Some(w) => self.clip_name(ui, desk, s, w, name),
            None => {
                ui.p.text_in(name, Align::Left, &s.title(), &theme::title());
            }
        }
        r.skip_left(10.0);
        let mut facts = vec![
            format!("{} s", clock(s.sample.seconds() as f64, 0.01)),
            if s.sample.channels.len() > 1 { "stereo" } else { "mono" }.into(),
            format!("{} kHz", (s.rate() / 100.0).round() / 10.0),
        ];
        facts.extend(s.sample.bpm.map(|b| format!("{} bpm", (b * 10.0).round() / 10.0)));
        let from = if s.name.starts_with(FACTORY) { proper_name(s.stem()) } else { s.stem().to_string() };
        if s.clip.is_some() && !s.title().eq_ignore_ascii_case(&from) {
            facts.insert(0, format!("from “{from}”"));
        }
        if self.prefs.pitch && !self.curve.working() && !self.curve.is_empty() {
            facts.push(format!("{:.0} cents off on average", self.curve.off));
        }
        if !small {
            let (clips, devices) = versions::uses(&desk.p, &s.name);
            let plural = |n: usize, what: &str| if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") };
            let used: Vec<String> = [(clips, "clip"), (devices, "device")].iter().filter(|u| u.0 > 0).map(|u| plural(u.0, u.1)).collect();
            let others = s.clip.is_none() || clips + devices > 1;
            if others {
                facts.push(if used.is_empty() { "not used yet".into() } else { format!("used by {}", used.join(" and ")) });
            }
        }
        let text = ui.p.ellipsize(&facts.join("  ·  "), &faint(), r.w);
        ui.p.text_in(r, Align::Left, &text, &faint());
    }

    fn clip_name(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, w: &Window, r: Rect) {
        let field = TextField::new(("clip name", w.id)).bare().style(theme::title());
        let id = field.id(ui);
        let mut text = std::mem::take(ui.state::<String>(id.with("text")));
        if !ui.has_focus(id) {
            text = s.title();
        }
        let out = field.show(ui, r, &mut text);
        ui.tooltip(&out.response, || Tip::new("Name of the clip").text("Click to change it."));
        if matches!(out.status, TextStatus::Submitted | TextStatus::Left) && text != s.title() {
            desk.edit("Rename clip", |p| {
                if let Some(c) = p.clip_mut(w.id) {
                    c.name = text.trim().into();
                }
            });
        }
        if out.status == TextStatus::Submitted {
            ui.clear_focus();
        }
        *ui.state::<String>(id.with("text")) = text;
    }

    /// In the dock there is no room for the controls, but for the way to them
    /// and for what people mostly want of a loop.
    fn ways_on(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, clip: u64, r: &mut Rect) {
        let edit = Button::new("Edit").framed().tip("Open the sound", "Cut, stretch, tune, slice, fade. Or double-click the clip.");
        let at = r.take_right(edit.width(ui, r.h));
        if edit.show(ui, at).clicked {
            crate::parts::dive(ui, desk, Place::Clip(clip), at);
        }
        r.take_right(6.0);
        let slice = Button::new("Slice to keys").with_icon(Icon::Steps).framed();
        let slice = slice.tip("Slice to keys", "A new track with a key for each hit, and notes that play them as they were.");
        let at = r.take_right(slice.width(ui, r.h));
        if slice.show(ui, at).clicked {
            self.slice_to_track(desk, s);
        }
        r.take_right(12.0);
    }

    pub(super) fn panel(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, r: Rect) {
        let hair = ui.p.hair();
        ui.p.fill(r, 0.0, theme::PLATE.alpha(0.5));
        ui.p.hline(r.x, r.right(), r.y, hair, theme::EDGE);
        // Everything fits side by side, except in very narrow windows.
        let tight = r.w < if s.clip.is_some() { 1290.0 } else { 1334.0 };
        ScrollArea::new("controls").horizontal().show(ui, r, |ui, content| {
            let mut area = rect(content.x + 16.0, content.y + 8.0, f32::MAX, r.h - 12.0);
            let from = area.x;
            if let Some(w) = &s.clip {
                self.clip_section(ui, desk, w, &mut area, tight);
            }
            self.edit_section(ui, desk, s, &mut area, tight);
            self.time_section(ui, desk, s, &mut area, tight);
            if s.clip.is_none() {
                self.loop_section(ui, desk, s, &mut area, tight);
            }
            self.slice_section(ui, desk, s, &mut area, tight);
            self.instrument_section(ui, desk, s, &mut area, tight);
            vec2(area.x - from + 8.0, r.h)
        });
    }

    fn clip_section(&mut self, ui: &mut Ui, desk: &mut Desk, w: &Window, area: &mut Rect, tight: bool) {
        let mut rows = Rows::new(ui, area, (236.0, 236.0), tight, "Clip");
        let a = &w.audio;
        let mut row = rows.next();
        let halves = |r: &mut Rect| (r.take_left(114.0), r.take_right(114.0));
        let mut field = |ui: &mut Ui, mut r: Rect, label: &str, what: &str, f: NumberField, v: f32, set: fn(&mut innards_song::AudioClip, f32)| {
            ui.p.text_in(r.take_left(48.0), Align::Left, label, &faint());
            let mut v = v;
            let e = number(ui, r, f, &mut v).edit;
            if e.changed || e.ended {
                Self::set_audio(desk, w.id, what, e.ended, |a| set(a, v));
            }
        };
        let (l, r) = halves(&mut row);
        let gain = NumberField::new("Level").range(ValueRange::linear(-36.0, 24.0)).unit(Unit::Db).default(0.0).tip("Loudness of the clip.");
        field(ui, l, "Level", "Clip level", gain, a.gain_db, |a, v| a.gain_db = v);
        let speed = NumberField::new("Speed").range(ValueRange::linear(-36.0, 36.0)).unit(Unit::Semitones).default(0.0);
        let speed = speed.tip("Speed and pitch together, like a tape. The clip keeps its length in the song.");
        field(ui, r, "Speed", "Clip speed", speed, (a.rate.max(1e-3).log2() * 12.0) as f32, |a, v| a.rate = (v as f64 / 12.0).exp2());

        let mut row = rows.next();
        let (l, r) = halves(&mut row);
        let fade = |name| NumberField::new(name).range(ValueRange::power(0.0, 10.0, 3.0)).unit(Unit::Seconds).default(0.0);
        let most = w.seconds as f32;
        let (start, end) = (a.fade_in.min(most), a.fade_out.min(most));
        field(ui, l, "Fade in", "Fade in", fade("Fade in").tip("Or drag the handle in the upper left of the clip."), start, |a, v| a.fade_in = v);
        field(ui, r, "Out", "Fade out", fade("Fade out").tip("Or drag the handle in the upper right of the clip."), end, |a, v| a.fade_out = v);

        let mut on = a.reverse;
        let row = rows.next();
        let switch = Switch::new("Play backwards").tip("Only this clip; the recording stays as it is.");
        if switch.show(ui, row, &mut on).edit.changed {
            desk.edit("Play backwards", |p| {
                if let Some(Content::Audio(a)) = p.clip_mut(w.id).map(|c| &mut c.content) {
                    a.reverse = on;
                }
            });
        }
    }

    fn edit_section(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, area: &mut Rect, tight: bool) {
        let picked = self.pick.is_some();
        let mut rows = Rows::new(ui, area, (288.0, 246.0), tight, if picked { "Edit the selection" } else { "Edit" });
        let grid = [
            [
                ("Keep only", picked, Op::Trim, "Remove everything outside the selection.", "t"),
                ("Cut out", picked, Op::Cut, "Remove the selection and close the gap.", "backspace"),
                ("Silence", picked, Op::Silence, "Leave a gap of silence.", ""),
            ],
            [
                ("Fade in", true, Op::FadeIn, "From silence, over the selection.", ""),
                ("Fade out", true, Op::FadeOut, "Into silence, over the selection.", ""),
                ("Reverse", true, Op::Reverse, "Turn the sound around.", ""),
            ],
            [
                ("Normalise", true, Op::Normalize, "As loud as it goes without distortion.", ""),
                ("Remove DC", true, Op::RemoveDc, "Centre a waveform that sits above or below the middle.", ""),
                ("", false, Op::Trim, "", ""),
            ],
        ];
        let mut op = None;
        for line in grid {
            let row = rows.next();
            for (i, (name, enabled, o, help, key)) in line.into_iter().enumerate() {
                if name.is_empty() {
                    continue;
                }
                let help = if enabled { help } else { "Drag over the waveform to select a part first." };
                let b = Button::new(name).framed().enabled(enabled);
                let b = if key.is_empty() { b.tip(name, help) } else { b.tip_key(name, help, key) };
                if b.show(ui, row.col(i, 3, GAP)).clicked {
                    op = Some(o);
                }
            }
        }
        // The last place of the grid: gain.
        let mut last = rect(rows.0.x, rows.0.y - ROW - GAP, rows.0.w, ROW).col(2, 3, GAP);
        let apply = last.take_right(if tight { 22.0 } else { 26.0 });
        last.take_right(2.0);
        let gain = NumberField::new("Gain").range(ValueRange::linear(-36.0, 36.0)).unit(Unit::Db).default(-3.0).tip("Louder or quieter by this much.");
        number(ui, last, gain, &mut self.prefs.gain);
        if Button::icon(Icon::Check).id("gain").framed().tip("Change the level", "By the decibels on the left.").show(ui, apply).clicked {
            op = Some(Op::Gain(self.prefs.gain));
        }
        if let Some(op) = op {
            self.begin(ui, desk, s, op);
        }
    }

    fn time_section(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, area: &mut Rect, tight: bool) {
        let mut rows = Rows::new(ui, area, (262.0, 236.0), tight, "Time and pitch");
        let mut row = rows.labelled(ui, "Length", 48.0);
        let length = NumberField::new("Length").range(ValueRange::log(25.0, 400.0)).unit(Unit::Count(" %")).default(100.0);
        number(ui, row.take_left(64.0), length.tip("Longer or shorter at the same pitch."), &mut self.prefs.length);
        row.skip_left(10.0);
        ui.p.text_in(row.take_left(34.0), Align::Left, "Pitch", &faint());
        let apply = row.take_right(26.0);
        row.take_right(4.0);
        let pitch = NumberField::new("Pitch").range(ValueRange::linear(-24.0, 24.0)).unit(Unit::Semitones).default(0.0);
        number(ui, row, pitch.tip("Higher or lower at the same length."), &mut self.prefs.semitones);
        let some = (self.prefs.length - 100.0).abs() > 0.01 || self.prefs.semitones.abs() > 0.005;
        let b = Button::icon(Icon::Check).id("stretch").framed().enabled(some);
        if b.tip("Stretch and shift", "Of the selection, or everything.").show(ui, apply).clicked {
            self.stretch(ui, desk, s);
        }

        let mut row = rows.labelled(ui, "Tempo", 48.0);
        let find = row.take_right(72.0);
        row.take_right(GAP);
        let mut bpm = s.sample.bpm.unwrap_or(0.0);
        let field = NumberField::new("Tempo").range(ValueRange::linear(0.0, 300.0)).unit(Unit::Bpm).tip("Of the sample. Zero if it has none.");
        // Every value is a new sample, so only the last one counts.
        let id = ui.id("tempo draft");
        if let Some(v) = *ui.state::<Option<f32>>(id) {
            bpm = v;
        }
        let resp = number(ui, row, field, &mut bpm);
        let e = resp.edit;
        if bpm == 0.0 && !resp.focused && !resp.dragging {
            let hair = ui.p.hair();
            ui.p.plate(row, theme::R_CONTROL, theme::FILM, hair, theme::EDGE);
            ui.p.text_in(row, Align::Center, "not known", &faint());
        }
        if e.ended {
            *ui.state::<Option<f32>>(id) = None;
            self.describe(desk, s, "Set tempo", |s| s.bpm = Some(bpm).filter(|b| *b >= 20.0));
        } else if e.changed {
            *ui.state::<Option<f32>>(id) = Some(bpm);
        }
        if Button::new("Find").id("find tempo").framed().tip("Find the tempo", "Listens to the hits.").show(ui, find).clicked {
            self.find(ui, s, |s| Found::Tempo(facts::tempo(s)));
        }

        let mut row = rows.next();
        if s.clip.is_some() {
            let mut mode = self.prefs.tape as usize;
            let r = row.take_left(134.0);
            let resp = Segmented::new("fit mode").show(ui, r, &mut mode, &["Keep pitch", "Tape"]);
            ui.tooltip(&resp, || Tip::new("How to fit").text("Keep the pitch, or change speed and pitch together like a tape."));
            self.prefs.tape = mode == 1;
            row.skip_left(GAP);
        }
        let known = s.sample.bpm.is_some();
        let text = if s.clip.is_some() { "Fit to song" } else { "Fit to the song's tempo" };
        let help = if known { format!("From {:.1} to {:.1} beats per minute.", s.sample.bpm.unwrap_or(0.0), s.song_bpm) } else { "Find or type its tempo first.".into() };
        if Button::new(text).framed().enabled(known).tip("Fit to the song's tempo", &help).show(ui, row).clicked {
            self.fit_tempo(ui, desk, s);
        }
    }

    fn loop_section(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, area: &mut Rect, tight: bool) {
        let mut rows = Rows::new(ui, area, (280.0, 146.0), tight, "Loop");
        let looped = self.marks(s).looped;
        if !tight {
            let seam = rows.0.take_right(124.0);
            rows.0.take_right(10.0);
            draw_seam(ui, s, looped, rect(seam.x, seam.y, seam.w, ROW * 3.0 + GAP * 2.0));
        }

        let row = rows.next();
        if Button::new("Find").id("find loop").framed().tip("Find a loop", "The stretch that repeats best.").show(ui, row.col(0, 2, GAP)).clicked {
            self.find(ui, s, |s| Found::Loop(innards_dsp::sampler::find_loop(s)));
        }
        let b = Button::new("Remove").id("remove loop").framed().enabled(looped.is_some()).tip("Remove the loop", "The sample plays once.");
        if b.show(ui, row.col(1, 2, GAP)).clicked {
            self.describe(desk, s, "Remove loop", |s| s.loop_points = None);
        }
        let row = rows.labelled(ui, "Blend", 48.0);
        let blend = NumberField::new("Blend").range(ValueRange::power(0.001, 2.0, 3.0)).unit(Unit::Seconds).default(0.08);
        number(ui, row, blend.tip("How long the end of the loop melts into what comes before its start."), &mut self.prefs.blend);
        let row = rows.next();
        let can = longest_blend(&s.sample) > 8;
        let b = Button::new("Smooth the seam").framed().enabled(can);
        if b.tip("Smooth the seam", "Blend the loop's end into its start, so that it repeats without a bump.").show(ui, row).clicked {
            self.smooth_loop(ui, desk, s);
        }
    }

    fn slice_section(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, area: &mut Rect, tight: bool) {
        let mut rows = Rows::new(ui, area, (186.0, 160.0), tight, "Slices");
        let row = rows.next();
        let slider = Slider::new("Sensitivity").range(ValueRange::UNIT).hue(s.hue);
        let released = slider.show(ui, row, &mut self.prefs.keen).edit.ended;
        let row = rows.next();
        let find = Button::new("Find hits").framed().tip("Find hits", "Marks every beginning of a sound.").show(ui, row.col(0, 2, GAP));
        if find.clicked || released {
            self.find_slices(ui, s);
        }
        let n = s.sample.slices.len();
        let b = Button::new("Clear").framed().enabled(n > 0).tip("Remove all slices", "The sound itself stays.");
        if b.show(ui, row.col(1, 2, GAP)).clicked {
            self.describe(desk, s, "Clear slices", |s| s.slices.clear());
        }
        let text = match n {
            0 => ui.hands("Double-click above the wave").into_owned(),
            1 => "1 slice".into(),
            n => format!("{n} slices, ← → to hear them"),
        };
        ui.p.text_in(rows.next(), Align::Left, &text, &faint());
    }

    fn instrument_section(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, area: &mut Rect, tight: bool) {
        let mut rows = Rows::new(ui, area, (200.0, 170.0), tight, "Play it");
        let mut row = rows.labelled(ui, "Root note", 64.0);
        let find = row.take_right(56.0);
        ui.p.text_in(row, Align::Left, &facts::root_name(s.sample.root), &theme::number().color(theme::BONE));
        if Button::new("Find").id("find root").framed().tip("Find the root note", "The key that plays the sample as it is.").show(ui, find).clicked {
            self.find(ui, s, |s| Found::Root(facts::root(s)));
        }
        let b = Button::new("Slice to keys").with_icon(Icon::Steps).framed();
        let help = "A new track with a key for each slice, and notes that play them as they were.";
        if b.tip("Slice to keys", help).show(ui, rows.next()).clicked {
            self.slice_to_track(desk, s);
        }
        let b = Button::new("Make an instrument").with_icon(Icon::Piano).framed();
        if b.tip("Make an instrument", "A new track that plays this at every pitch.").show(ui, rows.next()).clicked {
            self.make_instrument(desk, s);
        }
    }
}

/// The end of the loop meeting its start: a step here is a click.
fn draw_seam(ui: &mut Ui, s: &Subject, looped: Option<(usize, usize)>, r: Rect) {
    let hair = ui.p.hair();
    ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.6), hair, theme::EDGE);
    let Some((a, b)) = looped.filter(|(a, b)| a < b && *b <= s.len()) else {
        ui.p.paragraph(r.inset_xy(10.0, 12.0), Align::Center, "Drag above the waveform to set a loop.", &faint());
        return;
    };
    let mid = r.center();
    ui.p.vline(mid.x, r.y, r.bottom(), hair, theme::BONE_FAINT);
    let (l, right) = (s.sample.left(), s.sample.right());
    let half = ((s.rate() * 0.004) as usize).max(16);
    let value = |i: i64| {
        let len = (b - a) as i64;
        let at = if i < 0 { b as i64 - 1 - (-i - 1) % len } else { a as i64 + i % len };
        0.5 * (l[at as usize] + right[at as usize])
    };
    let n = half as i64;
    let peak = (-n..n).map(|i| value(i).abs()).fold(0.02f32, f32::max);
    let point = |i: i64| vec2(mid.x + (i as f32 + 0.5) / half as f32 * r.w / 2.0, mid.y - value(i) / peak * r.h * 0.4);
    ui.clip(r.inset(1.0), 3.0, |ui| {
        for (range, color) in [(-n..0, s.hue.base), (0..n, s.hue.bright)] {
            let points: Vec<_> = range.map(point).collect();
            ui.p.with_glow(0.5, |p| p.polyline(&points, (1.5, color)));
        }
        let step = (value(0) - value(-1)).abs() / peak;
        if step > 0.25 {
            let mut gap = Path::new();
            gap.move_to(point(-1)).line_to(point(0));
            ui.p.stroke_path(&gap, (1.5, theme::WARN));
        }
    });
    let style = faint().size(10.0);
    ui.p.text_in(rect(r.x + 6.0, r.bottom() - 15.0, 60.0, 13.0), Align::Left, "end", &style);
    ui.p.text_in(rect(r.right() - 66.0, r.bottom() - 15.0, 60.0, 13.0), Align::Right, "start", &style);
}
