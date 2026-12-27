//! Living pictures: one for every kind of section. They show what the chip
//! really does, from its telemetry and signals, and most can be grabbed.

mod board;
mod filters;
mod levels;
mod motion;
mod sampling;
mod space;
mod voice;

use std::collections::VecDeque;

use innards_engine::View;
use innards_ui::theme;
use innards_ui::widgets::{Adsr, AdsrEditor, caption};
use innards_ui::{Align, Rect, Ui, rect};

use super::anatomy::{Section, Source};
use super::layout::{Control, Item};
use super::{Act, Cx, controls};
use crate::desk::Desk;
use crate::parts::ear::Analyzer;

/// Values kept per frame of a trace.
const WIDTH: usize = 8;

/// What a picture remembers between frames.
#[derive(Default)]
pub struct State {
    trace: VecDeque<[f32; WIDTH]>,
    before: Option<Analyzer>,
    after: Option<Analyzer>,
    /// Slowly followed values, e.g. levels.
    smooth: Vec<f32>,
    /// What is being dragged.
    grab: Option<usize>,
    /// Name, width and columns of a drawn sample.
    peaks: Option<(String, u32, Vec<[f32; 2]>)>,
    /// The last thing a scope saw, for when it goes quiet.
    held: Vec<f32>,
    /// Key held down by the mouse.
    key: Option<u8>,
}

impl State {
    /// Add a frame to the trace; `false` if nothing has moved for so long
    /// that the picture stands still.
    fn push(&mut self, v: &[f32], keep: usize) -> bool {
        let mut row = [0.0; WIDTH];
        for (r, x) in row.iter_mut().zip(v) {
            *r = if x.is_finite() { *x } else { 0.0 };
        }
        let still = self.trace.len() >= keep && self.trace.iter().all(|t| *t == row);
        if !still {
            self.trace.push_back(row);
            while self.trace.len() > keep {
                self.trace.pop_front();
            }
        }
        !still
    }

    /// Follow `to` like a needle: up fast, down slowly.
    fn needle(&mut self, i: usize, to: f32, dt: f32) -> f32 {
        if self.smooth.len() <= i {
            self.smooth.resize(i + 1, 0.0);
        }
        let to = if to.is_finite() { to } else { 0.0 };
        let rate = if to > self.smooth[i] { 30.0 } else { 6.0 };
        self.smooth[i] += (to - self.smooth[i]) * (1.0 - (-rate * dt).exp());
        self.smooth[i]
    }
}

pub(super) fn show(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) -> Option<Act> {
    let src = s.source.as_ref();
    match s.view {
        View::Knobs => {}
        View::Envelope => envelope(ui, desk, cx, s, r),
        View::Filter => filters::filter(ui, desk, cx, s, st, r),
        View::Eq => filters::eq(ui, desk, cx, s, st, r),
        View::Spectrum => filters::spectra(ui, desk, cx, s, st, r),
        View::Scope => motion::scope(ui, desk, cx, s, st, r),
        View::Reduction => levels::reduction(ui, desk, cx, s, st, r),
        View::Bands => levels::bands(ui, desk, cx, s, st, r),
        View::Pitch => voice::pitch(ui, desk, cx, s, st, r),
        View::Voice => voice::mouth(ui, desk, cx, s, st, r),
        View::Space => space::space(ui, desk, cx, s, st, r),
        View::Sample => sampling::sample(ui, desk, cx, s, st, r),
        View::Pads => sampling::pads(ui, desk, cx, s, st, r),
        View::Grains => sampling::grains(ui, desk, cx, s, st, r),
        View::Steps => sampling::steps(ui, desk, cx, s, r),
        View::Circuit => board::board(ui, desk, cx, src, &s.title, r),
        View::Selector => selector(ui, desk, cx, s, r),
    }
    None
}

/// A dark window in the plate.
fn screen(ui: &mut Ui, r: Rect) -> Rect {
    let hair = ui.p.hair();
    ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.94), hair, theme::EDGE);
    r.inset(7.0)
}

fn name(ui: &mut Ui, r: Rect, title: &str) {
    caption(&mut ui.p, r, Align::Left, title);
}

/// A live number in the upper right corner.
fn number(ui: &mut Ui, r: Rect, text: &str) {
    let line = rect(r.x + 8.0, r.y + 5.0, r.w - 16.0, 13.0);
    ui.p.text_in(line, Align::Right, &text.replace('-', "−"), &theme::number());
}

/// Telemetry of the section's chip.
fn telemetry<'a>(desk: &mut Desk, cx: &Cx, s: Option<&Source>, out: &'a mut [f32]) -> &'a [f32] {
    let n = s.and_then(|s| s.chip.as_ref()).map_or(0, |c| desk.watch(cx.id, c.key, out));
    &out[..n]
}

fn chip_kind(s: &Section) -> &str {
    s.source.as_ref().and_then(|s| s.chip.as_ref()).map_or("", |c| c.kind.as_str())
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| if v.is_finite() { m.max(v.abs()) } else { m })
}

/// Value of the first knob of the section whose name contains one of these.
fn knob(cx: &Cx, s: &Section, names: &[&str]) -> Option<f32> {
    let i = names.iter().find_map(|n| s.params.iter().find(|i| cx.a.specs[**i].name.contains(n)))?;
    Some(cx.values[*i])
}

fn envelope(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, r: Rect) {
    let mut out = [0.0; 4];
    let live = telemetry(desk, cx, s.source.as_ref(), &mut out).first().copied();
    // More knobs may follow: velocity, a switch.
    let [a, d, su, re, ..] = s.params[..] else {
        screen(ui, r);
        return name(ui, r, &s.title);
    };
    let v = |i: usize| cx.values[i];
    let before = Adsr { attack: v(a), decay: v(d), sustain: v(su), release: v(re) };
    let mut now = before;
    ui.p.fill(r, theme::R_CONTROL, theme::FILM.alpha(0.85));
    let time = controls::range(&cx.a.specs[a]);
    let long = innards_ui::widgets::ValueRange::power(time.min.max(0.001), cx.a.specs[re].max.max(time.max), 4.0);
    let resp = AdsrEditor::new("envelope").hue(cx.hue).time(long).level(live).show(ui, r, &mut now);
    ui.name(&s.title, r);
    // On the right, where the curve has come down.
    caption(&mut ui.p, r, Align::Right, &s.title);
    let pairs = [(a, before.attack, now.attack), (d, before.decay, now.decay), (su, before.sustain, now.sustain), (re, before.release, now.release)];
    if resp.edit.changed || resp.edit.ended {
        let set: Vec<(String, f32)> = pairs
            .iter()
            .filter(|(_, a, b)| a != b)
            .map(|(i, _, v)| (cx.a.specs[*i].name.clone(), v.clamp(cx.a.specs[*i].min, cx.a.specs[*i].max)))
            .collect();
        let (id, key) = (cx.id, crate::desk::id_of(&("envelope", cx.id, &s.title)));
        cx.hand.change(desk, &format!("Shape {}", s.title.to_lowercase()), key, resp.edit, |p| {
            if let Some(d) = p.device_mut(id) {
                d.params.extend(set);
            }
        });
    }
}

fn selector(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, r: Rect) {
    let mut r = r;
    controls::title(ui, r.take_top(18.0), &s.title);
    let Some(&param) = s.params.first() else { return };
    let n = cx.a.specs[param].choices.len();
    let columns = if n <= 4 && (n <= 3 || !cx.full) { 1 } else { 2 };
    controls::show(ui, desk, cx, &Item { param, control: Control::Choice { columns }, at: r }, r);
}
