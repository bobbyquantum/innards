//! A picture for every kind of chip, showing what it is doing right now.
//!
//! Drawn from the present values of its inputs, its telemetry and its
//! output, whatever tells most.

use std::f32::consts::{PI, TAU};

use innards_dsp::{KernelDef, KernelSpec, filter::eq_curve_hz};
use innards_engine::Prim;
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{draw_curve, scope, trigger};
use innards_ui::{Painter, Rect, Vec2, lerp, rect, vec2};

use super::Live;
use crate::parts::head::{self, Pose};

struct Pic<'a> {
    p: &'a mut Painter,
    r: Rect,
    h: Hue,
    def: &'a KernelDef,
    live: &'a Live<'a>,
}

type C = (f32, f32);
fn mul(a: C, b: C) -> C {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}
fn mag(a: C) -> f32 {
    (a.0 * a.0 + a.1 * a.1).sqrt()
}
fn db(x: f32) -> f32 {
    20.0 * x.max(1e-5).log10()
}
/// Repeatable scatter, 0..1.
fn hash(i: usize) -> f32 {
    ((i as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0)
}

const LOW: f32 = 20.0;
const HIGH: f32 = 20_000.0;

/// The picture of chip `k` in `r`.
pub(super) fn chip(p: &mut Painter, r: Rect, k: &KernelSpec, def: &KernelDef, live: &Live, h: Hue) {
    let mut q = Pic { p, r, h, def, live };
    match k.kind.as_str() {
        "osc" | "supersaw" | "op" | "fm4" | "chaos" | "noise" | "wavetable" | "pulse.train" | "click" => q.wave(&k.kind),
        "additive" => q.partials(),
        "modal" => q.modes(live.telemetry, true),
        "membrane" => q.membrane(),
        "piano" => q.bars(live.telemetry, 1.0, "partials"),
        "string" | "bow" => q.string(),
        "reed" | "flute" | "epiano" => q.pipe(&k.kind),
        "lfo" => q.lfo(),
        "adsr" => q.adsr(),
        "ahd" => q.ahd(),
        "env.points" => q.points(&k.config.points),
        "steps" => q.steps(&k.config.points),
        "quantize" => q.quantize(),
        "s&h" if live.history.len() < 2 => q.faint(160, |t| 0.08 + 0.84 * hash((t * 7.0) as usize + 5)),
        "slew" | "s&h" | "follow" => q.slow(),
        "svf" | "ladder" | "acid" | "comb" | "formant" | "eqband" | "tilt" | "crossover" | "dcblock" | "allpass" => {
            q.filter(&k.kind)
        }
        "eq8" => q.eq(),
        "comp" | "glue" | "limiter" | "gate" | "clipper" | "transient" => q.dynamics(&k.kind),
        "sat" => q.shaper(),
        "multiband" => q.multiband(),
        "duck" => q.duck(),
        "delay" => q.taps(&[(q.v("time"), 1.0, 0.0)], 1.0),
        "echo" => q.echo(),
        "multitap" => q.multitap(),
        "chorus" | "ensemble" | "flanger" => q.lines(),
        "phaser" => q.phaser(),
        "rotary" => q.rotary(),
        "tremolo" => q.tremolo(),
        "tape" | "tapedeck" | "tapestop" => q.reels(&k.kind),
        "vinyl" => q.vinyl(),
        "lofi" => q.lofi(),
        "stutter" | "looper" => q.loops(&k.kind),
        "plate" | "hall" | "shimmer" | "nonlin" => q.space(&k.kind),
        "room" => q.room(),
        "spring" => q.springs(),
        "convolve" => q.envelope(live.telemetry),
        "cloud" => q.grains(3),
        "granular" => q.grains(4),
        "autotune" | "pitch.track" | "harmony" | "pitch.shift" | "octaver" | "freqshift" => q.pitch(&k.kind),
        "vocoder" => q.bars(live.telemetry, 2.0, "bands"),
        "spectral.gate" => q.bars(live.telemetry, 1.0, "bands"),
        "spectral.freeze" | "spectral.blur" | "spectral.shift" | "morph" | "robot" => q.spectrum(),
        "sampler" if k.config.zones.len() > 1 => q.zones(&k.config.zones),
        "sampler" | "slicer" | "sample.read" => q.sample(&k.kind),
        "singer" | "words" => q.singer(),
        "cords" => q.cords(),
        "throat" => q.throat(),
        _ => q.scope(0),
    }
}

/// The curve of a function of one input over −2..2, both axes 0..1 with y
/// upwards.
pub fn unit_curve(f: &Prim) -> Vec<Vec2> {
    let at = |x: f32| f.eval(x, 0.0, 0.0).unwrap_or(x);
    let (lo, hi) = match f {
        Prim::Sqrt => (0.0, 1.0),
        Prim::Log2 => (0.12, 2.0),
        Prim::Sin2Pi => (-0.5, 0.5),
        Prim::Exp2 => (-2.0, 1.5),
        _ => (-2.0, 2.0),
    };
    let ys: Vec<f32> = (0..=48).map(|i| at(lerp(lo, hi, i as f32 / 48.0))).collect();
    let (a, b) = ys.iter().fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(*y), b.max(*y)));
    ys.iter().enumerate().map(|(i, y)| vec2(i as f32 / 48.0, (y - a) / (b - a).max(1e-3))).collect()
}

impl Pic<'_> {
    /// Present value of an input by name.
    fn v(&self, name: &str) -> f32 {
        let i = self.def.inputs.iter().position(|d| d.name == name);
        i.map_or(0.0, |i| self.live.values.get(i).copied().unwrap_or(self.def.inputs[i].default))
    }
    fn t(&self, i: usize) -> Option<f32> {
        self.live.telemetry.get(i).copied().filter(|v| v.is_finite())
    }
    fn mid(&mut self) {
        let (r, c) = (self.r, theme::EDGE);
        self.p.hline(r.x, r.right(), r.center().y, self.p.hair(), c);
    }
    fn curve(&mut self, n: usize, base: f32, f: impl Fn(f32) -> f32) {
        let r = self.r;
        let line: Vec<Vec2> = (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                vec2(r.x + r.w * t, r.bottom() - r.h * f(t).clamp(0.0, 1.0))
            })
            .collect();
        draw_curve(self.p, &line, r.bottom() - r.h * base, self.h);
    }
    fn faint(&mut self, n: usize, f: impl Fn(f32) -> f32) {
        let r = self.r;
        let line: Vec<Vec2> = (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                vec2(r.x + r.w * t, r.bottom() - r.h * f(t).clamp(0.0, 1.0))
            })
            .collect();
        self.p.polyline(&line, (1.0, self.h.dim));
    }
    fn dot(&mut self, c: Vec2) {
        let b = self.h.bright;
        self.p.with_glow(1.4, |p| p.circle(c, 2.6, b));
    }
    fn at(&self, x: f32, y: f32) -> Vec2 {
        vec2(self.r.x + self.r.w * x.clamp(0.0, 1.0), self.r.bottom() - self.r.h * y.clamp(0.0, 1.0))
    }
    fn note(&mut self, text: &str) {
        let st = theme::small().size(theme::T_TINY).color(theme::BONE_DIM);
        let r = self.r;
        self.p.text(r.x, r.y + 8.0, text, &st);
    }

    fn sounding(&self, i: usize) -> Option<&[f32]> {
        let s = (*self.live.outs.get(i)?)?;
        let peak = s.iter().step_by(4).fold(0.0f32, |m, v| m.max(v.abs()));
        (peak > 2e-4).then_some(s)
    }

    fn scope(&mut self, i: usize) {
        match self.sounding(i) {
            Some(s) => {
                let start = trigger(s);
                let s = &s[start..(start + 1024).min(s.len())];
                let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                let k = 0.92 / peak.max(0.05);
                let s: Vec<f32> = s.iter().map(|v| v * k).collect();
                scope(self.p, self.r, &s, self.h);
            }
            None => {
                self.mid();
                let (r, c) = (self.r, self.h.dim);
                self.p.hline(r.x, r.right(), r.center().y, 1.0, c);
            }
        }
    }

    fn wave(&mut self, kind: &str) {
        if kind == "chaos" && self.live.outs.len() > 1
            && let (Some(x), Some(y)) = (self.sounding(0), self.sounding(1))
        {
            let (c, s) = (self.r.center(), self.r.h * 0.46);
            let line: Vec<Vec2> = x.iter().zip(y).skip(x.len().saturating_sub(900)).step_by(2)
                .map(|(x, y)| c + vec2(x.clamp(-1.4, 1.4) * s * 1.6, -y.clamp(-1.0, 1.0) * s))
                .collect();
            let col = self.h.base;
            self.p.with_glow(0.7, |p| p.polyline(&line, (1.2, col)));
            return;
        }
        if kind == "wavetable" && self.live.telemetry.len() > 16 {
            let s = self.live.telemetry[1..].to_vec();
            self.mid();
            let r = self.r.inset_xy(0.0, 4.0);
            scope(self.p, r, &s, self.h);
            return;
        }
        if self.sounding(0).is_some() {
            self.mid();
            return self.scope(0);
        }
        // At rest: the shape it would make.
        let (shape, width) = (self.v("shape"), self.v("width").clamp(0.05, 0.95));
        self.mid();
        let f = |t: f32| {
            let x = (t * 2.0).fract();
            let sine = (x * TAU).sin();
            let tri = 1.0 - 4.0 * ((x + 0.75).fract() - 0.5).abs();
            let saw = 1.0 - 2.0 * x;
            let pulse = if x < width { 1.0 } else { -1.0 };
            let y = match kind {
                "osc" => {
                    let w = [sine, tri, saw, pulse];
                    let i = (shape.clamp(0.0, 2.999)) as usize;
                    lerp(w[i], w[i + 1], shape.clamp(0.0, 3.0) - i as f32)
                }
                "supersaw" => (0..5).map(|i| 1.0 - 2.0 * (t * (2.0 + i as f32 * 0.12) + i as f32 * 0.17).fract()).sum::<f32>() / 3.2,
                "noise" => hash((t * 90.0) as usize) * 2.0 - 1.0,
                "pulse.train" | "click" => if x < 0.04 { 1.0 } else { 0.0 },
                "fm4" | "op" => (x * TAU + 1.6 * (x * TAU * 2.0).sin()).sin(),
                _ => sine,
            };
            0.5 + 0.42 * y
        };
        let (r, c) = (self.r, self.h.dim);
        let line: Vec<Vec2> = (0..=180).map(|i| i as f32 / 180.0).map(|t| vec2(r.x + r.w * t, r.bottom() - r.h * f(t))).collect();
        self.p.polyline(&line, (1.3, c));
    }

    fn bars(&mut self, v: &[f32], gain: f32, _what: &str) {
        let n = if v.is_empty() { 24 } else { v.len().min(64) };
        let r = self.r;
        let gap = if n > 32 { 1.0 } else { 2.0 };
        for i in 0..n {
            let x = v.get(i).copied().unwrap_or(0.0).abs();
            let y = (x * gain).sqrt().min(1.0);
            let c = r.col(i, n, gap);
            let h = (c.h * y).max(1.0);
            let b = rect(c.x, c.bottom() - h, c.w, h);
            let col = self.h.dim.mix(self.h.bright, y);
            self.p.with_glow(y * 0.7, |p| p.fill(b, 1.0, col));
        }
    }

    /// The strength of each overtone; at rest, what the settings ask for.
    fn partials(&mut self) {
        if self.live.telemetry.iter().any(|x| x.abs() > 1e-4) {
            return self.bars(self.live.telemetry, 1.4, "partials");
        }
        let v = |name: &str| self.v(name);
        let count = v("partials").clamp(1.0, 64.0);
        let (odd, even) = ((1.0 - v("odd even")).min(1.0), (1.0 + v("odd even")).min(1.0));
        let (comb, wide, slide) = (v("comb"), v("comb width").max(1.0), v("comb phase"));
        let level = |i: usize| {
            let n = i as f32 + 1.0;
            let notch = 1.0 - comb * (0.5 + 0.5 * (TAU * (i as f32 / wide + slide)).cos());
            10f32.powf(v("tilt") * n.log2() / 20.0) * if i.is_multiple_of(2) { odd } else { even } * notch * (count - i as f32).clamp(0.0, 1.0)
        };
        // In a small picture the first ones have to do.
        let n = (count.ceil() as usize).min((self.r.w / 3.0) as usize).max(1);
        let all: Vec<f32> = (0..n).map(level).collect();
        let top = all.iter().fold(1e-3f32, |m, x| m.max(*x));
        let (r, col) = (self.r, self.h.dim);
        for (i, x) in all.iter().enumerate() {
            let c = r.col(i, n, if n > 32 { 1.0 } else { 2.0 });
            let h = (c.h * 0.92 * (x / top).sqrt()).max(1.0);
            self.p.fill(rect(c.x, c.bottom() - h, c.w, h), 1.0, col);
        }
    }

    /// Ringing modes: circles that swell, low ones big.
    fn modes(&mut self, v: &[f32], _bars: bool) {
        self.bars(v, 3.0, "modes");
    }

    fn membrane(&mut self) {
        let (r, h) = (self.r, self.h);
        let c = r.center();
        let modes = self.live.telemetry.get(1..).unwrap_or(&[]).to_vec();
        let size = r.h * 0.46;
        self.p.ring(c, size, 1.2, theme::BONE_DIM);
        for (i, a) in modes.iter().take(6).enumerate() {
            let k = (a.abs() * 3.0).sqrt().min(1.0);
            let q = size * (i as f32 + 0.6) / 6.6;
            self.p.with_glow(k, |p| p.ring(c, q, 1.0 + k * 1.5, h.dim.mix(h.bright, k).alpha(0.35 + 0.65 * k)));
        }
        let hit = c + vec2(self.v("position") * size, 0.0);
        self.dot(hit);
    }

    fn string(&mut self) {
        let r = self.r;
        let posts = theme::BONE_DIM;
        self.p.vline(r.x + 2.0, r.y + 6.0, r.bottom() - 6.0, 1.5, posts);
        self.p.vline(r.right() - 2.0, r.y + 6.0, r.bottom() - 6.0, 1.5, posts);
        let t = self.live.telemetry;
        let wave: Vec<f32> = if t.len() > 8 { t.to_vec() } else { self.sounding(0).map_or(vec![], |s| s[s.len().saturating_sub(400)..].to_vec()) };
        let (mid, k) = (r.center().y, r.h * 0.42);
        let line: Vec<Vec2> = if wave.len() < 2 {
            vec![vec2(r.x + 2.0, mid), vec2(r.right() - 2.0, mid)]
        } else {
            let peak = wave.iter().fold(0.15f32, |m, v| m.max(v.abs()));
            wave.iter()
                .enumerate()
                .map(|(i, v)| {
                    let t = i as f32 / (wave.len() - 1) as f32;
                    vec2(lerp(r.x + 2.0, r.right() - 2.0, t), mid - v / peak * k * (t * PI).sin().max(0.0).sqrt())
                })
                .collect()
        };
        let col = self.h.base;
        self.p.with_glow(0.7, |p| p.polyline(&line, (1.5, col)));
        let x = self.v("position");
        let hand = vec2(lerp(r.x, r.right(), x.clamp(0.02, 0.98)), mid);
        self.p.line(hand + vec2(-4.0, -9.0), hand + vec2(0.0, -2.0), (1.4, theme::BONE));
        self.p.line(hand + vec2(4.0, -9.0), hand + vec2(0.0, -2.0), (1.4, theme::BONE));
    }

    fn pipe(&mut self, kind: &str) {
        let r = self.r;
        if kind != "epiano" {
            let flare = if kind == "reed" { self.v("bore") * r.h * 0.4 } else { 0.0 };
            let (t, b) = (r.y + r.h * 0.3, r.bottom() - r.h * 0.3);
            let c = theme::BONE_DIM;
            self.p.line(vec2(r.x + 10.0, t), vec2(r.right(), t - flare), (1.2, c));
            self.p.line(vec2(r.x + 10.0, b), vec2(r.right(), b + flare), (1.2, c));
        } else {
            let c = vec2(r.right() - 14.0, r.center().y);
            self.p.stroke(Rect::from_center(c, 18.0, 26.0), 3.0, 1.2, theme::BONE_DIM);
        }
        self.scope(0);
    }

    fn lfo(&mut self) {
        let shape = self.v("shape");
        let phase = self.t(0).unwrap_or(0.0);
        self.mid();
        // 0 sine, 1 triangle, 2 saw up, 3 saw down, 4 square, 5 steps, 6 drift
        let one = |i: usize, x: f32| match i {
            0 => (x * TAU).sin(),
            1 => 1.0 - 4.0 * ((x + 0.75).fract() - 0.5).abs(),
            2 => 2.0 * x - 1.0,
            3 => 1.0 - 2.0 * x,
            4 => if x < 0.5 { 1.0 } else { -1.0 },
            5 => hash((x * 8.0) as usize + 3) * 2.0 - 1.0,
            _ => (x * TAU).sin() * 0.6 + (x * TAU * 3.0 + 1.0).sin() * 0.35,
        };
        let i = shape.clamp(0.0, 5.999) as usize;
        let f = |x: f32| lerp(one(i, x), one(i + 1, x), shape - i as f32);
        self.curve(120, 0.5, |t| 0.5 + 0.42 * f(t));
        let y = self.t(1).unwrap_or(f(phase));
        let at = self.at(phase, 0.5 + 0.42 * y);
        self.p.vline(at.x, self.r.y, self.r.bottom(), 1.0, self.h.dim);
        self.dot(at);
    }

    fn env(&mut self, parts: [f32; 4], sustain: f32, curve: f32, level: f32, stage: usize) {
        // Times share the width by their square roots, so short ones show.
        let w: Vec<f32> = parts.iter().map(|t| 0.12 + t.max(0.0).sqrt()).collect();
        let sum: f32 = w.iter().sum();
        let mut x = [0.0f32; 5];
        for i in 0..4 {
            x[i + 1] = x[i] + w[i] / sum;
        }
        let bend = |t: f32| lerp(t, 1.0 - (1.0 - t).powi(3), curve);
        let f = |t: f32| {
            let seg = |i: usize| ((t - x[i]) / (x[i + 1] - x[i]).max(1e-4)).clamp(0.0, 1.0);
            if t < x[1] {
                bend(seg(0)) * 0.94
            } else if t < x[2] {
                lerp(1.0, sustain, bend(seg(1))) * 0.94
            } else if t < x[3] {
                sustain * 0.94
            } else {
                sustain * (1.0 - bend(seg(3))) * 0.94
            }
        };
        self.curve(120, 0.0, f);
        for v in &x[1..4] {
            let q = self.at(*v, f(*v));
            self.p.disc(q, 2.2, theme::FILM, 1.0, self.h.base);
        }
        if level > 0.001 {
            let y = level.clamp(0.0, 1.0) * 0.94;
            // Where on the curve the envelope is now.
            let (lo, hi) = match stage {
                1 => (x[0], x[1]),
                2 => (x[1], x[2]),
                _ => (x[3], x[4]),
            };
            let near = |t: &f32| ((f(*t) - y).abs() * 1000.0) as i32;
            let t = (0..=40).map(|i| lerp(lo, hi, i as f32 / 40.0)).min_by_key(near).unwrap_or(lo);
            let t = if stage == 2 && (y - sustain * 0.94).abs() < 0.02 { x[2] + (x[3] - x[2]) * 0.5 } else { t };
            let q = self.at(t, y);
            self.dot(q);
        }
    }

    fn adsr(&mut self) {
        let (a, d, s, r) = (self.v("attack"), self.v("decay"), self.v("sustain"), self.v("release"));
        let hold = (a + d + r) * 0.25;
        let (level, stage) = (self.t(0).unwrap_or(0.0), self.t(1).unwrap_or(0.0) as usize);
        self.env([a, d, hold, r], s.clamp(0.0, 1.0), self.v("curve"), level, stage);
    }

    fn ahd(&mut self) {
        let (a, h, d) = (self.v("attack"), self.v("hold"), self.v("decay"));
        let level = self.t(0).unwrap_or(0.0);
        let stage = [0, 1, 2, 3][(self.t(1).unwrap_or(0.0) as usize).min(3)];
        self.env([a, h * 0.5, h * 0.5, d], 1.0, self.v("curve"), level, stage);
    }

    fn points(&mut self, pts: &[[f32; 2]]) {
        let end = pts.last().map_or(1.0, |p| p[0]).max(1e-3);
        let top = pts.iter().fold(1.0f32, |m, p| m.max(p[1]));
        let line: Vec<Vec2> = pts.iter().map(|p| self.at(p[0] / end, p[1] / top * 0.94)).collect();
        if line.len() > 1 {
            draw_curve(self.p, &line, self.r.bottom(), self.h);
        }
        for q in &line {
            self.p.disc(*q, 2.2, theme::FILM, 1.0, self.h.base);
        }
        if let (Some(level), Some(t)) = (self.t(0), self.t(1)) && level > 0.001 {
            let q = self.at(t / end, level / top * 0.94);
            self.dot(q);
        }
    }

    fn steps(&mut self, pts: &[[f32; 2]]) {
        let n = pts.len().clamp(1, 64);
        let now = self.t(0).unwrap_or(-1.0);
        let top = pts.iter().fold(0.01f32, |m, p| m.max(p[0].abs()));
        let signed = pts.iter().any(|p| p[0] < 0.0);
        for (i, q) in pts.iter().enumerate().take(n) {
            let c = self.r.col(i, n, if n > 24 { 1.0 } else { 3.0 });
            let on = i as f32 == now;
            let y = q[0] / top;
            let b = if signed {
                let m = c.center().y;
                Rect::from_points(vec2(c.x, m), vec2(c.right(), m - y * c.h * 0.5 - 0.5))
            } else {
                let h = (c.h * y.max(0.02)).max(2.0);
                rect(c.x, c.bottom() - h, c.w, h)
            };
            let rest = q[1] <= 0.0;
            let col = if on { self.h.bright } else if rest { self.h.dim.alpha(0.35) } else { self.h.base.alpha(0.75) };
            self.p.with_glow(if on { 1.0 } else { 0.15 }, |p| p.fill(b, 1.0, col));
        }
        if pts.is_empty() {
            self.note("no steps yet");
        }
    }

    /// Keys with the chosen one lit.
    fn keys(&mut self, r: Rect, lit: &[(f32, f32)]) {
        const BLACK: [bool; 12] = [false, true, false, true, false, false, true, false, true, false, true, false];
        for (i, black) in BLACK.into_iter().enumerate() {
            let c = r.col(i, 12, 1.5);
            let k = lit.iter().filter(|l| l.0.round().rem_euclid(12.0) as usize == i).fold(0.0f32, |m, l| m.max(l.1));
            let c = if black { rect(c.x, c.y, c.w, c.h * 0.6) } else { c };
            let base = if black { theme::PLATE_HI } else { theme::EDGE };
            let col = base.mix(self.h.base, k);
            self.p.with_glow(k, |p| p.fill(c, 1.5, col));
        }
    }

    fn quantize(&mut self) {
        let note = self.t(0).unwrap_or(-1.0);
        let r = self.r.centered(self.r.w, self.r.h * 0.62);
        self.keys(r, &if note >= 0.0 { vec![(note, 1.0)] } else { vec![] });
    }

    fn slow(&mut self) {
        let hist = self.live.history;
        if hist.len() < 2 {
            return self.scope(0);
        }
        let (lo, hi) = hist.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        let (lo, hi) = (lo.min(0.0), hi.max(lo + 1e-3));
        let n = hist.len() - 1;
        self.curve(n.min(160), 0.0, |t| 0.05 + 0.88 * (hist[(t * n as f32) as usize] - lo) / (hi - lo));
        let q = self.at(1.0, 0.05 + 0.88 * (hist[n] - lo) / (hi - lo));
        self.dot(q);
    }

    /// Decade lines behind a frequency response.
    fn decades(&mut self) {
        let r = self.r;
        for hz in [100.0f32, 1000.0, 10_000.0] {
            let x = r.x + r.w * (hz / LOW).ln() / (HIGH / LOW).ln();
            self.p.vline(x, r.y, r.bottom(), self.p.hair(), theme::EDGE);
        }
    }

    fn filter(&mut self, kind: &str) {
        self.decades();
        let hz = |t: f32| LOW * (HIGH / LOW).powf(t);
        let pos = |f: f32| ((f / LOW).ln() / (HIGH / LOW).ln()).clamp(0.0, 1.0);
        // 0 dB sits at 0.6 of the height, 36 dB to the bottom.
        let y = |d: f32| 0.6 + d / 60.0;
        let (cut, res) = (self.v("cutoff").max(1.0), self.v("resonance").clamp(0.0, 0.995));
        match kind {
            "svf" => {
                let q = 0.55 / (1.0 - res).max(0.02);
                let h = move |f: f32, n: i32| {
                    let w = f / cut;
                    let d = mag((1.0 - w * w, w / q));
                    db([1.0, w / q, w * w][n as usize] / d.max(1e-4))
                };
                self.faint(90, |t| y(h(hz(t), 1)));
                self.faint(90, |t| y(h(hz(t), 2)));
                self.curve(120, 0.0, |t| y(h(hz(t), 0)));
            }
            "ladder" | "acid" => {
                let k = 4.0 * res * 0.98;
                self.curve(120, 0.0, |t| {
                    let w = hz(t) / cut;
                    let a = (1.0, w);
                    let a2 = mul(a, a);
                    let a4 = if kind == "acid" { mul(a2, a) } else { mul(a2, a2) };
                    y(db((1.0 + k * 0.5) / mag((a4.0 + k, a4.1)).max(1e-4)))
                });
            }
            "comb" => {
                let (f0, fb, ff) = (self.v("freq").max(1.0), self.v("feedback").clamp(-0.98, 0.98), self.v("feedforward"));
                self.curve(200, 0.0, |t| {
                    let a = -TAU * hz(t) / f0;
                    let e = (a.cos(), a.sin());
                    let h = mag((1.0 + ff * e.0, ff * e.1)) / mag((1.0 - fb * e.0, -fb * e.1)).max(0.02);
                    y(db(h * (1.0 - fb.abs()).sqrt()))
                });
            }
            "formant" => {
                const F: [[f32; 3]; 5] =
                    [[800.0, 1200.0, 2800.0], [480.0, 1900.0, 2600.0], [300.0, 2300.0, 3000.0], [480.0, 850.0, 2600.0], [330.0, 750.0, 2500.0]];
                let v = self.v("vowel").clamp(0.0, 3.999);
                let (i, k) = (v as usize, v.fract());
                let q = 3.0 + 9.0 * self.v("focus");
                let size = self.v("size").max(0.1);
                self.curve(140, 0.0, |t| {
                    let h: f32 = (0..3)
                        .map(|j| {
                            let f = lerp(F[i][j], F[i + 1][j], k) / size;
                            let w = hz(t) / f;
                            (w / q) / mag((1.0 - w * w, w / q)).max(1e-4) / (1.0 + j as f32 * 0.7)
                        })
                        .sum();
                    y(db(h) + 6.0)
                });
                let names = ["a", "e", "i", "o", "u"];
                self.note(names[(v.round() as usize).min(4)]);
            }
            "eqband" => {
                let (f0, g, q) = (self.v("freq"), self.v("gain"), self.v("q").max(0.05));
                self.curve(120, 0.5, |t| {
                    let w = hz(t) / f0.max(1.0);
                    0.5 + g / 52.0 / (1.0 + ((w - 1.0 / w) * q).powi(2))
                });
            }
            "tilt" => {
                let (g, f0) = (self.v("tilt"), self.v("pivot").max(1.0));
                self.curve(80, 0.5, |t| 0.5 + g / 26.0 * (((hz(t) / f0).log2() * 0.7).tanh()));
            }
            "crossover" => {
                let (a, b) = (self.v("low split").max(1.0), self.v("high split").max(1.0));
                let lp = |f: f32, c: f32| 1.0 / (1.0 + (f / c).powi(4));
                self.faint(100, |t| 0.75 + db(lp(hz(t), a)) / 40.0);
                self.curve(100, 0.0, |t| 0.75 + db((1.0 - lp(hz(t), a)) * lp(hz(t), b)) / 40.0);
                self.faint(100, |t| 0.75 + db(1.0 - lp(hz(t), b)) / 40.0);
            }
            "dcblock" => {
                let f0 = (self.v("freq") * 4.0).max(1.0);
                self.curve(80, 0.0, |t| {
                    let w = hz(t) / f0;
                    y(db(w / (1.0 + w * w).sqrt()))
                });
            }
            _ => {
                // All-pass: its phase.
                let f0 = self.v("freq").max(1.0);
                self.curve(80, 0.5, |t| 0.95 - 0.9 * (hz(t) / f0).atan() / (PI * 0.5));
                self.note("phase");
            }
        }
        let f0 = ["cutoff", "freq", "pivot"].iter().map(|n| self.v(n)).find(|v| *v > 0.0);
        if let Some(f) = f0 {
            let x = self.r.x + self.r.w * pos(f);
            self.p.vline(x, self.r.bottom() - 5.0, self.r.bottom(), 1.5, theme::BONE);
        }
    }

    fn eq(&mut self) {
        self.decades();
        self.mid();
        let t = self.live.telemetry;
        if t.len() < 48 {
            return self.curve(4, 0.5, |_| 0.5);
        }
        let line: Vec<Vec2> = (0..48)
            .map(|i| self.at((eq_curve_hz(i) / LOW).ln() / (HIGH / LOW).ln(), 0.5 + t[i].clamp(-24.0, 24.0) / 50.0))
            .collect();
        let mid = self.r.center().y;
        draw_curve(self.p, &line, mid, self.h);
        for i in 1..=4 {
            let (f, g) = (self.v(&format!("freq {i}")), self.v(&format!("gain {i}")));
            let q = self.at((f.max(LOW) / LOW).ln() / (HIGH / LOW).ln(), 0.5 + g / 50.0);
            self.p.disc(q, 3.0, theme::FILM, 1.2, theme::BONE);
        }
    }

    /// Level in against level out, with the present level and reduction.
    fn dynamics(&mut self, kind: &str) {
        let r = self.r;
        let side = r.h.min(r.w * 0.62);
        let sq = rect(r.x, r.bottom() - side, side, side);
        let floor = -60.0f32;
        let to = |d: f32| ((d - floor) / -floor).clamp(0.0, 1.0);
        let (thr, ratio, knee) = (self.v("threshold"), self.v("ratio").max(1.0), self.v("knee").max(0.1));
        let (ceil, gain, drive) = (self.v("ceiling"), self.v("gain"), self.v("drive"));
        let (range, makeup) = (self.v("range"), self.v("makeup"));
        let f = |d: f32| match kind {
            "limiter" => (d + gain).min(ceil),
            "clipper" => (d + drive).min(ceil),
            "gate" if d < thr => d - ((thr - d) * (ratio - 1.0)).min(range),
            "gate" | "transient" => d,
            _ => {
                let over = d - thr;
                let k = if kind == "glue" { 8.0 } else { knee };
                let over = if over < -k * 0.5 { 0.0 } else if over > k * 0.5 { over } else { (over + k * 0.5).powi(2) / (2.0 * k) };
                d - over * (1.0 - 1.0 / ratio) + makeup
            }
        };
        self.p.fill(sq, 0.0, theme::BONE.alpha(0.02));
        self.p.line(vec2(sq.x, sq.bottom()), vec2(sq.right(), sq.y), (self.p.hair(), theme::BONE_FAINT));
        let line: Vec<Vec2> = (0..=60)
            .map(|i| {
                let x = i as f32 / 60.0;
                vec2(sq.x + sq.w * x, sq.bottom() - sq.h * to(f(floor * (1.0 - x))))
            })
            .collect();
        draw_curve(self.p, &line, sq.bottom(), self.h);
        let (gr, input, output) = (self.t(0).unwrap_or(0.0), self.t(1).unwrap_or(-90.0), self.t(2).unwrap_or(-90.0));
        if input > floor {
            let q = vec2(sq.x + sq.w * to(input), sq.bottom() - sq.h * to(f(input)));
            self.dot(q);
        }
        // Meters: in, out, and the reduction hanging from the top.
        if r.h < 50.0 {
            return;
        }
        let m = rect(sq.right() + 12.0, r.y, r.right() - sq.right() - 12.0, r.h - 11.0);
        let st = theme::small().size(9.0).color(theme::BONE_DIM);
        for (i, (name, v)) in [("in", to(input)), ("gr", (gr.abs() / 24.0).min(1.0)), ("out", to(output))].into_iter().enumerate() {
            let c = m.col(i, 3, 5.0);
            self.p.fill(c, 1.0, theme::BONE.alpha(0.05));
            let h = c.h * v;
            let b = if i == 1 { rect(c.x, c.y, c.w, h) } else { rect(c.x, c.bottom() - h, c.w, h) };
            let col = if i == 1 { theme::BONE } else { self.h.base };
            self.p.with_glow(if i == 1 { 0.0 } else { v * 0.5 }, |p| p.fill(b, 1.0, col));
            let label = rect(c.x - 6.0, r.bottom() - 11.0, c.w + 12.0, 11.0);
            self.p.text_in(label, innards_ui::Align::Center, name, &st);
        }
    }

    fn shaper(&mut self) {
        let g = 10f32.powf(self.v("drive") / 20.0).max(1.0);
        let (kind, bias) = (self.v("curve"), self.v("bias"));
        let one = |i: usize, x: f32| match i {
            0 => x.tanh(),
            1 => x / (1.0 + x.abs()),
            2 => x.clamp(-1.0, 1.0),
            3 => (x * PI * 0.5).sin(),
            _ => if x > 0.0 { x.tanh() } else { (x * 0.5).tanh() },
        };
        let i = kind.clamp(0.0, 3.999) as usize;
        self.mid();
        let c = self.r.center().x;
        self.p.vline(c, self.r.y, self.r.bottom(), self.p.hair(), theme::EDGE);
        self.curve(140, 0.5, |t| {
            let x = (t * 2.0 - 1.0) * g.min(24.0) * 0.6 + bias;
            0.5 + 0.44 * lerp(one(i, x), one(i + 1, x), kind - i as f32)
        });
        if let Some(level) = self.t(1) {
            let a = 10f32.powf(level / 20.0).min(1.0) * 0.5;
            let r = self.r;
            let band = rect(r.x + r.w * (0.5 - a), r.bottom() - 3.0, r.w * a * 2.0, 3.0);
            let col = self.h.base;
            self.p.with_glow(0.6, |p| p.fill(band, 1.5, col));
        }
    }

    fn multiband(&mut self) {
        let r = self.r;
        for i in 0..3 {
            let c = r.col(i, 3, 8.0);
            let (g, level) = (self.t(i).unwrap_or(0.0), self.t(i + 3).unwrap_or(-90.0));
            self.p.fill(c, 2.0, theme::BONE.alpha(0.03));
            let y = ((level + 60.0) / 60.0).clamp(0.0, 1.0);
            let b = rect(c.x, c.bottom() - c.h * y, c.w, c.h * y);
            let col = self.h.dim.alpha(0.6);
            self.p.fill(b, 2.0, col);
            let m = c.center().y - (g / 24.0).clamp(-1.0, 1.0) * c.h * 0.48;
            let col = self.h.bright;
            self.p.with_glow(0.9, |p| p.hline(c.x + 2.0, c.right() - 2.0, m, 2.0, col));
        }
        self.mid();
    }

    fn duck(&mut self) {
        let (depth, len, curve) = (self.v("depth"), self.v("length").max(0.01), self.v("curve"));
        let f = |t: f32| 1.0 - depth * (1.0 - (t / len).min(1.0).powf(2f32.powf(-curve * 1.5)));
        self.curve(100, 0.0, |t| f(t) * 0.94);
        if let (Some(g), Some(x)) = (self.t(0), self.t(1)) {
            let q = self.at(x, g * 0.94);
            self.dot(q);
        }
    }

    /// Echoes as stems: (seconds, level, pan −1..1).
    fn taps(&mut self, taps: &[(f32, f32, f32)], light: f32) {
        let r = self.r;
        self.mid();
        let end = taps.iter().fold(0.05f32, |m, t| m.max(t.0)) * 1.12;
        let c = theme::BONE;
        self.p.vline(r.x + 1.0, r.y + 4.0, r.bottom() - 4.0, 2.0, c);
        for &(t, level, pan) in taps {
            let x = r.x + r.w * t / end;
            let h = r.h * 0.46 * level.clamp(0.0, 1.0).sqrt();
            let m = r.center().y;
            let (up, down) = (h * (1.0 - pan.max(0.0)), h * (1.0 + pan.min(0.0)));
            let col = self.h.dim.mix(self.h.bright, (level * light).clamp(0.0, 1.0));
            self.p.with_glow(level * light, |p| p.vline(x, m - up, m + down, 2.0, col));
        }
    }

    fn echo(&mut self) {
        let (l, r) = (self.t(0).unwrap_or(self.v("time l")), self.t(1).unwrap_or(self.v("time r")));
        let (fb, cross) = (self.v("feedback").clamp(0.0, 0.98), self.v("cross"));
        let end = (l.max(r) * 6.0).min(8.0);
        let mut taps = Vec::new();
        for (time, side) in [(l, -1.0f32), (r, 1.0)] {
            for i in 1..24 {
                let t = time.max(0.002) * i as f32;
                let level = fb.powi(i - 1);
                if t > end || level < 0.02 {
                    break;
                }
                let side = if i % 2 == 0 { lerp(side, -side, cross) } else { side };
                taps.push((t, level, side * 0.9));
            }
        }
        let wet = self.t(3).unwrap_or(0.0).max(self.t(4).unwrap_or(0.0));
        self.taps(&taps, 0.35 + wet.sqrt().min(1.0));
    }

    fn multitap(&mut self) {
        let taps: Vec<(f32, f32, f32)> = self.live.telemetry.as_chunks::<3>().0.iter()
            .map(|t| (t[0], t[1].max(t[2]), (t[2] - t[1]) / (t[1] + t[2]).max(1e-3)))
            .filter(|t| t.0 > 0.0 && t.1 > 0.001)
            .collect();
        self.taps(&taps, 1.0);
    }

    /// Modulated delays: each voice a dot that wanders on its line.
    fn lines(&mut self) {
        let t: Vec<f32> = self.live.telemetry.iter().copied().filter(|v| *v > 0.0).take(8).collect();
        let n = t.len().max(3);
        let top = t.iter().fold(self.v("delay") * 1.6, |m, v| m.max(v * 1.15)).max(1.0);
        for i in 0..n {
            let row = self.r.row(i, n, 0.0);
            let y = row.center().y;
            self.p.hline(row.x, row.right(), y, self.p.hair().max(0.6), theme::EDGE);
            if let Some(ms) = t.get(i) {
                let x = row.x + row.w * ms / top;
                let col = self.h.dim;
                self.p.hline(row.x, x, y, 1.2, col);
                self.dot(vec2(x, y));
            }
        }
    }

    fn phaser(&mut self) {
        self.decades();
        let stages = self.t(2).unwrap_or(self.v("stages")).round().clamp(2.0, 12.0);
        let fb = self.v("feedback").abs();
        for (i, name) in [self.t(1), self.t(0)].into_iter().enumerate() {
            let f0 = name.unwrap_or(self.v("centre")).max(20.0);
            let f = |t: f32| {
                let w = LOW * (HIGH / LOW).powf(t) / f0;
                let phase = -2.0 * stages * w.atan();
                let h = mag((1.0 + phase.cos(), phase.sin())) * 0.5;
                0.9 + db(h.max(0.03)) / 34.0 + 0.08 * fb * h
            };
            if i == 0 { self.faint(160, f) } else { self.curve(200, 0.0, f) }
        }
    }

    fn rotary(&mut self) {
        let r = self.r;
        let c = [vec2(r.x + r.w * 0.3, r.center().y), vec2(r.x + r.w * 0.74, r.center().y)];
        let size = r.h * 0.42;
        for (i, (c, q)) in c.into_iter().zip([size, size * 0.8]).enumerate() {
            let a = self.t(i).unwrap_or(0.1) * TAU;
            self.p.ring(c, q, 1.0, theme::BONE_FAINT);
            let (h, tip) = (self.h, c + Vec2::polar(a, q));
            for k in 1..14 {
                let b = a - k as f32 * 0.09 * (1.0 + self.t(i + 2).unwrap_or(0.0) * 0.2);
                let (p0, p1) = (c + Vec2::polar(b, q), c + Vec2::polar(b + 0.09, q));
                self.p.line(p0, p1, (2.0, h.base.alpha(0.6 * (1.0 - k as f32 / 14.0))));
            }
            self.p.line(c - Vec2::polar(a, q * 0.7), tip, (2.0, h.base));
            self.dot(tip);
        }
    }

    fn tremolo(&mut self) {
        let (depth, shape) = (self.v("depth"), self.v("shape"));
        self.curve(140, 0.0, |t| {
            let s = (t * TAU * 2.0).sin();
            let s = lerp(s, (s * 6.0).tanh(), shape);
            0.94 * (1.0 - depth * (0.5 - 0.5 * s))
        });
        for i in 0..2 {
            let g = self.t(i).unwrap_or(1.0);
            let q = self.at(0.25 + 0.5 * i as f32, 0.94 * g);
            self.dot(q);
        }
    }

    fn reels(&mut self, kind: &str) {
        let r = self.r;
        let size = (r.h * 0.42).min(r.w * 0.2);
        let speed = match kind {
            "tape" => self.v("speed") / 15.0,
            "tapestop" => self.t(0).unwrap_or(1.0),
            _ => self.t(1).unwrap_or(0.0),
        };
        let turn = match kind {
            "tapedeck" => self.t(0).unwrap_or(0.0) * 12.0,
            _ => self.live.time * speed * 0.35,
        };
        let y = r.y + size + 3.0;
        let c = [vec2(r.x + r.w * 0.26, y), vec2(r.x + r.w * 0.74, y)];
        let h = self.h;
        let low = r.bottom() - 4.0;
        let wow = if kind == "tape" { self.t(0).unwrap_or(0.0).clamp(-3.0, 3.0) } else { 0.0 };
        let head = vec2(r.center().x + wow, low);
        let line = [c[0] + vec2(-size, 0.0), vec2(c[0].x - size * 0.4, low), head, vec2(c[1].x + size * 0.4, low), c[1] + vec2(size, 0.0)];
        self.p.with_glow(0.4, |p| p.polyline(&line, (1.2, h.base)));
        for (i, c) in c.into_iter().enumerate() {
            let wound = size * if i == 0 { 0.92 } else { 0.72 };
            self.p.disc(c, size, theme::PLATE_HI, 1.0, theme::BONE_DIM);
            self.p.disc(c, wound, h.ink, 1.0, h.dim);
            for k in 0..3 {
                let a = (turn + k as f32 / 3.0) * TAU;
                self.p.line(c + Vec2::polar(a, size * 0.18), c + Vec2::polar(a, size * 0.5), (3.0, theme::BONE_DIM));
            }
            self.p.disc(c, size * 0.16, theme::FILM, 1.0, theme::BONE_DIM);
        }
        self.p.fill(Rect::from_center(head, 10.0, 6.0), 1.0, theme::BONE);
    }

    fn vinyl(&mut self) {
        let r = self.r;
        let (c, size) = (r.center(), r.h * 0.48);
        let h = self.h;
        self.p.disc(c, size, theme::FILM, 1.0, theme::BONE_DIM);
        for i in 0..7 {
            self.p.ring(c, size * (0.4 + 0.08 * i as f32), 0.7, theme::EDGE);
        }
        self.p.disc(c, size * 0.3, h.ink, 1.0, h.base);
        let a = self.t(0).unwrap_or(0.0) * TAU;
        self.p.line(c + Vec2::polar(a, size * 0.12), c + Vec2::polar(a, size * 0.28), (1.5, h.base));
        self.p.circle(c, 1.6, theme::BONE);
        for i in 0..(self.v("crackle") * 26.0) as usize {
            let q = c + Vec2::polar(a + hash(i) * TAU, size * (0.4 + 0.55 * hash(i + 70)));
            self.p.circle(q, 0.9, theme::BONE.alpha(0.7));
        }
        let arm = vec2(r.right() - 10.0, r.y + 6.0);
        let tip = c + Vec2::polar(-0.5, size * 0.75);
        self.p.polyline(&[arm, vec2(arm.x - 4.0, arm.y + r.h * 0.35), tip], (1.8, theme::BONE_DIM));
        self.dot(tip);
    }

    fn lofi(&mut self) {
        let steps = (2f32.powf(self.v("bits").clamp(1.5, 6.0)) * 0.5).max(1.0);
        let n = (6.0 + 60.0 * (self.v("rate") / 48_000.0).sqrt()).round();
        self.mid();
        self.faint(100, |t| 0.5 + 0.44 * (t * TAU).sin());
        self.curve(400, 0.5, |t| {
            let held = (t * n).floor() / n;
            0.5 + 0.44 * ((held * TAU).sin() * steps).round() / steps
        });
    }

    fn loops(&mut self, kind: &str) {
        let r = self.r;
        let (c, size) = (r.center(), r.h * 0.42);
        let (on, pos) = match kind {
            "looper" => (self.t(0).unwrap_or(0.0) > 0.5, self.t(1).unwrap_or(0.0)),
            _ => (self.t(0).unwrap_or(0.0) > 0.5, self.t(1).unwrap_or(0.0)),
        };
        self.p.ring(c, size, 1.5, theme::BONE_FAINT);
        let h = self.h;
        let start = -PI * 0.5;
        if on {
            self.p.with_glow(0.8, |p| p.arc(c, size, start, start + TAU * pos.max(0.001), (3.0, h.base)));
        }
        let q = c + Vec2::polar(start + TAU * pos, size);
        self.p.circle(q, 3.0, if on { h.bright } else { theme::BONE_DIM });
        let label = match kind {
            "looper" => ["empty", "recording", "playing", "layering"][(self.t(0).unwrap_or(0.0) as usize).min(3)].to_string(),
            _ if on => format!("repeat {:.0}", self.t(2).unwrap_or(0.0)),
            _ => "passing".into(),
        };
        let st = theme::small().color(if on { theme::BONE } else { theme::BONE_DIM });
        self.p.text_in(Rect::from_center(c, size * 2.0, 20.0), innards_ui::Align::Center, &label, &st);
    }

    /// A decaying tail made of thinning reflections.
    fn space(&mut self, kind: &str) {
        let r = self.r;
        let gated = kind == "nonlin";
        let decay = if gated { self.v("length") } else { self.v("decay") };
        let span = (decay * 0.9 + self.v("predelay")).max(0.05);
        let start = self.v("predelay") / span;
        let damp = self.v("damping");
        let shape = self.v("shape");
        let tank = match kind {
            "shimmer" => self.t(1),
            "nonlin" => Some(0.3),
            _ => self.t(3),
        };
        let lit = tank.unwrap_or(0.0).max(0.0).sqrt().min(1.0);
        let n = 90;
        let m = r.center().y;
        self.p.vline(r.x + 1.0, r.y + 2.0, r.bottom() - 2.0, 2.0, theme::BONE);
        for i in 0..n {
            let t = i as f32 / n as f32;
            if t < start {
                continue;
            }
            let u = (t - start) / (1.0 - start).max(0.01);
            let env = if gated {
                let i = (u * 15.99) as usize;
                self.t(i).unwrap_or((1.0 + shape * (u - 0.5)).clamp(0.0, 1.0))
            } else {
                (-4.2 * u).exp()
            };
            let rough = 0.45 + 0.55 * hash(i * 3 + 1);
            let y = r.h * 0.48 * env.sqrt() * rough;
            let x = r.x + 5.0 + (r.w - 6.0) * t;
            let bright = (1.0 - u * (0.4 + damp)).clamp(0.12, 1.0) * (0.4 + 0.6 * lit);
            let col = self.h.dim.mix(self.h.bright, bright * env.sqrt());
            self.p.with_glow(bright * env * lit, |p| p.vline(x, m - y, m + y, 1.4, col));
        }
        if kind == "shimmer" {
            // The shifted copies climb.
            for i in 0..5 {
                let a = self.at(0.12 + i as f32 * 0.17, 0.45 + i as f32 * 0.1);
                let b = self.at(0.24 + i as f32 * 0.17, 0.55 + i as f32 * 0.1);
                let col = self.h.bright.alpha(0.7 * self.v("shimmer") * (1.0 - i as f32 * 0.15));
                self.p.with_glow(0.6, |p| p.line(a, b, (1.4, col)));
            }
        }
        self.note(&format!("{decay:.1} s"));
    }

    /// Reflections as they arrive around the listener.
    fn room(&mut self) {
        let r = self.r;
        let k = (0.45 + self.v("size") / 20.0 * 0.55).min(1.0);
        let b = r.centered(r.w * k, r.h * k);
        self.p.stroke(b, 2.0, 1.5, theme::BONE_DIM);
        let ear = b.at(0.5, 0.72);
        let src = b.at(0.5, 0.72 - 0.55 * self.v("distance").max(0.1));
        let refl: Vec<[f32; 3]> = self.live.telemetry.as_chunks::<3>().0.to_vec();
        for (i, t) in refl.iter().enumerate().take(12) {
            let edge = match i % 4 {
                0 => b.at(0.5 + t[2] * 0.5, 0.0),
                1 => b.at(0.0, 0.2 + 0.6 * hash(i)),
                2 => b.at(1.0, 0.2 + 0.6 * hash(i + 9)),
                _ => b.at(0.5 + t[2] * 0.5, 1.0),
            };
            let col = self.h.base.alpha((t[1].abs() * 1.6).clamp(0.12, 0.9));
            self.p.with_glow(t[1].abs(), |p| p.polyline(&[src, edge, ear], (1.0, col)));
        }
        self.p.disc(ear, 4.0, theme::FILM, 1.5, theme::BONE);
        self.dot(src);
        self.note(&format!("{:.0} m", self.v("size")));
    }

    fn springs(&mut self) {
        let n = 3;
        for i in 0..n {
            let row = self.r.row(i, n, 6.0);
            let level = (self.t(i).unwrap_or(0.0).abs() * 4.0).sqrt().min(1.0);
            let coils = 18.0 + 6.0 * i as f32 + 10.0 * self.v("tension");
            let push = (self.live.time * 9.0 + i as f32).sin() * level * 0.02;
            let line: Vec<Vec2> = (0..=260)
                .map(|k| {
                    let t = k as f32 / 260.0;
                    let a = t * coils * TAU;
                    let x = t + push * (t * TAU * 1.5).sin() + 0.008 * a.cos();
                    vec2(row.x + row.w * x, row.center().y + a.sin() * row.h * 0.36)
                })
                .collect();
            let col = self.h.dim.mix(self.h.bright, level);
            self.p.with_glow(level, |p| p.polyline(&line, (1.1, col)));
        }
    }

    fn envelope(&mut self, v: &[f32]) {
        if v.len() < 2 {
            return self.space("hall");
        }
        let n = v.len() - 1;
        let v = v.to_vec();
        let m = self.r.center().y;
        let f = |t: f32| {
            let x = t * n as f32;
            let i = (x as usize).min(n - 1);
            lerp(v[i], v[i + 1], x - i as f32).clamp(0.0, 1.0)
        };
        let r = self.r;
        for i in 0..110 {
            let t = i as f32 / 110.0;
            let y = f(t) * r.h * 0.48 * (0.5 + 0.5 * hash(i));
            let col = self.h.dim.mix(self.h.bright, f(t) * 0.8);
            self.p.with_glow(f(t) * 0.4, |p| p.vline(r.x + r.w * t, m - y, m + y, 1.3, col));
        }
    }

    fn grains(&mut self, stride: usize) {
        let t = self.live.telemetry;
        let r = self.r;
        self.mid();
        let body = if stride == 4 { t.get(1..).unwrap_or(&[]) } else { t };
        if stride == 4 && let Some(head) = self.t(0) {
            let x = r.x + r.w * head.clamp(0.0, 1.0);
            self.p.vline(x, r.y, r.bottom(), 1.0, theme::BONE_DIM);
        }
        for g in body.chunks_exact(stride) {
            let (x, pan, level) = if stride == 4 { (g[0], g[1], g[3]) } else { (1.0 - g[0] / 4.0, g[1], g[2]) };
            if level <= 0.001 {
                continue;
            }
            let c = vec2(r.x + r.w * x.clamp(0.0, 1.0), r.center().y + pan.clamp(-1.0, 1.0) * r.h * 0.42);
            let k = level.sqrt().min(1.0);
            let col = self.h.base.mix(self.h.bright, k);
            self.p.with_glow(k, |p| p.circle(c, 1.5 + 4.0 * k, col.alpha(0.35 + 0.5 * k)));
        }
    }

    fn pitch(&mut self, kind: &str) {
        let r = self.r.centered(self.r.w, self.r.h * 0.62);
        let t = |i| self.t(i).unwrap_or(0.0);
        let lit: Vec<(f32, f32)> = match kind {
            "autotune" if t(4) > 0.5 => vec![(t(0), 0.35), (t(2), 1.0)],
            "pitch.track" if t(2) > 0.5 => vec![(t(0), 1.0)],
            "harmony" if t(1) > 0.5 => vec![(t(0), 0.5), (t(2), 1.0), (t(3), 1.0), (t(4), 1.0)],
            _ => vec![],
        };
        if matches!(kind, "autotune" | "pitch.track" | "harmony") {
            return self.keys(r, &lit);
        }
        // A wave and its copy, squeezed by the shift.
        let k = match kind {
            "octaver" => 0.5,
            "freqshift" => 1.0 + self.v("shift") / 1000.0,
            _ => 2f32.powf(self.v("shift") / 12.0),
        };
        self.mid();
        self.faint(120, |t| 0.5 + 0.4 * (t * TAU * 2.0).sin());
        self.curve(200, 0.5, |t| 0.5 + 0.4 * (t * TAU * 2.0 * k.clamp(0.1, 8.0)).sin());
    }

    /// Rough spectrum of the output, by correlating with 40 tones.
    fn spectrum(&mut self) {
        let Some(s) = self.sounding(0) else { return self.scope(0) };
        let s = &s[s.len().saturating_sub(1024)..];
        let n = 40;
        let v: Vec<f32> = (0..n)
            .map(|i| {
                let hz = 60.0 * (12_000.0f32 / 60.0).powf(i as f32 / (n - 1) as f32);
                let w = TAU * hz / 48_000.0;
                let (mut a, mut b) = (0.0, 0.0);
                for (k, x) in s.iter().enumerate().step_by(if hz < 3000.0 { 4 } else { 1 }) {
                    let win = 0.5 - 0.5 * (k as f32 / s.len() as f32 * TAU).cos();
                    a += x * win * (w * k as f32).cos();
                    b += x * win * (w * k as f32).sin();
                }
                let k = if hz < 3000.0 { 4.0 } else { 1.0 };
                (a * a + b * b).sqrt() * k * 4.0 / s.len() as f32
            })
            .collect();
        self.bars(&v, 2.5, "bands");
    }

    /// Where every sample lies: keys across, touch upwards; what sounds is lit.
    fn zones(&mut self, zones: &[innards_dsp::kernel::Zone]) {
        let r = self.r;
        let lo = zones.iter().map(|z| z.lo).min().unwrap_or(0) as f32;
        let hi = zones.iter().map(|z| z.hi).max().unwrap_or(127) as f32 + 1.0;
        let heads = self.live.telemetry.as_chunks::<3>().0;
        for (i, z) in zones.iter().enumerate() {
            let (a, b) = ((z.lo as f32 - lo) / (hi - lo), (z.hi as f32 + 1.0 - lo) / (hi - lo));
            let (bottom, top) = (z.vel_lo.clamp(0.0, 1.0), z.vel_hi.clamp(0.0, 1.0));
            let q = rect(r.x + r.w * a, r.bottom() - r.h * top, r.w * (b - a), r.h * (top - bottom)).inset(0.75);
            if q.w <= 0.0 || q.h <= 0.0 {
                continue;
            }
            let on = heads.iter().filter(|g| g[0].round() as usize == i).fold(0.0f32, |m, g| m.max(g[2])).min(1.0);
            let (dim, bright) = (self.h.dim, self.h.bright);
            self.p.fill(q, 1.5, dim.alpha(0.35));
            if on > 0.001 {
                self.p.with_glow(on, |p| p.fill(q, 1.5, bright.alpha(0.25 + 0.75 * on.sqrt())));
            }
        }
        for g in heads.iter().filter(|g| g[2] > 0.001) {
            let Some(z) = zones.get(g[0].round().max(0.0) as usize) else { continue };
            // How far into the sample.
            let (a, b) = ((z.lo as f32 - lo) / (hi - lo), (z.hi as f32 + 1.0 - lo) / (hi - lo));
            let x = r.x + r.w * (a + (b - a) * g[1].clamp(0.0, 1.0));
            self.p.vline(x, r.y, r.bottom(), 1.0, theme::BONE.alpha(0.6));
        }
    }

    fn sample(&mut self, kind: &str) {
        let r = self.r;
        self.mid();
        let n = 64;
        let wave = self.live.sample;
        for i in 0..n {
            let c = r.col(i, n, 1.0);
            let y = if wave.is_empty() { 0.04 } else { wave[i * wave.len() / n].clamp(0.02, 1.0) };
            let h = c.h * 0.94 * y;
            let col = self.h.base.alpha(if wave.is_empty() { 0.3 } else { 0.7 });
            self.p.fill(rect(c.x, c.center().y - h * 0.5, c.w, h), 0.5, col);
        }
        if wave.is_empty() {
            self.note("no sample chosen");
        }
        if kind == "sample.read" {
            return;
        }
        let heads: Vec<[f32; 3]> = self.live.telemetry.as_chunks::<3>().0.to_vec();
        for g in heads.iter().filter(|g| g[2] > 0.001) {
            let x = r.x + r.w * g[1].clamp(0.0, 1.0);
            let col = self.h.bright;
            self.p.with_glow(1.2, |p| p.vline(x, r.y, r.bottom(), 1.5, col));
        }
    }

    /// The curve of the resonances, and the head they belong to.
    fn throat(&mut self) {
        let loud = self.live.outs.first().copied().flatten().map_or(0.0, |x| x.iter().fold(0.0f32, |m, v| m.max(v.abs())));
        let level = if loud.is_finite() { (loud * 4.0).min(1.0) } else { 0.0 };
        let pose = Pose::read(self.live.telemetry, level).unwrap_or_default();
        let r = self.r;
        let w = (r.h * 1.0).min(r.w * 0.5);
        head::draw(self.p, rect(r.x, r.y, w, r.h), &pose, self.h, self.live.time);
        self.resonances(rect(r.x + w + 8.0, r.y, r.w - w - 8.0, r.h), 0);
    }
    /// One round of the vocal cords.
    fn cords(&mut self) {
        let press = self.t(2).unwrap_or(0.5).clamp(0.0, 1.0);
        let now = self.t(4).unwrap_or(0.0);
        // Longer closed and shut harder the more they are pressed.
        let (open, sharp) = (0.85 - 0.45 * press, 1.0 + 3.0 * press);
        let flow = move |t: f32| {
            let u = t.fract() / open;
            if u >= 1.0 { 0.06 } else { 0.06 + 0.86 * (PI * u.powf(sharp.sqrt())).sin().max(0.0) }
        };
        self.curve(120, 0.06, |t| flow(t * 2.0));
        if self.t(1).unwrap_or(0.0) > 0.01 {
            let t = now.rem_euclid(1.0) * 0.5;
            let r = self.r;
            self.dot(vec2(r.x + r.w * t, r.bottom() - r.h * flow(t * 2.0)));
        }
    }
    /// What the telemetry from `first` on says about the formants.
    fn resonances(&mut self, area: Rect, first: usize) {
        let whole = std::mem::replace(&mut self.r, area);
        let peaks: Vec<f32> = (first..first + 5).filter_map(|i| self.t(i)).filter(|f| *f > 50.0).collect();
        self.curve(90, 0.0, |t| {
            let f = 150.0 * (6000.0f32 / 150.0).powf(t);
            peaks.iter().enumerate().map(|(i, p)| 0.8 / (1.0 + ((f / p).log2() * 7.0).powi(2)) / (1.0 + i as f32 * 0.25)).fold(0.03, f32::max)
        });
        self.r = whole;
    }
    fn singer(&mut self) {
        // Two formants make the vowel; the mouth opens with them.
        let (f1, f2) = (self.t(2).unwrap_or(500.0), self.t(3).unwrap_or(1500.0));
        let voiced = self.t(7).unwrap_or(0.0).clamp(0.0, 1.0);
        let r = self.r;
        let c = vec2(r.x + r.w * 0.24, r.center().y);
        let (w, h) = (lerp(10.0, 26.0, ((f2 - 700.0) / 1700.0).clamp(0.0, 1.0)), lerp(3.0, r.h * 0.36, ((f1 - 250.0) / 600.0).clamp(0.0, 1.0)));
        let col = self.h.base;
        let lips: Vec<Vec2> = (0..=40).map(|i| i as f32 / 40.0 * TAU).map(|a| c + vec2(a.cos() * w, a.sin() * h)).collect();
        self.p.with_glow(0.3 + voiced, |p| p.closed_polyline(&lips, (2.0, col)));
        self.resonances(rect(r.x + r.w * 0.5, r.y, r.w * 0.5, r.h), 2);
    }
}
