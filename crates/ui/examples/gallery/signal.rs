use innards_ui::widgets::*;
use innards_ui::*;

use crate::fake::{self, Kind, Noise};
use crate::{block, page};

#[derive(Default)]
pub struct State {
    waves: Vec<Vec<[f32; 2]>>,
    spectrum: Vec<f32>,
    heat: Option<TextureId>,
}

const HEAT: (u32, u32) = (512, 192);

impl State {
    fn prepare(&mut self, ui: &mut Ui) {
        if !self.waves.is_empty() {
            return;
        }
        for (i, k) in [Kind::Drums, Kind::Bass, Kind::Voice, Kind::Pad]
            .into_iter()
            .enumerate()
        {
            let n = if i == 0 { 2688 } else { 860 };
            self.waves.push(fake::columns(k, n, 16.0, i as u32));
        }
        self.spectrum = fake::spectrum(3);
        let id = ui.p.create_texture(HEAT.0, HEAT.1, TextureKind::Value);
        ui.p.update_texture(id, [0, 0], [HEAT.0, HEAT.1], spectrogram());
        self.heat = Some(id);
    }
}

/// A phrase of notes with overtones over time.
fn spectrogram() -> Vec<u8> {
    let (w, h) = HEAT;
    let mut noise = Noise::new(5);
    let notes = [
        (0.0, 0.16, 24.0),
        (0.14, 0.2, 31.0),
        (0.3, 0.26, 28.0),
        (0.52, 0.12, 36.0),
        (0.62, 0.36, 21.0),
    ];
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        let f = (h - y) as f32;
        for x in 0..w {
            let t = x as f32 / w as f32;
            let mut v = 0.02 * noise.unit() * (1.2 - f / h as f32);
            for (start, len, pitch) in notes {
                let age = (t - start) / len;
                if !(0.0..1.4).contains(&age) {
                    continue;
                }
                let env = (age * 30.0).min(1.0) * (-age * 2.4).exp();
                let bend = pitch * (1.0 + 0.008 * (t * 170.0).sin() * age);
                for k in 1..8 {
                    let d = (f - bend * k as f32) / 1.5;
                    let fade = (-(k as f32) * (0.18 + age * 0.4)).exp();
                    v += env * fade * 1.25 * (-d * d).exp();
                }
                // The struck beginning has everything in it.
                v += 0.35 * (-age * 26.0).exp() * noise.unit();
            }
            out.push((v.clamp(0.0, 1.0) * 255.0) as u8);
        }
    }
    out
}

pub fn sheet(ui: &mut Ui, w: Rect, s: &mut State) {
    s.prepare(ui);
    let mut r = page(
        ui,
        w,
        "4",
        "Signal",
        "Only what is alive has colour, and it glows",
    );
    big_wave(ui, r.take_top(196.0), s);
    r.take_top(26.0);
    let (left, right) = r.take_top(240.0).split_x(0.5, 48.0);
    cables(ui, left);
    scopes(ui, right);
    r.take_top(26.0);
    let (left, right) = r.split_x(0.5, 48.0);
    let sp = block(ui, left, "Spectrum");
    let view = SpectrumView::default();
    view.grid(&mut ui.p, sp);
    spectrum(
        &mut ui.p,
        sp,
        &s.spectrum,
        24_000.0,
        &view,
        theme::track_hue(2),
    );
    view.numbers(&mut ui.p, sp);
    let sg = block(ui, right, "Spectrogram");
    if let Some(id) = s.heat {
        let h = theme::track_hue(1);
        let ramp = [h.base.alpha(0.0), h.base.alpha(0.75), h.bright];
        ui.p.with_glow(0.6, |p| {
            p.heatmap(id, sg, rect(0.0, 0.0, 1.0, 1.0), 0.0, ramp);
        });
        ui.p.stroke(sg, 0.0, ui.p.hair(), theme::EDGE);
    }
}

fn wave(ui: &mut Ui, r: Rect, columns: &[[f32; 2]], h: theme::Hue) {
    let hair = ui.p.hair();
    ui.p.hline(r.x, r.right(), r.center().y, hair, h.dim);
    ui.p.with_glow(0.55, |p| p.wave(r, columns, h.base.alpha(0.8), h.bright));
}

fn big_wave(ui: &mut Ui, r: Rect, s: &State) {
    let mut r = block(ui, r, "Sound as filled light, brightest at the core");
    let top = r.take_top(104.0);
    wave(ui, top, &s.waves[0], theme::track_hue(0));
    playhead(&mut ui.p, top, top.x + top.w * 0.4, 64.0);
    r.take_top(12.0);
    for i in 1..4 {
        let c = r.col(i - 1, 3, 24.0);
        wave(ui, c, &s.waves[i], theme::track_hue([0, 1, 4, 7][i]));
    }
}

fn cables(ui: &mut Ui, r: Rect) {
    let r = block(ui, r, "Cables: told apart by form");
    let t = ui.time() as f32;
    ui.request_redraw();
    let rows = [
        ("One voice", CableKind::Mono, 0),
        ("Many voices", CableKind::Poly, 0),
        ("Constant", CableKind::Constant, 0),
        ("Not used", CableKind::Unused, 0),
    ];
    for (i, (name, kind, hue)) in rows.into_iter().enumerate() {
        let row = r.row(i, 4, 0.0);
        let h = theme::track_hue(hue);
        let y = row.center().y;
        let (a, b) = (vec2(r.x + 128.0, y - 6.0), vec2(r.right() - 8.0, y + 8.0));
        let sig = fake::tone(400, if i == 0 { 11.0 } else { 6.0 }, 0.45, t * 3.0);
        let sig: Vec<f32> = sig
            .iter()
            .enumerate()
            .map(|(k, v)| v * (0.25 + 0.75 * (k as f32 * 0.0157).sin().abs()))
            .collect();
        let mut c = Cable::new(a, b, h).kind(kind).swing(9.0).width(2.0);
        if matches!(kind, CableKind::Mono | CableKind::Poly) {
            c = c.signal(&sig);
        }
        c.draw(&mut ui.p);
        let level = if i < 2 { 0.6 } else { 0.0 };
        jack(&mut ui.p, a, 6.0, h, i < 3, level);
        jack(&mut ui.p, b, 6.0, h, i < 3, level);
        ui.p.text_in(
            rect(row.x, y - 14.0, 110.0, 16.0),
            Align::Left,
            name,
            &theme::strong(),
        );
    }
}

fn scopes(ui: &mut Ui, r: Rect) {
    let r = block(ui, r, "Scope");
    let t = ui.time() as f32;
    for (i, (name, cycles, bright)) in [("Bowed", 3.0, 0.62), ("Struck", 2.0, 0.3)]
        .into_iter()
        .enumerate()
    {
        let c = r.col(i, 2, 16.0);
        panel(&mut ui.p, c);
        let mut s = c.inset(12.0);
        s.take_top(14.0);
        scope_grid(&mut ui.p, s);
        let sig = fake::tone(1600, cycles * 2.0, bright, t * 0.3);
        let from = trigger(&sig);
        let part = &sig[from..from + 800];
        scope(&mut ui.p, s, part, theme::track_hue(3 + i));
        caption(&mut ui.p, c, Align::Left, name);
    }
}
