//! The spectrogram behind the waveform: one picture of the whole sample and
//! a sharper one of what is on screen.

use std::sync::Arc;

use innards_dsp::{Sample, measure};
use innards_ui::theme::{self, Hue};
use innards_ui::{Painter, Rect, TextureId, TextureKind, Ui, rect};

use crate::parts::jobs::{Job, Poll};

const COLS: usize = 1024;
const ROWS: usize = 224;

struct Picture {
    texture: TextureId,
    /// Frames it covers.
    from: f64,
    to: f64,
}

struct Order {
    from: f64,
    to: f64,
    job: Job<Vec<u8>>,
}

#[derive(Default)]
pub struct Spectro {
    of: Option<Arc<Sample>>,
    whole: Option<Picture>,
    near: Option<Picture>,
    order: Option<Order>,
}

impl Spectro {
    /// Keep up with the sample and the frames in view.
    pub fn update(&mut self, ui: &mut Ui, s: &Arc<Sample>, from: f64, to: f64, patient: bool) {
        if !self.of.as_ref().is_some_and(|o| Arc::ptr_eq(o, s)) {
            for p in self.whole.take().into_iter().chain(self.near.take()) {
                ui.p.free_texture(p.texture);
            }
            (self.of, self.order) = (Some(s.clone()), None);
        }
        let n = s.len() as f64;
        loop {
            if let Some(o) = &mut self.order {
                match o.job.poll(patient) {
                    Poll::Working => return,
                    Poll::Failed => self.order = None,
                    Poll::Done(data) => {
                        let (from, to) = (o.from, o.to);
                        self.order = None;
                        let old = if from == 0.0 && to == n { &mut self.whole } else { &mut self.near };
                        let texture = old.take().map(|p| p.texture);
                        let texture = texture.unwrap_or_else(|| ui.p.create_texture(COLS as u32, ROWS as u32, TextureKind::Value));
                        ui.p.update_texture(texture, [0, 0], [COLS as u32, ROWS as u32], data);
                        *old = Some(Picture { texture, from, to });
                    }
                }
            }
            let (a, b) = (from.min(to).max(0.0), from.max(to).min(n));
            let Some((from, to)) = self.missing(a, b, n) else { return };
            let s = s.clone();
            let job = Job::new(ui.waker(), ui.time(), move || {
                let part = from as usize..to as usize;
                let both = s.left()[part.clone()].iter().zip(&s.right()[part]);
                let x: Vec<f32> = both.map(|(l, r)| 0.5 * (l + r)).collect();
                let picture = measure::spectrogram(&x, s.sample_rate, COLS, ROWS);
                picture.iter().map(|v| (v * 255.0) as u8).collect()
            });
            self.order = Some(Order { from, to, job });
        }
    }

    /// The part to draw next, if what there is isn't good enough.
    fn missing(&self, a: f64, b: f64, n: f64) -> Option<(f64, f64)> {
        if n < 64.0 || b - a < 64.0 {
            return None;
        }
        if self.whole.is_none() {
            return Some((0.0, n));
        }
        // The whole picture will do until it is stretched too far.
        if b - a > n * 0.4 {
            return None;
        }
        let fits = |p: &Picture| p.from <= a && p.to >= b && p.to - p.from < 4.0 * (b - a);
        if self.near.as_ref().is_some_and(fits) {
            return None;
        }
        // With some room to scroll into.
        let room = (b - a) * 0.5;
        Some(((a - room).max(0.0).floor(), (b + room).min(n).floor()))
    }

    pub fn working(&self) -> bool {
        self.order.is_some()
    }

    /// Draw into `r`, which shows the frames `from` to `to`; backwards if
    /// `from` is the greater one.
    pub fn draw(&self, p: &mut Painter, r: Rect, from: f64, to: f64, hue: Hue) {
        let (a, b) = (from.min(to), from.max(to));
        let Some(n) = self.of.as_ref().map(|s| s.len() as f64) else { return };
        let near = self.near.as_ref().filter(|p| p.from <= a.max(0.0) && p.to >= b.min(n));
        let near = near.filter(|_| b - a < n * 0.4);
        let Some(pic) = near.or(self.whole.as_ref()) else { return };
        let ramp = [theme::FILM.alpha(0.0), hue.dim.alpha(0.55), hue.bright.alpha(0.95)];
        // Only where there is sound; the texture would repeat.
        let x = |f: f64| r.x + ((f - from) / (to - from)) as f32 * r.w;
        let (x0, x1) = (x(pic.from.max(a)), x(pic.to.min(b)));
        let u = |f: f64| ((f - pic.from) / (pic.to - pic.from)) as f32;
        let (f0, f1) = if x0 <= x1 { (pic.from.max(a), pic.to.min(b)) } else { (pic.to.min(b), pic.from.max(a)) };
        let area = rect(x0.min(x1), r.y, (x1 - x0).abs(), r.h);
        p.heatmap(pic.texture, area, rect(u(f0), 0.0, u(f1) - u(f0), 1.0), 0.0, ramp);
    }
}

/// Height in the picture of a frequency, 0 = top.
pub fn height(hz: f32, sample_rate: f32) -> f32 {
    let top = (0.499 * sample_rate).min(20_000.0);
    1.0 - (hz / 20.0).ln() / (top / 20.0).ln()
}
