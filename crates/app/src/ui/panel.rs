//! Front panel (knobs for every param) and the on-screen keyboard.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use innards_engine::ParamInfo;

use super::editor::fmt_num;
use super::theme as t;
use crate::gfx::{Painter, Rect, with_alpha};

const KNOB_R: f32 = 20.0;
const CELL_W: f32 = 88.0;
const CELL_H: f32 = 92.0;
const A0: f32 = std::f32::consts::PI * 0.75;
const SWEEP: f32 = std::f32::consts::PI * 1.5;

fn is_log(p: &ParamInfo) -> bool {
    p.min > 0.0 && p.max / p.min >= 50.0
}

pub fn to_norm(p: &ParamInfo, v: f32) -> f32 {
    let t = if is_log(p) {
        (v / p.min).ln() / (p.max / p.min).ln()
    } else {
        (v - p.min) / (p.max - p.min)
    };
    if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 }
}

pub fn from_norm(p: &ParamInfo, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if is_log(p) {
        p.min * (p.max / p.min).powf(t)
    } else {
        p.min + (p.max - p.min) * t
    }
}

pub struct Stats {
    pub instructions: usize,
    pub stateful: usize,
    pub primitives: usize,
    pub folded: usize,
    pub dsp_load: f32,
    pub voices: usize,
    pub sample_rate: f32,
}

#[derive(Default)]
pub struct Panel {
    drag: Option<(usize, f32, f32)>, // knob index, start y, start norm
    last_click: Option<(Instant, usize)>,
    rect: Rect,
}

impl Panel {
    fn knob_rect(&self, i: usize) -> Rect {
        let per_row = ((self.rect.w - 16.0) / CELL_W).floor().max(1.0) as usize;
        let x = self.rect.x + 8.0 + (i % per_row) as f32 * CELL_W;
        let y = self.rect.y + 44.0 + (i / per_row) as f32 * CELL_H;
        Rect::new(x, y, CELL_W, CELL_H)
    }

    pub fn draw(
        &mut self,
        p: &mut Painter,
        r: Rect,
        params: &[ParamInfo],
        value: &dyn Fn(&ParamInfo) -> f32,
        stats: &Stats,
    ) {
        self.rect = r;
        p.rect(r, t::CHROME, 0.0);
        p.rect(Rect::new(r.x, r.y, 1.0, r.h), t::CHROME_EDGE, 0.0);
        p.text(r.x + 16.0, r.y + 14.0, 13.0, t::TEXT, "Front panel");
        p.text(
            r.x + 16.0,
            r.y + 30.0,
            10.5,
            t::FAINT,
            "drag to turn · ⇧ fine · double-click resets",
        );

        for (i, prm) in params.iter().enumerate() {
            let cell = self.knob_rect(i);
            let c = [cell.x + cell.w / 2.0, cell.y + 30.0];
            let v = value(prm);
            let n = to_norm(prm, v);
            let active = self.drag.is_some_and(|(k, ..)| k == i);
            p.arc(c, KNOB_R + 5.0, A0, A0 + SWEEP, 3.5, t::KNOB_TRACK);
            if n > 0.002 {
                p.arc(c, KNOB_R + 5.0, A0, A0 + SWEEP * n, 3.5, t::ACCENT);
            }
            p.circle_border(
                c,
                KNOB_R,
                t::KNOB,
                if active { t::ACCENT } else { t::NODE_EDGE },
                1.5,
            );
            let a = A0 + SWEEP * n;
            p.line(
                [c[0] + a.cos() * 6.0, c[1] + a.sin() * 6.0],
                [c[0] + a.cos() * (KNOB_R - 4.0), c[1] + a.sin() * (KNOB_R - 4.0)],
                2.5,
                t::TEXT,
            );
            p.text_centered(c[0], cell.y + 60.0, 11.5, t::TEXT, &prm.name);
            p.text_centered(c[0], cell.y + 75.0, 10.5, t::DIM, &fmt_num(v));
        }

        let rows = params.len().div_ceil(((r.w - 16.0) / CELL_W).floor().max(1.0) as usize);
        let mut y = r.y + 52.0 + rows as f32 * CELL_H;
        if params.is_empty() {
            p.text(r.x + 16.0, y - 8.0, 11.0, t::FAINT, "add a knob (param) node to get controls");
            y += 20.0;
        }
        p.rect(Rect::new(r.x + 16.0, y, r.w - 32.0, 1.0), t::CHROME_EDGE, 0.0);
        y += 12.0;
        let lines = [
            format!(
                "{} primitives → {} instructions",
                stats.primitives, stats.instructions
            ),
            format!(
                "{} folded to constants · {} stateful",
                stats.folded, stats.stateful
            ),
            format!(
                "{} voices · {:.0} Hz · DSP {:.1}%",
                stats.voices,
                stats.sample_rate,
                stats.dsp_load * 100.0
            ),
        ];
        for l in &lines {
            p.text(r.x + 16.0, y, 11.0, t::DIM, l);
            y += 16.0;
        }

        y += 10.0;
        let legend = [
            (t::MONO, "mono signal"),
            (t::POLY, "poly (one per voice)"),
            (t::CONST, "folded constant"),
            (t::UNUSED, "doesn't reach the output"),
        ];
        for (c, l) in legend {
            p.line([r.x + 18.0, y + 7.0], [r.x + 40.0, y + 7.0], 3.0, c);
            p.text(r.x + 48.0, y, 11.0, t::DIM, l);
            y += 16.0;
        }

        y += 12.0;
        let help = [
            "double-click a device — open it",
            "esc — up a level",
            "drag from an output — patch a cable",
            "drag a cable's input end — move / unplug",
            "right-click / tab — add a node",
            "⌫ — delete · ⌘Z / ⇧⌘Z — undo / redo",
            "⌘S — save · 0 — fit view",
            "keys A–K — play · Z / X — octave",
            "space — demo arpeggio",
        ];
        for l in help {
            if y > r.bottom() - 14.0 {
                break;
            }
            p.text(r.x + 16.0, y, 10.5, t::FAINT, l);
            y += 15.0;
        }
    }

    /// Returns a value to set when the press resets a knob.
    pub fn mouse_down(
        &mut self,
        pos: [f32; 2],
        params: &[ParamInfo],
        value: &dyn Fn(&ParamInfo) -> f32,
    ) -> Option<(String, f32)> {
        let i = (0..params.len()).find(|&i| self.knob_rect(i).contains(pos))?;
        let now = Instant::now();
        let double = self
            .last_click
            .is_some_and(|(t0, k)| k == i && now - t0 < Duration::from_millis(350));
        self.last_click = Some((now, i));
        if double {
            self.drag = None;
            return Some((params[i].name.clone(), params[i].default));
        }
        self.drag = Some((i, pos[1], to_norm(&params[i], value(&params[i]))));
        None
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn mouse_move(&mut self, pos: [f32; 2], fine: bool, params: &[ParamInfo]) -> Option<(String, f32)> {
        let (i, y0, n0) = self.drag?;
        let prm = params.get(i)?;
        let n = n0 + (y0 - pos[1]) / if fine { 900.0 } else { 180.0 };
        Some((prm.name.clone(), from_norm(prm, n)))
    }

    pub fn mouse_up(&mut self) {
        self.drag = None;
    }
}

/// On-screen piano.
pub struct Keyboard {
    pub base: u8, // lowest C shown
    pub octaves: u8,
    rect: Rect,
    pressed: Option<u8>,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            base: 36,
            octaves: 5,
            rect: Rect::default(),
            pressed: None,
        }
    }
}

const WHITE: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
const BLACK: [(u8, f32); 5] = [(1, 1.0), (3, 2.0), (6, 4.0), (8, 5.0), (10, 6.0)];

impl Keyboard {
    fn key_rects(&self) -> Vec<(u8, Rect, bool)> {
        let r = self.rect;
        let whites = self.octaves as usize * 7;
        let ww = r.w / whites as f32;
        let mut out = Vec::new();
        for o in 0..self.octaves {
            for (i, &s) in WHITE.iter().enumerate() {
                let x = r.x + (o as usize * 7 + i) as f32 * ww;
                out.push((self.base + o * 12 + s, Rect::new(x, r.y, ww, r.h), false));
            }
        }
        for o in 0..self.octaves {
            for &(s, at) in &BLACK {
                let x = r.x + (o as f32 * 7.0 + at) * ww - ww * 0.3;
                out.push((
                    self.base + o * 12 + s,
                    Rect::new(x, r.y, ww * 0.6, r.h * 0.6),
                    true,
                ));
            }
        }
        out
    }

    pub fn draw(&mut self, p: &mut Painter, r: Rect, held: &BTreeSet<u8>, kb_octave: u8) {
        self.rect = Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, r.h - 14.0);
        p.rect(r, t::CHROME, 0.0);
        p.rect(Rect::new(r.x, r.y, r.w, 1.0), t::CHROME_EDGE, 0.0);
        for (note, kr, black) in self.key_rects() {
            let on = held.contains(&note);
            let in_kb_range = note >= kb_octave && note < kb_octave + 17;
            if black {
                p.rect(
                    kr,
                    if on { t::ACCENT } else { crate::gfx::rgb(0x111316) },
                    3.0,
                );
            } else {
                let base = if on {
                    t::ACCENT
                } else if in_kb_range {
                    crate::gfx::rgb(0xe6e2d8)
                } else {
                    crate::gfx::rgb(0xcfcbc2)
                };
                p.rect_border(
                    Rect::new(kr.x + 0.5, kr.y, kr.w - 1.0, kr.h),
                    base,
                    3.0,
                    crate::gfx::rgb(0x8d8a84),
                    0.75,
                );
                if note % 12 == 0 {
                    p.text_centered(
                        kr.x + kr.w / 2.0,
                        kr.bottom() - 16.0,
                        9.5,
                        with_alpha(crate::gfx::rgb(0x3a3a3a), 0.8),
                        &format!("C{}", note as i32 / 12 - 1),
                    );
                }
            }
        }
    }

    fn note_at(&self, pos: [f32; 2]) -> Option<u8> {
        let keys = self.key_rects();
        keys.iter()
            .rev() // black keys are on top
            .find(|(_, r, _)| r.contains(pos))
            .map(|(n, ..)| *n)
    }

    pub fn mouse_down(&mut self, pos: [f32; 2]) -> Option<u8> {
        let n = self.note_at(pos)?;
        self.pressed = Some(n);
        Some(n)
    }

    pub fn mouse_up(&mut self) -> Option<u8> {
        self.pressed.take()
    }
}
