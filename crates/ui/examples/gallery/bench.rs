//! Frame times at 2880×1800: a 15-inch screen at 2x.

use std::time::Instant;

use innards_ui::theme;
use innards_ui::*;

use crate::fake::{self, Kind};
use crate::{Gallery, H, SHEETS, W};

const FRAMES: usize = 90;

fn measure(name: &str, app: &mut dyn App) -> anyhow::Result<()> {
    let mut h = Headless::new(W, H, 2.0)?;
    h.wait(300);
    h.frame(app);
    h.render()?;
    let (mut cpu, mut total, mut gpu) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..FRAMES {
        let t = Instant::now();
        h.frame(app);
        cpu.push(t.elapsed().as_secs_f32() * 1000.0);
        gpu.extend(h.render()?);
        total.push(t.elapsed().as_secs_f32() * 1000.0);
    }
    let median = |v: &mut Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(f32::NAN)
    };
    println!(
        "{name:<34} {:>7} shapes   record {:>5.2} ms   gpu {:>5.2} ms   whole {:>5.2} ms",
        h.ui().p.shape_count(),
        median(&mut cpu),
        median(&mut gpu),
        median(&mut total),
    );
    Ok(())
}

pub fn run() -> anyhow::Result<()> {
    println!("medians of {FRAMES} frames at {}×{} pixels", W * 2, H * 2);
    measure(
        "empty film",
        &mut View(|ui: &mut Ui| ui.p.film(ui.p.clip_bounds())),
    )?;
    for s in SHEETS {
        measure(&format!("{s:?}"), &mut Gallery::new(s))?;
    }
    let wave = fake::columns(Kind::Drums, 12_000, 64.0, 1);
    let mut waves = View(|ui: &mut Ui| {
        let w = ui.window();
        ui.p.film(w);
        for i in 0..48 {
            let h = theme::track_hue(i);
            let r = w.row(i, 48, 1.0);
            ui.p.with_glow(0.5, |p| p.wave(r, &wave, h.base.alpha(0.8), h.bright));
        }
    });
    measure("48 waves of 12000 columns", &mut waves)?;
    let signal = fake::tone(400, 9.0, 0.5, 0.0);
    let mut cables = View(|ui: &mut Ui| {
        let w = ui.window();
        ui.p.film(w);
        for i in 0..200 {
            let r = w.grid(10, 20, 8.0, i);
            let kind = [CableKind::Mono, CableKind::Poly][i % 2];
            Cable::new(r.min(), r.max(), theme::track_hue(i))
                .kind(kind)
                .signal(&signal)
                .draw(&mut ui.p);
        }
    });
    measure("200 live cables, half braided", &mut cables)?;
    let mut text = View(|ui: &mut Ui| {
        let w = ui.window();
        ui.p.film(w);
        for i in 0..450 {
            let r = w.grid(9, 50, 2.0, i);
            ui.p.text_in(
                r,
                Align::Left,
                "A row of text, number 440.0",
                &theme::body(),
            );
        }
    });
    measure("450 lines of text", &mut text)
}
