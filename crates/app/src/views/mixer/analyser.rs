//! What leaves the selected channel, or the master: spectrum, width and
//! loudness.

use std::collections::VecDeque;

use innards_song::MASTER;
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::*;
use innards_ui::{Align, Rect, Sense, Tip, Ui, rect, vec2};

use crate::desk::Desk;
use crate::parts::ear::Analyzer;

/// Biquad for the loudness weighting (ITU-R BS.1770).
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
    /// The head's shelf of 4 dB above about 1.7 kHz.
    fn shelf(sr: f32) -> Self {
        let (k, q) = ((std::f32::consts::PI * 1_681.974_5 / sr).tan(), 0.707_175_2);
        let vh = 10f32.powf(3.999_843_9 / 20.0);
        let vb = vh.powf(0.499_666_77);
        let a0 = 1.0 + k / q + k * k;
        Self {
            b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
            a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
            z: [0.0; 2],
        }
    }
    /// Low cut around 38 Hz.
    fn cut(sr: f32) -> Self {
        let (k, q) = ((std::f32::consts::PI * 38.135_47 / sr).tan(), 0.500_327_04);
        let a0 = 1.0 + k / q + k * k;
        Self { b: [1.0, -2.0, 1.0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0], z: [0.0; 2] }
    }
}

/// Loudness of a stream: short-term (3 s) and integrated, as broadcasters
/// measure it.
pub struct Loudness {
    sr: f32,
    filters: [[Biquad; 2]; 2],
    sum: f32,
    count: usize,
    /// Mean square of each 100 ms.
    hops: VecDeque<f32>,
    /// How many 400 ms blocks were how loud: 0.1 LU from −70 to +10.
    blocks: Vec<u32>,
}

impl Loudness {
    pub fn new(sr: f32) -> Self {
        let f = [Biquad::shelf(sr), Biquad::cut(sr)];
        Self { sr, filters: [f, f], sum: 0.0, count: 0, hops: VecDeque::new(), blocks: vec![0; 800] }
    }

    fn lufs(power: f32) -> f32 {
        -0.691 + 10.0 * power.max(1e-12).log10()
    }

    pub fn feed(&mut self, l: &[f32], r: &[f32]) {
        let hop = (self.sr * 0.1) as usize;
        for (l, r) in l.iter().zip(r) {
            for (x, f) in [*l, *r].into_iter().zip(&mut self.filters) {
                let y = f[0].run(if x.is_finite() { x } else { 0.0 });
                let y = f[1].run(y);
                self.sum += y * y;
            }
            self.count += 1;
            if self.count == hop {
                self.hops.push_back(self.sum / hop as f32);
                (self.sum, self.count) = (0.0, 0);
                while self.hops.len() > 30 {
                    self.hops.pop_front();
                }
                if self.hops.len() >= 4 {
                    let block = Self::lufs(self.hops.iter().rev().take(4).sum::<f32>() / 4.0);
                    if block > -70.0 {
                        let i = ((block + 70.0) * 10.0) as usize;
                        self.blocks[i.min(799)] += 1;
                    }
                }
            }
        }
    }

    pub fn short(&self) -> f32 {
        if self.hops.is_empty() { -120.0 } else { Self::lufs(self.hops.iter().sum::<f32>() / self.hops.len() as f32) }
    }

    /// Quiet parts don't count: everything 10 LU below the average is left
    /// out.
    pub fn integrated(&self) -> f32 {
        let level = |i: usize| (i as f32 + 0.5) / 10.0 - 70.0;
        let mean = |from: f32| {
            let (mut power, mut n) = (0.0f64, 0u64);
            for (i, c) in self.blocks.iter().enumerate().filter(|(i, _)| level(*i) >= from) {
                power += f64::from(*c) * 10f64.powf(f64::from(level(i) + 0.691) / 10.0);
                n += u64::from(*c);
            }
            if n == 0 { -120.0 } else { Self::lufs((power / n as f64) as f32) }
        };
        let first = mean(-70.0);
        if first < -70.0 { first } else { mean(first - 10.0) }
    }
}

#[derive(Default)]
pub struct Analyser {
    ear: Analyzer,
    /// Highest level of each bin, falling slowly.
    held: Vec<f32>,
    loudness: Option<Loudness>,
    correlation: f32,
    /// Show the master although another channel is selected.
    master: bool,
    source: Option<u64>,
    /// Song time up to which sound was measured.
    fed: f64,
}

const TAP: usize = 4096;

impl Analyser {
    pub fn reset(&mut self) {
        self.loudness = None;
        self.held.clear();
    }

    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, tall: bool) {
        let chosen = desk.sel.track.filter(|t| *t != MASTER).and_then(|t| desk.p.track(t)).map(|t| (t.id, t.name.clone(), theme::hue(t.hue)));
        let source = if self.master { None } else { chosen.as_ref().map(|c| c.0) };
        if self.source != source {
            self.source = source;
            self.reset();
        }
        let hue = if self.master { theme::NEUTRAL } else { chosen.as_ref().map_or(theme::NEUTRAL, |c| c.2) };
        let (mut l, mut rt) = ([0.0f32; TAP], [0.0f32; TAP]);
        if source.is_some() {
            desk.studio.focus_scope(&mut l, &mut rt);
        } else {
            desk.studio.master_scope(&mut l, &mut rt);
        }
        self.listen(ui, desk, &l, &rt);

        let hair = ui.p.hair();
        ui.p.plate(r, theme::R_PLATE, theme::PLATE.alpha(0.45), hair, theme::EDGE);
        let mut x = r.inset(10.0);
        let head = x.take_top(24.0);
        let mut which = (self.master || chosen.is_none()) as usize;
        let name = chosen.as_ref().map_or("Channel", |c| c.1.as_str());
        let w = head.w.min(220.0);
        let seg = ui.disabled(chosen.is_none(), |ui| Segmented::new("listen to").hue(hue).show(ui, rect(head.x, head.y, w, head.h), &mut which, &[name, "Master"]));
        if seg.changed() {
            self.master = which == 1;
        }
        x.take_top(8.0);
        let (spectrum_r, image, numbers) = if tall {
            let numbers = x.take_bottom(96.0);
            x.take_bottom(8.0);
            let image = x.take_bottom((x.h * 0.45).min(x.w));
            x.take_bottom(8.0);
            (x, image, numbers)
        } else if r.w > 340.0 {
            let mut side = x.take_right(118.0);
            x.take_right(8.0);
            let numbers = side.take_bottom(78.0);
            side.take_bottom(6.0);
            (x, side, numbers)
        } else {
            // Little room: the spectrum alone.
            return self.spectrum(ui, desk, x, hue);
        };
        self.spectrum(ui, desk, spectrum_r, hue);
        self.image(ui, image, &l, &rt, hue);
        self.numbers(ui, numbers, hue);
    }

    fn listen(&mut self, ui: &Ui, desk: &Desk, l: &[f32], r: &[f32]) {
        self.ear.feed(&l[TAP - 2048..], &r[TAP - 2048..], ui.dt());
        if self.held.len() != self.ear.db.len() {
            self.held = self.ear.db.to_vec();
        }
        for (h, d) in self.held.iter_mut().zip(self.ear.db.iter()) {
            *h = d.max(*h - 9.0 * ui.dt());
        }
        let (mut lr, mut ll, mut rr) = (0.0, 1e-9, 1e-9);
        for (a, b) in l.iter().zip(r) {
            lr += a * b;
            ll += a * a;
            rr += b * b;
        }
        let c = if ll + rr < 1e-5 { 0.0 } else { lr / (ll * rr).sqrt() };
        self.correlation += (c - self.correlation) * (1.0 - (-6.0 * ui.dt()).exp());
        // The tap holds the newest samples: as many as the clock has moved
        // are new. Nothing is measured while the song stands still.
        let sr = desk.studio.sample_rate();
        let now = ui.time();
        let new = ((now - self.fed).max(0.0) * f64::from(sr)) as usize;
        self.fed = now;
        if desk.playing() {
            let new = new.min(TAP);
            self.loudness.get_or_insert_with(|| Loudness::new(sr)).feed(&l[TAP - new..], &r[TAP - new..]);
        }
    }

    fn spectrum(&self, ui: &mut Ui, desk: &Desk, r: Rect, hue: Hue) {
        let hair = ui.p.hair();
        ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.94), hair, theme::EDGE);
        let area = r.inset(8.0);
        let view = SpectrumView::default();
        let nyquist = desk.studio.sample_rate() / 2.0;
        ui.clip(r.inset(1.0), theme::R_CONTROL, |ui| {
            view.grid(&mut ui.p, area);
            ui.p.with_opacity(0.3, |p| spectrum(p, area, &self.held, nyquist, &view, theme::NEUTRAL));
            spectrum(&mut ui.p, area, &self.ear.db, nyquist, &view, hue);
            view.numbers(&mut ui.p, area);
        });
    }

    /// Left against right, turned so that mono stands upright.
    fn image(&self, ui: &mut Ui, r: Rect, l: &[f32], rt: &[f32], hue: Hue) {
        let hair = ui.p.hair();
        ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.94), hair, theme::EDGE);
        let mut x = r.inset(8.0);
        let bar = x.take_bottom(10.0);
        x.take_bottom(4.0);
        let c = x.center();
        let radius = (x.w.min(x.h) * 0.5).max(1.0);
        for d in [vec2(1.0, 1.0), vec2(1.0, -1.0)] {
            ui.p.line(c - d * radius * 0.7, c + d * radius * 0.7, innards_ui::Stroke::new(hair, theme::EDGE));
        }
        let top = l.iter().chain(rt).fold(0.05f32, |m, v| m.max(v.abs()));
        let k = radius / top * 0.7;
        let points: Vec<_> = l
            .iter()
            .zip(rt)
            .skip(TAP - 1024)
            .map(|(a, b)| c + vec2((b - a) * k * 0.707, -(a + b) * k * 0.707))
            .collect();
        ui.clip(r.inset(1.0), theme::R_CONTROL, |ui| {
            ui.p.with_additive(|p| p.with_glow(0.3, |p| p.polyline(&points, (0.75, hue.base.alpha(0.55)))));
        });
        let small = theme::small().size(theme::T_TINY);
        ui.p.text_in(rect(x.x, x.y, 12.0, 12.0), Align::Left, "L", &small);
        ui.p.text_in(rect(x.right() - 12.0, x.y, 12.0, 12.0), Align::Right, "R", &small);
        // Correlation: right is mono, left cancels out.
        let y = bar.center().y;
        ui.p.hline(bar.x, bar.right(), y, hair.max(0.75), theme::BONE_FAINT);
        ui.p.vline(bar.center().x, y - 3.0, y + 3.0, hair, theme::BONE_DIM);
        let at = vec2(bar.center().x + bar.w * 0.5 * self.correlation.clamp(-1.0, 1.0), y);
        let color = if self.correlation < -0.05 { theme::WARN } else { hue.base };
        ui.p.with_glow(0.9, |p| p.circle(at, 3.0, color));
        let resp = ui.interact(ui.id("image"), r, Sense::HOVER);
        ui.tooltip(&resp, || {
            Tip::new("Width").value(format!("{:+.2}", self.correlation).replace('-', "−")).text("A line is mono, a cloud is wide. If the dot below moves left of the middle, parts of the sound vanish on a single speaker.")
        });
    }

    fn numbers(&mut self, ui: &mut Ui, r: Rect, hue: Hue) {
        let (short, whole) = self.loudness.as_ref().map_or((-120.0, -120.0), |l| (l.short(), l.integrated()));
        let show = |v: f32| if v < -69.0 { "–".to_string() } else { format!("{v:.1}").replace('-', "−") };
        let hair = ui.p.hair();
        ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.94), hair, theme::EDGE);
        let x = r.inset_xy(8.0, 6.0);
        for (i, (label, v)) in [("now", short), ("whole song", whole)].into_iter().enumerate() {
            let c = if r.w > 200.0 { x.col(i, 2, 10.0) } else { x.row(i, 2, 4.0) };
            ui.p.text_in(rect(c.x, c.y, c.w, 12.0), Align::Left, label, &theme::engraved());
            let size = if r.w > 200.0 { 24.0 } else { 16.0 };
            let y = c.y + 13.0;
            let w = ui.p.text_in(rect(c.x, y, c.w, size), Align::Left, &show(v), &theme::number().size(size).color(theme::BONE));
            if v >= -69.0 && c.w - w > 34.0 {
                let unit = rect(c.x + w + 4.0, y + size - 15.0, 32.0, 12.0);
                ui.p.text_in(unit, Align::Left, "LUFS", &theme::small().size(theme::T_TINY));
            }
        }
        if r.w > 200.0 {
            // From −36 to 0 LUFS, with the usual target for streaming.
            let bar = rect(x.x, r.bottom() - 26.0, x.w, 4.0);
            let at = |v: f32| ((v + 36.0) / 36.0).clamp(0.0, 1.0);
            ui.p.fill(bar, 2.0, theme::BONE.alpha(0.08));
            ui.p.with_glow(0.6, |p| p.fill(rect(bar.x, bar.y, bar.w * at(short), bar.h), 2.0, hue.base));
            let mark = bar.x + bar.w * at(-14.0);
            ui.p.vline(mark, bar.y - 3.0, bar.bottom() + 3.0, 1.0, theme::BONE);
            ui.p.text_in(rect(mark - 20.0, bar.bottom() + 4.0, 40.0, 12.0), Align::Center, "−14", &theme::number().size(theme::T_TINY).color(theme::BONE_DIM));
        }
        let resp = ui.interact(ui.id("loudness"), r, Sense::CLICK);
        ui.name("loudness", r);
        ui.tooltip(&resp, || Tip::new("Loudness").value("LUFS").text("The last three seconds, and everything since you started. Streaming services play songs at about −14. Click to start again."));
        if resp.clicked {
            self.loudness = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_sine_reads_as_the_standard_says() {
        // 997 Hz at 0 dBFS in one channel is −3.01 LUFS.
        let mut l = Loudness::new(48_000.0);
        let x: Vec<f32> = (0..48_000 * 4).map(|i| (i as f32 * 997.0 / 48_000.0 * std::f32::consts::TAU).sin()).collect();
        l.feed(&x, &vec![0.0; x.len()]);
        assert!((l.short() + 3.01).abs() < 0.1, "{}", l.short());
        assert!((l.integrated() + 3.01).abs() < 0.15, "{}", l.integrated());
        // Silence afterwards doesn't pull the whole down.
        let quiet = vec![0.0; 48_000 * 10];
        l.feed(&quiet, &quiet);
        assert!((l.integrated() + 3.01).abs() < 0.3, "{}", l.integrated());
        assert!(l.short() < -100.0);
    }
}
