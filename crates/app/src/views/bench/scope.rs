//! The oscilloscope below the schematic: pinned voltages over time, their
//! spectrum, or how the whole circuit treats every frequency.

use innards_circuit::PartKind;
use innards_dsp::fft::{Fft, hann};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{Button, NumberField, Segmented, SpectrumView, Unit, ValueRange};
use innards_ui::{Align, Color, Cursor, Icon, Rect, Sense, Tip, Ui, Vec2, rect, vec2};

use super::lab::{DIVS, Lab, PER_DIV, SHAPES, SPEEDS, STOP};
use crate::parts::schematic::Board;
use crate::parts::schematic::value::{eng, reading};

pub const HUES: [f32; 4] = [0.855, 0.425, 0.295, 0.975];

/// A pinned wire. It is remembered by a terminal on it, so that it stays
/// put while the circuit changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Probe {
    pub part: u32,
    pub terminal: usize,
    /// Which of the four colours.
    pub color: usize,
}

impl Probe {
    pub fn net(&self, b: &Board) -> Option<usize> {
        let i = b.circuit.parts.iter().position(|p| p.id == self.part)?;
        b.nets.terminals[i].get(self.terminal).copied()
    }
    pub fn hue(&self) -> Hue {
        theme::hue(HUES[self.color % HUES.len()])
    }
}

/// What people would call a net: the input, a supply, or its neighbours.
pub fn net_name(b: &Board, net: usize) -> String {
    let on = |i: &usize| b.nets.terminals[*i].contains(&net);
    let parts: Vec<_> = (0..b.circuit.parts.len()).filter(on).map(|i| &b.circuit.parts[i]).collect();
    if net == 0 {
        return "Ground".into();
    }
    if let Some(p) = parts.iter().find(|p| matches!(p.kind, PartKind::Input { .. } | PartKind::Output { .. })) {
        return p.label.clone();
    }
    if let Some(PartKind::Rail(v)) = parts.iter().map(|p| &p.kind).find(|k| matches!(k, PartKind::Rail(_))) {
        return format!("{} supply", eng(*v, "V"));
    }
    let names: Vec<&str> = parts.iter().take(2).map(|p| p.label.as_str()).collect();
    names.join(" – ")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Time,
    Spectrum,
    Response,
}

#[derive(Default)]
pub struct Scope {
    pub mode: Mode,
    /// All traces on one scale with a common zero.
    pub together: bool,
    spectra: Vec<(usize, Vec<f32>)>,
    /// Address of the take the spectra belong to.
    of: usize,
    /// Speed to go on with after scrubbing.
    resume: Option<usize>,
}

/// What the picture spans, for a header of any width.
const SIDE: f32 = 196.0;

impl Scope {
    pub fn show(&mut self, ui: &mut Ui, r: Rect, b: &Board, lab: &mut Lab, probes: &mut Vec<Probe>) {
        ui.p.fill(r, 0.0, theme::PLATE.alpha(0.72));
        let mut r = r.inset_xy(12.0, 0.0);
        r.skip_top(8.0);
        // Phones need two rows for the same.
        let head = r.take_top(theme::H_SMALL);
        let second = if r.w < 820.0 {
            r.skip_top(6.0);
            r.take_top(theme::H_SMALL)
        } else {
            head
        };
        self.head(ui, head, second, lab);
        r.skip_top(8.0);
        r.take_bottom(10.0);
        let mut side = r.take_right(SIDE.min(r.w * 0.35));
        side.skip_left(12.0);
        self.values(ui, side, b, lab, probes);
        ui.p.fill(r, theme::R_CONTROL, theme::FILM);
        ui.p.stroke(r, theme::R_CONTROL, ui.p.hair(), theme::EDGE);
        ui.name("scope", r);
        ui.clip(r, theme::R_CONTROL, |ui| match self.mode {
            Mode::Time => self.time(ui, r, b, lab, probes),
            Mode::Spectrum => self.spectrum(ui, r, b, lab, probes),
            Mode::Response => self.response(ui, r, b, lab, probes),
        });
    }

    /// The same row twice if everything fits into one.
    fn head(&mut self, ui: &mut Ui, r: Rect, second: Rect, lab: &mut Lab) {
        let mut flow = r.flow_x(8.0);
        let mut speed = lab.speed;
        let slot = flow.next(if r.w > 900.0 { 292.0 } else { 252.0f32.min(r.w - 148.0) });
        let resp = Segmented::new("speed").show(ui, slot, &mut speed, &SPEEDS.map(|s| s.0));
        if resp.changed() {
            lab.set_speed(speed);
        }
        ui.name("speed", slot);
        ui.tooltip(&resp, || {
            Tip::new("Time").shortcut("x").text("Watch the circuit in slow motion, up to a thousand times slower. Live shows averages, as the eye would see them.")
        });
        flow.skip(4.0);
        // While nothing plays the tone it is, whatever was chosen.
        let mut tone = !lab.hears_song() as usize;
        let slot = flow.next(136.0);
        let resp = Segmented::new("signal").show(ui, slot, &mut tone, &["Song", "Test tone"]);
        if resp.changed() {
            lab.tone = tone == 1;
        }
        ui.tooltip(&resp, || {
            Tip::new("What goes in").text("The signal of the song, or a silent test tone that only the bench can see. While nothing plays it is always the tone.")
        });
        let room = match (second.y > r.y, self.mode) {
            (true, _) => 540.0,
            (_, Mode::Time) => 944.0,
            _ => 760.0,
        };
        if !lab.hears_song() && r.w > room {
            self.tone(ui, &mut flow, r, lab);
        }
        let mut right = second;
        let mut mode = self.mode as usize;
        let resp = Segmented::new("mode").show(ui, right.take_right(194.0), &mut mode, &["Time", "Spectrum", "Response"]);
        ui.tooltip(&resp, || {
            Tip::new("Picture").text("Voltage over time, the spectrum of the pinned wires, or how loud the circuit lets every frequency out.")
        });
        self.mode = [Mode::Time, Mode::Spectrum, Mode::Response][mode];
        lab.wants_response = self.mode == Mode::Response;
        if self.mode == Mode::Time {
            right.take_right(8.0);
            // There is no room for it on phones.
            if r.w > 430.0 {
                let b = Button::new("One scale").on(self.together).tip("One scale", "Draw all traces against the same volts and zero line, instead of each as large as it fits.");
                if b.show(ui, right.take_right(78.0)).clicked {
                    self.together = !self.together;
                }
                right.take_right(8.0);
            }
            self.zoom(ui, right.take_right(118.0), lab);
        }
    }

    fn tone(&self, ui: &mut Ui, flow: &mut innards_ui::Flow, r: Rect, lab: &mut Lab) {
        if r.w > 1020.0 {
            let mut shape = SHAPES.iter().position(|s| s.1 == lab.shape).unwrap_or(0);
            Segmented::new("shape").show(ui, flow.next(148.0), &mut shape, &SHAPES.map(|s| s.0));
            lab.shape = SHAPES[shape].1;
        }
        let hz = ValueRange::log(20.0, 5000.0);
        let pitch = NumberField::new("Test pitch").range(hz).unit(Unit::Hz).default(200.0).tip("Pitch of the test tone, in whole cycles per picture").show(ui, flow.next(62.0), &mut lab.hz);
        if !pitch.held && !pitch.focused {
            lab.hz = lab.tone_hz();
        }
        let level = ValueRange::linear(0.0, 1.0);
        NumberField::new("Test level").range(level).unit(Unit::Percent).default(0.25).tip("Level of the test tone").show(ui, flow.next(48.0), &mut lab.level);
    }

    fn zoom(&self, ui: &mut Ui, mut r: Rect, lab: &mut Lab) {
        let minus = Button::icon(Icon::Minus).ghost().enabled(lab.per_div > 0).tip("Shorter time", "Zoom in on time.");
        if minus.show(ui, r.take_left(22.0)).clicked {
            lab.per_div -= 1;
        }
        let plus = Button::icon(Icon::Plus).ghost().enabled(lab.per_div + 1 < PER_DIV.len()).tip("Longer time", "See more at once.");
        if plus.show(ui, r.take_right(22.0)).clicked {
            lab.per_div += 1;
        }
        let text = format!("{}/div", eng(PER_DIV[lab.per_div] as f64, "s"));
        ui.p.text_in(r, Align::Center, &text, &theme::number().size(11.0));
    }

    fn values(&mut self, ui: &mut Ui, mut r: Rect, b: &Board, lab: &Lab, probes: &mut Vec<Probe>) {
        if probes.is_empty() {
            let style = theme::small();
            ui.p.paragraph(r, Align::Left, &ui.hands("Click a wire to see its voltage here. Up to four at a time."), &style);
            return;
        }
        let row = (r.h / 4.0).min(44.0);
        let mut gone = None;
        for (i, probe) in probes.iter().enumerate() {
            let Some(net) = probe.net(b) else { continue };
            let mut line = r.take_top(row);
            let hue = probe.hue();
            let resp = ui.interact(ui.id(("probe", i)), line, Sense::CLICK);
            if resp.hovered {
                ui.p.fill(line, theme::R_CONTROL, theme::PLATE_HI);
                let x = Button::icon(Icon::Close).id(("unpin", i)).ghost().tip("Unpin", "Take this trace off the scope.");
                if x.show(ui, line.take_right(20.0).centered(20.0, 20.0)).clicked {
                    gone = Some(i);
                }
            }
            let dot = line.take_left(16.0).center();
            ui.p.with_glow(0.8, |p| p.circle(dot, 3.5, hue.base));
            let (top, bottom) = line.split_y(0.5, 0.0);
            let name = net_name(b, net);
            ui.p.text_in(top, Align::Left, &name, &theme::body().size(12.0));
            if let Some(m) = lab.take.as_ref().map(|t| t.mean()).filter(|m| net < m.volts.len()) {
                let instant = lab.now.volts.get(net).filter(|_| !lab.is_live());
                if let Some(v) = instant {
                    let text = volts(*v);
                    ui.p.text_in(top, Align::Right, &text, &theme::number().size(11.5).color(hue.base));
                }
                let swing = m.swing.get(net).copied().unwrap_or(0.0);
                let text = format!("mean {}   ± {}", volts(m.volts[net]), volts(swing));
                ui.p.text_in(bottom, Align::Left, &text, &theme::small().size(theme::T_TINY));
            }
        }
        if let Some(i) = gone {
            probes.remove(i);
        }
    }

    fn time(&mut self, ui: &mut Ui, r: Rect, b: &Board, lab: &mut Lab, probes: &[Probe]) {
        graticule(ui, r);
        self.scrub(ui, r, lab);
        let Some(t) = lab.take.clone().filter(|t| t.nets == b.nets.count) else {
            return;
        };
        let plot = r.inset_xy(0.0, 10.0);
        let nets: Vec<(Hue, usize)> = probes.iter().filter_map(|p| Some((p.hue(), p.net(b)?))).collect();
        let shown = |net: usize| t.volts(net).skip(lab.start).take(lab.shown);
        let span = |net: usize| shown(net).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let all = nets.iter().map(|n| span(n.1)).fold((0.0f32, 0.0f32), |a, s| (a.0.min(s.0), a.1.max(s.1)));
        if self.together && all.1 > all.0 {
            let y = plot.bottom() + (all.0 / (all.1 - all.0)) * plot.h;
            ui.p.hline(r.x, r.right(), y, ui.p.hair(), theme::BONE_DIM.alpha(0.6));
            ui.p.text(r.x + 5.0, y - 3.0, "0 V", &theme::small().size(theme::T_TINY));
        }
        let beam = if lab.is_live() { 1.0 } else { (lab.at - lab.start as f32) / lab.shown.max(1) as f32 };
        for (hue, net) in nets {
            let (lo, hi) = if self.together { all } else { span(net) };
            // Noise far below a millivolt is not worth magnifying.
            let (mid, half) = ((lo + hi) / 2.0, ((hi - lo) / 2.0).max(1e-3));
            let columns = (plot.w as usize * 2).clamp(2, lab.shown.max(2));
            let step = lab.shown as f32 / columns as f32;
            let v: Vec<f32> = shown(net).collect();
            let points: Vec<Vec2> = (0..columns)
                .filter_map(|i| Some((i, *v.get((i as f32 * step) as usize)?)))
                .map(|(i, v)| vec2(plot.x + plot.w * i as f32 / (columns - 1) as f32, plot.center().y - (v - mid) / half * plot.h * 0.5))
                .collect();
            let seen = ((beam * points.len() as f32) as usize).clamp(1, points.len().max(1));
            ui.p.polyline(&points, (1.2, hue.base.alpha(0.32)));
            ui.p.with_glow(0.9, |p| p.polyline(&points[..seen.min(points.len())], (1.6, hue.base)));
            if let Some(at) = points.get(seen - 1).filter(|_| !lab.is_live()) {
                ui.p.with_glow(1.8, |p| p.circle(*at, 2.6, hue.bright));
            }
        }
        if !lab.is_live() {
            let x = plot.x + plot.w * beam.clamp(0.0, 1.0);
            ui.p.vline(x, r.y, r.bottom(), ui.p.hair(), theme::BONE.alpha(0.35));
        }
    }

    /// Dragging over the trace holds time and moves it by hand.
    fn scrub(&mut self, ui: &mut Ui, r: Rect, lab: &mut Lab) {
        let id = ui.id("scrub");
        let resp = ui.interact(id, r, Sense::DRAG_NOW | Sense::NUDGE);
        if resp.hovered {
            ui.set_cursor(Cursor::ResizeX);
        }
        if resp.pressed && self.resume.is_none() {
            self.resume = Some(lab.speed);
        }
        if resp.held {
            lab.speed = STOP;
            lab.at = lab.column((resp.pointer.x - r.x) / r.w);
        } else if let Some(s) = self.resume.take() {
            lab.speed = s;
        }
        let scroll = ui.scroll_on(id).y;
        let turned = ui.state::<f32>(id);
        *turned += scroll;
        if turned.abs() > 30.0 {
            let up = *turned > 0.0;
            *turned = 0.0;
            lab.per_div = if up { lab.per_div.saturating_sub(1) } else { (lab.per_div + 1).min(PER_DIV.len() - 1) };
        }
        ui.tooltip(&resp, || Tip::new("Scope").text("Drag to move through time by hand. Scroll to zoom."));
    }

    fn spectrum(&mut self, ui: &mut Ui, r: Rect, b: &Board, lab: &Lab, probes: &[Probe]) {
        let view = SpectrumView { min_db: -100.0, max_db: 20.0, db_per_octave: 0.0, ..Default::default() };
        view.grid(&mut ui.p, r);
        let Some(t) = lab.take.as_ref().filter(|t| t.nets == b.nets.count) else {
            return view.numbers(&mut ui.p, r);
        };
        let of = std::sync::Arc::as_ptr(t) as usize;
        if self.of != of {
            self.spectra.clear();
            self.of = of;
        }
        for p in probes {
            let Some(net) = p.net(b) else { continue };
            let known = self.spectra.iter().position(|s| s.0 == net);
            let i = known.unwrap_or_else(|| {
                self.spectra.push((net, decibels(t.volts(net).skip(lab.start).take(lab.shown).collect())));
                self.spectra.len() - 1
            });
            curve(ui, r, &self.spectra[i].1, 0.5 / t.step, &view, p.hue().base);
        }
        view.numbers(&mut ui.p, r);
    }

    fn response(&self, ui: &mut Ui, r: Rect, b: &Board, lab: &Lab, probes: &[Probe]) {
        let Some((nyquist, db)) = &lab.response else {
            SpectrumView::default().grid(&mut ui.p, r);
            return SpectrumView::default().numbers(&mut ui.p, r);
        };
        let top = db.iter().flatten().fold(-60.0f32, |m, v| m.max(*v));
        let max_db = ((top + 6.0) / 12.0).ceil() * 12.0;
        let view = SpectrumView { min_db: max_db - 60.0, max_db, db_per_octave: 0.0, ..Default::default() };
        view.grid(&mut ui.p, r);
        for (i, (id, _)) in b.circuit.outputs().iter().enumerate() {
            let own = probes.iter().find(|p| p.net(b) == Probe { part: *id, terminal: 0, color: 0 }.net(b));
            let color = own.map_or(theme::hue(0.555), |p| p.hue()).base;
            if let Some(db) = db.get(i) {
                curve(ui, r, db, *nyquist, &view, color);
            }
        }
        view.numbers(&mut ui.p, r);
    }
}

/// Microvolts and less are numerical dust.
fn volts(v: f32) -> String {
    reading(if v.abs() < 5e-6 { 0.0 } else { v as f64 }, "V")
}

fn graticule(ui: &mut Ui, r: Rect) {
    let hair = ui.p.hair();
    for i in 1..DIVS {
        ui.p.vline(r.at(i as f32 / DIVS as f32, 0.0).x, r.y, r.bottom(), hair, theme::EDGE.alpha(0.55));
    }
    for i in 1..4 {
        ui.p.hline(r.x, r.right(), r.at(0.0, i as f32 / 4.0).y, hair, theme::EDGE.alpha(if i == 2 { 1.0 } else { 0.55 }));
    }
}

fn decibels(mut x: Vec<f32>) -> Vec<f32> {
    let n = x.len().next_power_of_two().max(2048);
    let mean = x.iter().sum::<f32>() / x.len().max(1) as f32;
    let k = 4.0 / x.len().max(1) as f32;
    let w = hann(x.len());
    x.iter_mut().zip(w).for_each(|(x, w)| *x = (*x - mean) * w * k);
    x.resize(n, 0.0);
    let mut im = vec![0.0; n];
    Fft::new(n).forward(&mut x, &mut im);
    (0..n / 2).map(|i| 20.0 * x[i].hypot(im[i]).max(1e-7).log10()).collect()
}

/// A line of decibels over frequency.
fn curve(ui: &mut Ui, r: Rect, db: &[f32], nyquist: f32, view: &SpectrumView, c: Color) {
    let n = (r.w / 1.5) as usize;
    let at = |hz: f32| {
        let x = (hz / nyquist * db.len() as f32).clamp(0.0, db.len() as f32 - 1.001);
        let (i, t) = (x as usize, x.fract());
        db[i] + (db[(i + 1).min(db.len() - 1)] - db[i]) * t
    };
    let mut points = Vec::with_capacity(n + 1);
    let mut before = view.low_hz;
    for i in 0..=n {
        let x = r.x + r.w * i as f32 / n.max(1) as f32;
        let hz = view.hz(r, x);
        // Where bins are finer than pixels the loudest counts.
        let bins = ((before / nyquist * db.len() as f32) as usize + 1)..((hz / nyquist * db.len() as f32) as usize + 1);
        let top = bins.clone().filter_map(|i| db.get(i)).fold(at(hz), |m, v| m.max(*v));
        points.push(vec2(x, view.y(r, if hz < nyquist { top } else { view.min_db }).clamp(r.y, r.bottom() + 4.0)));
        before = hz;
    }
    ui.p.area(&points, r.bottom(), c.alpha(0.16), c.alpha(0.0));
    ui.p.with_glow(0.8, |p| p.polyline(&points, (1.5, c)));
}

/// A short scale of the voltage colours.
pub fn legend(ui: &mut Ui, r: Rect, scale: f32) {
    let bar = rect(r.x, r.center().y - 2.0, r.w, 4.0);
    let n = 24;
    for i in 0..n {
        let v = i as f32 / (n - 1) as f32 * 2.0 - 1.0;
        let (c, _) = crate::parts::schematic::volt_color(v, 1.0);
        ui.p.fill(bar.col(i, n, 0.0).inset_xy(-0.3, 0.0), 0.0, c);
    }
    let style = theme::number().size(theme::T_TINY).color(theme::BONE_DIM);
    let text = eng((scale as f64 * 10.0).round() / 10.0, "V");
    ui.p.text_in(rect(r.x, bar.bottom() + 2.0, r.w, 12.0), Align::Left, &format!("−{text}"), &style);
    ui.p.text_in(rect(r.x, bar.bottom() + 2.0, r.w, 12.0), Align::Center, "0", &style);
    ui.p.text_in(rect(r.x, bar.bottom() + 2.0, r.w, 12.0), Align::Right, &format!("+{text}"), &style);
}
