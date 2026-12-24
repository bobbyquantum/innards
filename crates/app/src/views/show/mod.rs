//! The visualiser: the whole window is a stage, and the song performs on it.
//!
//! Nothing here is made up. Where things are comes from the song and the
//! playhead alone ([`score`]); how they move from what is heard: levels,
//! waveforms, and what the singers' mouths do.

mod cast;
mod score;
mod stage;
mod words;

use std::collections::HashMap;
use std::sync::Arc;

use innards_engine::Patch;
use innards_song::PPQ;
use innards_ui::widgets::Button;
use innards_ui::{Align, Cursor, Icon, Key, Paint, Rect, Sense, Transform, Ui, Vec2, rect, smoothstep, theme, vec2};

use crate::desk::Desk;
use crate::parts::ear::Ear;
use crate::parts::peaks::PeakCache;
use crate::parts::plate::wiring::{Wiring, level as normal};
use score::Score;
use stage::{Eye, Floor, Live};

/// The controls go away after so many seconds of rest.
const REST: f64 = 2.6;
/// Samples of a lane's sound that are drawn.
const WAVE: usize = 64;

#[derive(Default)]
pub struct Show {
    on: bool,
    /// Where the desk was; whoever goes elsewhere leaves.
    moves: u64,
    /// The window filled the screen before us.
    full: Option<bool>,
    score: Score,
    songs: Option<u64>,
    cast: cast::Cast,
    beams: HashMap<u64, [f32; 2]>,
    /// The leading instrument opened up, and those before it on their way out.
    insides: Vec<Inside>,
    peaks: PeakCache,
    /// When somebody last touched anything.
    awake: f64,
    /// Colour of the curtain: of whoever has the stage.
    light: Option<theme::Hue>,
    since: Option<f64>,
    was: Option<Vec2>,
}

/// Size of a wiring before it is made larger.
const BOARD: Vec2 = vec2(430.0, 200.0);

struct Inside {
    device: u64,
    patch: Arc<Patch>,
    wiring: Wiring,
    at: Vec<Vec2>,
    seen: f32,
}

impl Show {
    pub fn open(&mut self) {
        *self = Self { on: true, ..Self::default() };
    }

    pub fn toggle(&mut self, ui: &mut Ui) {
        if self.on { self.leave(ui) } else { self.open() }
    }

    /// There is a song, and nobody went elsewhere.
    pub fn is_on(&self, desk: &Desk) -> bool {
        self.on && desk.has_song() && (self.since.is_none() || self.moves == desk.moves)
    }

    /// Before anybody else hears of them.
    pub fn keys(&mut self, ui: &mut Ui, desk: &Desk) {
        if self.on && self.since.is_some() && !self.is_on(desk) {
            self.leave(ui);
        }
        if !self.on || ui.any_popup_open() || ui.is_typing() {
            return;
        }
        if ui.key_pressed(Key::Escape) {
            ui.consume_key(Key::Escape);
            self.leave(ui);
        } else if ui.key_pressed(Key::Char('f')) && !ui.mods().cmd {
            ui.consume_key(Key::Char('f'));
            self.fill(ui);
        }
    }

    fn fill(&mut self, ui: &mut Ui) {
        if let Some(now) = ui.full_screen() {
            self.full.get_or_insert(now);
            ui.request_full_screen(!now);
        }
    }

    /// Back to the studio, with the window as it was.
    fn leave(&mut self, ui: &mut Ui) {
        if let Some(before) = self.full
            && ui.full_screen().is_some_and(|now| now != before)
        {
            ui.request_full_screen(before);
        }
        *self = Self::default();
    }

    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, ear: &Ear) {
        if self.since.is_none() {
            (self.since, self.awake, self.moves) = (Some(ui.time()), ui.time(), desk.moves);
            if !desk.playing() {
                desk.toggle_play();
            }
        }
        if desk.playing() {
            ui.stay_awake();
        }
        let r = ui.window();
        if self.songs != Some(desk.songs) || !self.score.is_of(&desk.p) {
            if self.songs.replace(desk.songs) != Some(desk.songs) {
                (self.insides, self.cast) = Default::default();
            }
            self.score = Score::of(&desk.p);
        }
        let ground = ui.interact(ui.id("ground"), r, Sense::CLICK | Sense::BLOCK);
        let map = desk.p.tempo_map();
        let now = map.seconds(desk.now().max(0.0)) as f32;
        let tall = r.h > r.w * 1.05;
        let simple = r.w.min(r.h) < 480.0;

        // Where everything is. The words need two rows on a narrow screen.
        let front = r.y + r.h * if tall { 0.80 } else { 0.885 };
        let eye = Eye::new(r, front, r.h * if tall { 0.30 } else { 0.38 });
        let bar = map.seconds(desk.p.bar() as f64) as f32;
        let mut ahead = bar * 2.0;
        while ahead > 7.0 {
            ahead *= 0.5;
        }
        while ahead < 3.0 && ahead > 0.1 {
            ahead *= 2.0;
        }
        let score = std::mem::take(&mut self.score);
        let floor = Floor { eye, score: &score, now, ahead: ahead.max(1.0), tall: r.h * if tall { 0.22 } else { 0.36 }, simple };

        // What is heard of every lane.
        let dt = ui.dt();
        let mut waves = vec![[0.0f32; WAVE]; score.lanes.len()];
        let mut has = vec![false; score.lanes.len()];
        for (i, l) in score.lanes.iter().enumerate() {
            let peak = desk.level(l.track).peak;
            let b = self.beams.entry(l.track).or_default();
            for (b, x) in b.iter_mut().zip(peak) {
                // About as loud as it seems.
                let to = if x.is_finite() { (1.0 + 20.0 * x.max(1e-6).log10() / 42.0).clamp(0.0, 1.0).powf(1.5) } else { 0.0 };
                *b = to.max(*b - *b * (1.0 - (-7.0 * dt).exp()));
                if *b < 2e-3 {
                    *b = 0.0;
                }
            }
            if !simple && b[0].max(b[1]) > 0.0 {
                let of = l.device.zip(desk.p.track(l.track).and_then(|t| t.instrument.as_ref()).and_then(|d| output(&d.patch)));
                if let Some((device, signal)) = of {
                    let mut x = [0.0f32; WAVE * 6];
                    has[i] = desk.probe(device, signal, &mut x);
                    if has[i] {
                        normal(&mut x);
                        for (w, x) in waves[i].iter_mut().zip(x.iter().step_by(6)) {
                            *w = *x;
                        }
                    }
                }
            }
        }
        let live: Vec<Live> = score
            .lanes
            .iter()
            .enumerate()
            .map(|(i, l)| Live { level: self.beams.get(&l.track).copied().unwrap_or_default(), wave: if has[i] { &waves[i] } else { &[] } })
            .collect();

        ui.p.film(r);
        let singer = cast::front(&score, now);
        if let Some(to) = singer.or_else(|| score.leader(now)).map(|i| score.lanes[i].hue) {
            let k = 1.0 - (-2.5 * dt).exp();
            let was = self.light.unwrap_or(to);
            self.light = Some(theme::Hue { base: was.base.mix(to.base, k), ..to });
        }
        let mut bands = [0.0; 44];
        ear.bands(&mut bands);
        floor.curtain(&mut ui.p, if simple { &bands[..36] } else { &bands }, self.light.unwrap_or(theme::NEUTRAL));
        floor.rings(&mut ui.p, &live);
        let beat = PPQ as f64 * 4.0 / desk.p.signature.1.max(1) as f64;
        let per_bar = desk.p.signature.0.max(1) as i64;
        let first = (map.tick((now - floor.ahead * 0.62).max(0.0) as f64) / beat).ceil() as i64;
        let beats = (first..first + 64).map(|b| (map.seconds(b as f64 * beat) as f32, b % per_bar == 0)).take_while(|b| b.0 < now + floor.ahead);
        floor.bars(&mut ui.p, beats);
        for (i, l) in score.lanes.iter().enumerate().filter(|(_, l)| !l.tapes.is_empty()) {
            let waker = ui.waker();
            let samples = &desk.p.samples;
            let peaks = |name: &str| self.peaks.get(samples.get(name)?, || waker.clone());
            let rate = |name: &str| samples.get(name).map_or(48_000.0, |s| s.sample_rate);
            let step = floor.ahead * 1.62 / 90.0;
            let columns = stage::columns(l, floor.moments(), peaks, rate, step);
            floor.tape(&mut ui.p, i, &columns);
        }
        floor.notes(&mut ui.p);

        self.insides(ui, desk, &score, now, singer.is_some(), r, tall);
        floor.beams(&mut ui.p, &live);
        if !simple {
            floor.names(&mut ui.p, r.right());
        }

        let middle = match tall {
            false => rect(r.center().x - r.h * 0.31, r.y + r.h * 0.045, r.h * 0.62, r.h * 0.62),
            true => {
                let k = (r.w * 0.86).min(r.h * 0.40);
                rect(r.center().x - k * 0.5, r.y + r.h * 0.19, k, k)
            }
        };
        let sides = match tall {
            false => {
                let w = (middle.x - r.x - r.w * 0.05).max(40.0);
                let side = rect(r.x + r.w * 0.025, r.y + r.h * 0.075, w, r.h * 0.40);
                [side, Rect { x: r.right() - r.w * 0.025 - w, ..side }]
            }
            true => [rect(r.x + 10.0, r.y + r.h * 0.055, r.w - 20.0, r.h * 0.12); 2],
        };
        let levels = &self.beams;
        // They nod along.
        let into = (map.tick(now as f64) / beat).rem_euclid(1.0) as f32;
        let nod = if desk.playing() { -0.030 * (-5.0 * into).exp() } else { 0.0 };
        self.cast.show(ui, desk, &score, now, &cast::Room { middle, sides, row: tall, nod }, |t| levels.get(&t).map_or(0.0, |b| b[0].max(b[1]) * 1.4));

        // Words are read against the dark.
        let ground_h = r.h * if tall { 0.30 } else { 0.26 };
        ui.p.fill(rect(r.x, r.bottom() - ground_h, r.w, ground_h), 0.0, Paint::vertical(theme::FILM.alpha(0.0), theme::FILM.alpha(0.86)));
        let size = (r.w * if tall { 0.066 } else { 0.036 }).clamp(20.0, 72.0).min(r.h * 0.075);
        let at = vec2(r.center().x, r.y + r.h * if tall { 0.815 } else { 0.845 });
        words::Lyrics { score: &score, now, at, width: r.w * 0.9, size }.draw(&mut ui.p);
        self.title(ui, desk, &score, now, r, at.y, size);
        self.score = score;

        // Out of the dark.
        let since = self.since.unwrap_or_default();
        let dark = 1.0 - smoothstep(0.0, 0.7, (ui.time() - since) as f32);
        if dark > 0.0 {
            ui.p.fill(r, 0.0, theme::FILM.alpha(dark));
            ui.request_redraw();
        }
        if self.beams.values().any(|b| b[0].max(b[1]) > 0.0) {
            ui.request_redraw();
        }
        self.controls(ui, desk, r, ground.clicked, &map);
    }

    /// When nobody sings, the instrument that has the tune stands in the
    /// middle, with its insides alive.
    #[allow(clippy::too_many_arguments)]
    fn insides(&mut self, ui: &mut Ui, desk: &mut Desk, score: &Score, now: f32, sung: bool, r: Rect, tall: bool) {
        let leader = score.leader(now).filter(|_| !sung).map(|i| &score.lanes[i]);
        if let Some(l) = leader
            && let Some(d) = l.device
            && let Some((_, dev)) = desk.p.device(d)
            && !self.insides.iter().any(|i| i.device == d && Arc::ptr_eq(&i.patch, &dev.patch))
        {
            let wiring = Wiring::of(&dev.patch, &dev.param_specs());
            let at = wiring.arrange(BOARD, &[]);
            self.insides.push(Inside { device: d, patch: dev.patch.clone(), wiring, at, seen: 0.0 });
        }
        let k = 1.0 - (-3.5 * ui.dt()).exp();
        let w = (r.w * if tall { 0.92 } else { 0.50 }).min(r.h * 1.0);
        let c = vec2(r.center().x, r.y + r.h * if tall { 0.36 } else { 0.32 });
        let place = Rect::from_center(c, w, w * BOARD.y / BOARD.x);
        for i in &mut self.insides {
            let on = leader.is_some_and(|l| l.device == Some(i.device));
            i.seen += (if on { 1.0 } else { 0.0 } - i.seen) * k;
            if i.seen < 0.01 {
                continue;
            }
            let Some(lane) = score.lanes.iter().find(|l| l.device == Some(i.device)) else { continue };
            let plate = rect(0.0, 0.0, BOARD.x, BOARD.y);
            // It opens towards us, and goes away backwards.
            let place = place.centered(place.w * (0.9 + 0.1 * i.seen), place.h * (0.9 + 0.1 * i.seen));
            ui.opacity(i.seen, |ui| {
                let glow = place.w * 0.6;
                ui.p.circle(place.center(), glow, Paint::radial(lane.hue.base.alpha(0.07), lane.hue.base.alpha(0.0), glow));
                ui.transform(Transform::map_rect(plate, place), |ui| i.wiring.draw(ui, desk, i.device, plate, BOARD.y * 0.5, &i.at, &[], lane.hue));
                let label = rect(place.x, place.bottom() + 4.0, place.w, 16.0);
                ui.p.text_in(label, Align::Center, &lane.name, &theme::engraved().size(theme::T_SMALL).color(lane.hue.base));
            });
        }
        self.insides.retain(|i| i.seen >= 0.01 || leader.is_some_and(|l| l.device == Some(i.device)));
    }

    /// The name of the song at its beginning, unless somebody sings already;
    /// and the part of it we are in, for a moment.
    #[allow(clippy::too_many_arguments)]
    fn title(&self, ui: &mut Ui, desk: &Desk, score: &Score, now: f32, r: Rect, y: f32, size: f32) {
        let words = score.lines.first().map_or(f32::MAX, |l| l.start - 5.0);
        let until = 6.5f32.min(words);
        if until > 2.0 && now < until {
            let seen = smoothstep(0.0, 1.0, now + 0.3) * (1.0 - smoothstep(until - 1.0, until, now));
            let row = rect(r.x + 16.0, y - size * 0.7, r.w - 32.0, size * 1.3);
            let mut st = theme::huge().size(size * 1.12);
            let w = ui.p.text_width(&desk.p.name, &st);
            st = st.size(st.size * (row.w / w).min(1.0)).color(theme::BONE.alpha(seen));
            ui.p.with_glow(0.35 * seen, |p| p.text_in(row, Align::Center, &desk.p.name, &st));
            if !desk.p.artist.is_empty() {
                let st = theme::body().size((size * 0.42).max(12.0)).color(theme::BONE_DIM.alpha(seen));
                ui.p.text_in(row.translate(vec2(0.0, size * 1.15)), Align::Center, &desk.p.artist, &st);
            }
        }
        let map = desk.p.tempo_map();
        let part = desk.p.markers.iter().filter(|m| map.seconds(m.tick as f64) as f32 <= now + 1e-3).max_by_key(|m| m.tick);
        if let Some(m) = part {
            let since = now - map.seconds(m.tick as f64) as f32;
            let seen = 0.35 + 0.65 * (1.0 - smoothstep(1.5, 3.0, since));
            let st = theme::engraved().size(theme::T_SMALL).color(theme::BONE.alpha(seen));
            let left = ui.titlebar_buttons().right().max(r.x + 16.0) + 6.0;
            ui.p.text_in(rect(left, r.y + 8.0, r.w * 0.5, 22.0), Align::Left, &m.name, &st);
        }
    }

    fn controls(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, tapped: bool, map: &innards_song::TempoMap) {
        let time = ui.time();
        let pointer = ui.pointer();
        let moved = pointer.is_some_and(|a| self.was.is_none_or(|b| a.distance(b) > 1.5));
        if moved && !ui.is_touch() || tapped {
            // A second tap puts them away.
            self.awake = if tapped && ui.is_touch() && time - self.awake < REST { time - REST } else { time };
        }
        if pointer.is_some() {
            self.was = pointer;
        }
        let foot = rect(r.x, r.bottom() - 52.0, r.w, 52.0);
        let busy = !desk.playing() || (!ui.is_touch() && pointer.is_some_and(|p| foot.contains(p)));
        let here = busy || time - self.awake < REST;
        let seen = ui.animate_bool(ui.id("controls"), here);
        if !here {
            if !ui.is_touch() {
                ui.set_cursor(Cursor::None);
            }
            if seen < 0.01 {
                return;
            }
        } else if !desk.playing() {
            ui.request_redraw_after(0.1);
        }
        let mut leave = false;
        ui.opacity(seen, |ui| {
            let top = rect(r.x, r.y, r.w, 44.0);
            ui.window_drag_area(Rect { w: top.w - 100.0, ..top });
            let mut x = rect(r.x, r.y + 6.0, r.w - 10.0, 34.0);
            let at = x.take_right(38.0).centered(34.0, 34.0);
            if Button::icon(Icon::Close).id("leave show").tip_key("Back to the studio", "", "esc").show(ui, at).clicked {
                leave = true;
            }
            ui.name("Leave visualiser", at);
            if let Some(full) = ui.full_screen() {
                let at = x.take_right(38.0).centered(34.0, 34.0);
                let b = Button::icon(Icon::Fit).id("full screen").on(full);
                if b.tip_key("Full screen", "", "f").show(ui, at).clicked {
                    self.fill(ui);
                }
                ui.name("Full screen", at);
            }
            ui.p.fill(foot, 0.0, Paint::vertical(theme::FILM.alpha(0.0), theme::FILM.alpha(0.9)));
            let mut x = foot.inset_xy(12.0, 4.0);
            let playing = desk.playing();
            let at = x.take_left(40.0).centered(38.0, 38.0);
            let b = Button::icon(if playing { Icon::Stop } else { Icon::Play }).id("show play").on(playing);
            if b.tip_key("Play / stop", "", "space").show(ui, at).clicked {
                desk.toggle_play();
                self.awake = time;
            }
            ui.name("Play / stop", at);
            self.way(ui, desk, x.inset_xy(10.0, 0.0), map);
        });
        if leave {
            self.leave(ui);
        }
    }

    /// The way through the song, with its parts.
    fn way(&mut self, ui: &mut Ui, desk: &mut Desk, mut x: Rect, map: &innards_song::TempoMap) {
        let end = self.score.end.max(1.0);
        let now = map.seconds(desk.now().max(0.0)) as f32;
        let clock = |s: f32| format!("{}:{:02}", s as i32 / 60, s as i32 % 60);
        let st = theme::number().color(theme::BONE_DIM);
        ui.p.text_in(x.take_left(40.0), Align::Left, &clock(now), &st);
        ui.p.text_in(x.take_right(40.0), Align::Right, &clock(end), &st);
        let resp = ui.interact(ui.id("way"), x, Sense::CLICK | Sense::DRAG_NOW);
        ui.name("song position", x);
        let y = x.center().y;
        let at = |s: f32| x.x + x.w * (s / end).clamp(0.0, 1.0);
        ui.p.line(vec2(x.x, y), vec2(x.right(), y), (2.0, theme::BONE.alpha(0.18)));
        for m in &desk.p.markers {
            ui.p.vline(at(map.seconds(m.tick as f64) as f32), y - 4.0, y + 4.0, 1.0, theme::BONE.alpha(0.35));
        }
        ui.p.with_glow(0.5, |p| p.line(vec2(x.x, y), vec2(at(now), y), (2.0, theme::BONE)));
        ui.p.circle(vec2(at(now), y), if resp.hovered || resp.held { 6.0 } else { 4.0 }, theme::BONE);
        if resp.pressed || resp.dragging {
            let to = ((resp.pointer.x - x.x) / x.w).clamp(0.0, 0.999) * end;
            desk.locate(map.tick(to as f64) as i64);
            self.awake = ui.time();
        }
    }
}

/// Where the sound of a patch comes out.
fn output(p: &Patch) -> Option<(u64, usize)> {
    let out = p.nodes.iter().find(|n| matches!(n.kind, innards_engine::NodeKind::Output(0)))?;
    let e = p.edges.iter().find(|e| e.to.node == out.id)?;
    Some((innards_engine::node_key(innards_engine::level_key(&[]), e.from.node), e.from.port))
}
