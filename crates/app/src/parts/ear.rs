//! Listens to the master output for the pictures of sound.

use innards_dsp::fft::{Fft, hann};
use innards_ui::theme::NEUTRAL;
use innards_ui::widgets::{SpectrumView, spectrum};
use innards_ui::{Rect, Ui};

use crate::desk::Desk;

const N: usize = 2048;

/// Turns the latest samples into a smooth spectrum in dB.
pub struct Analyzer {
    fft: Fft,
    window: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    /// One value per FFT bin, falling back smoothly.
    pub db: Vec<f32>,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self {
            fft: Fft::new(N),
            window: hann(N),
            re: vec![0.0; N],
            im: vec![0.0; N],
            db: vec![-120.0; N / 2],
        }
    }
}

impl Analyzer {
    /// Feed the last `N` samples of both channels.
    pub fn feed(&mut self, left: &[f32], right: &[f32], dt: f32) {
        for (i, x) in self.re.iter_mut().enumerate() {
            *x = 0.5 * (left[i] + right[i]) * self.window[i];
        }
        self.im.fill(0.0);
        self.fft.forward(&mut self.re, &mut self.im);
        let k = 4.0 / N as f32;
        for (i, db) in self.db.iter_mut().enumerate() {
            let m = (self.re[i].hypot(self.im[i]) * k).max(1e-6);
            let now = 20.0 * m.log10();
            *db = now.max(*db - 60.0 * dt);
        }
    }
}

/// What the master output sounds like right now.
pub struct Ear {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub spectrum: Analyzer,
    loud: f32,
    nyquist: f32,
}

impl Default for Ear {
    fn default() -> Self {
        Self { left: vec![0.0; N], right: vec![0.0; N], spectrum: Analyzer::default(), loud: 0.0, nyquist: 24_000.0 }
    }
}

impl Ear {
    pub fn listen(&mut self, desk: &Desk, dt: f32) {
        desk.studio.master_scope(&mut self.left, &mut self.right);
        self.nyquist = desk.studio.sample_rate() / 2.0;
        let peak = self.left.iter().chain(&self.right).fold(0.0_f32, |m, x| m.max(x.abs()));
        self.loud = peak.max(self.loud - dt);
        if self.hears() {
            self.spectrum.feed(&self.left, &self.right, dt);
        }
    }

    /// Something is sounding, or did a moment ago.
    pub fn hears(&self) -> bool {
        self.loud > 1e-4
    }

    pub fn draw(&self, ui: &mut Ui, r: Rect) {
        spectrum(&mut ui.p, r, &self.spectrum.db, self.nyquist, &SpectrumView::default(), NEUTRAL);
    }
}
