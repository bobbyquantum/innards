use innards_ui::*;

use crate::{block, page};

pub fn tokens(ui: &mut Ui, w: Rect) {
    let r = page(ui, w, "1", "Foundations", "Film, bone, dye and light");
    let (left, right) = r.split_x(0.52, 56.0);
    let mut l = left;
    materials(ui, l.take_top(192.0));
    l.take_top(28.0);
    hues(ui, l.take_top(238.0));
    l.take_top(28.0);
    light(ui, l);
    type_specimen(ui, right);
}

fn materials(ui: &mut Ui, r: Rect) {
    let mut r = block(ui, r, "Materials");
    let tokens = [
        ("Film", theme::FILM, "070A0F"),
        ("Plate", theme::PLATE, "0E131B"),
        ("Plate, raised", theme::PLATE_HI, "161D28"),
        ("Edge", theme::EDGE, "263142"),
        ("Bone faint", theme::BONE_FAINT, "4C5A6B"),
        ("Bone dim", theme::BONE_DIM, "8FA0B2"),
        ("Bone", theme::BONE, "E3ECF2"),
        ("Dye", theme::DYE, "FF5A3C"),
    ];
    let strip = r.take_top(88.0);
    let hair = ui.p.hair();
    for (i, (_, c, _)) in tokens.iter().enumerate() {
        ui.p.fill(strip.col(i, 8, 0.0), 0.0, *c);
    }
    ui.p.stroke(strip, 0.0, hair, theme::EDGE);
    r.take_top(10.0);
    let names = r.take_top(16.0);
    let codes = r.take_top(16.0);
    for (i, (name, _, code)) in tokens.iter().enumerate() {
        let st = theme::small().color(theme::BONE);
        ui.p.text_in(names.col(i, 8, 0.0), Align::Left, name, &st);
        ui.p.text_in(codes.col(i, 8, 0.0), Align::Left, code, &theme::mono());
    }
}

fn hues(ui: &mut Ui, r: Rect) {
    let mut r = block(ui, r, "Track hues, equal weight on film");
    let hair = ui.p.hair();
    let row = r.take_top(184.0);
    for i in 0..12 {
        let h = theme::track_hue(i);
        let mut c = row.col(i, 12, 6.0);
        let label = c.take_bottom(18.0);
        c.take_bottom(8.0);
        // Exactly how a hue is used: ink ground, dim edge, light on it.
        ui.p.plate(c, theme::R_CONTROL, h.ink, hair, h.dim);
        let lamp = vec2(c.center().x, c.y + 26.0);
        ui.p.with_glow(1.4, |p| p.circle(lamp, 6.0, h.base));
        ui.p.circle(lamp, 3.5, h.bright);
        let n = 90;
        let pts: Vec<Vec2> = (0..=n)
            .map(|k| {
                let t = k as f32 / n as f32;
                let y = c.y + 52.0 + t * (c.h - 62.0);
                let a = (t * std::f32::consts::PI).sin();
                vec2(c.center().x + a * 11.0 * (t * 19.0 + i as f32).sin(), y)
            })
            .collect();
        ui.p.with_glow(0.8, |p| p.polyline(&pts, (1.75, h.base)));
        let st = theme::small().size(theme::T_TINY).color(h.base);
        ui.p.text_in(label, Align::Center, theme::TRACK_HUE_NAMES[i], &st);
    }
}

fn light(ui: &mut Ui, r: Rect) {
    let mut r = block(ui, r, "Glow, 0 to 2");
    let row = r.take_top(60.0);
    let h = theme::track_hue(0);
    for i in 0..9 {
        let c = row.col(i, 9, 0.0).center();
        let g = i as f32 * 0.25;
        ui.p.with_glow(g, |p| {
            p.arc(c, 14.0, -2.2, 2.6, (2.5, h.base));
        });
        let st = theme::number().size(theme::T_TINY).color(theme::BONE_DIM);
        let under = Rect::from_center(c + vec2(0.0, 32.0), 40.0, 12.0);
        ui.p.text_in(under, Align::Center, &format!("{g:.2}"), &st);
    }
}

fn type_specimen(ui: &mut Ui, r: Rect) {
    let mut r = block(ui, r, "Type");
    let mut line = |ui: &mut Ui, h: f32, text: &str, st: TextStyle, note: &str| {
        let mut row = r.take_top(h);
        let n = row.take_right(150.0);
        let y = row.bottom() - 12.0;
        ui.p.text(row.x, y, text, &st);
        let small = theme::small().size(theme::T_TINY + 0.5);
        let w = ui.p.text_width(note, &small);
        ui.p.text(n.right() - w, y, note, &small);
        let hair = ui.p.hair();
        ui.p.hline(r.x, r.right(), r.y, hair, theme::EDGE.alpha(0.7));
    };
    line(
        ui,
        62.0,
        "See inside the sound",
        theme::huge(),
        "Huge, 34 medium",
    );
    line(
        ui,
        48.0,
        "Warm bass, slightly broken",
        theme::large(),
        "Large, 22 demi",
    );
    line(ui, 42.0, "Resonator bank", theme::title(), "Title, 16 demi");
    line(
        ui,
        38.0,
        "Double-click anything to go deeper",
        theme::strong(),
        "Strong, 13 medium",
    );
    line(
        ui,
        38.0,
        "The faceplate dissolves and you are inside.",
        theme::body(),
        "Body, 13 regular",
    );
    line(
        ui,
        36.0,
        "Drag up or down. Hold shift for fine steps.",
        theme::small(),
        "Small, 11.5 medium",
    );
    line(
        ui,
        36.0,
        "Brightness  Resonance  Drive  Decay",
        theme::engraved(),
        "Engraved, 10 DIN",
    );
    line(
        ui,
        38.0,
        "1.24 kHz   −18.0 dB   128.00   3|2|240",
        theme::number(),
        "Number, 11.5 DIN",
    );
    line(
        ui,
        38.0,
        "y = tanh(x * drive) + dc",
        theme::mono(),
        "Mono, 10.5 Menlo",
    );
    r.take_top(24.0);
    let mut big = r.take_top(96.0);
    let st = theme::number().size(84.0).color(theme::BONE);
    let base = big.bottom() - 14.0;
    let w = ui.p.text(big.x - 4.0, base, "128", &st);
    big.take_left(w - 8.0);
    let st = st.color(theme::BONE_FAINT);
    ui.p.text(big.x, base, ".50", &st);
    r.take_top(20.0);
    let text = "Avenir Next carries the words. DIN Alternate is stamped into the plates: \
                numbers, knob names, section titles. Labels say what you control, not how it \
                is built, and nothing on screen is ever smaller than ten points.";
    let st = theme::body().color(theme::BONE_DIM);
    ui.p.paragraph(rect(r.x, r.y, 420.0, 80.0), Align::Left, text, &st);
}

pub fn icons(ui: &mut Ui, w: Rect) {
    let note = format!("{} line drawings, one weight", Icon::ALL.len());
    let r = page(ui, w, "2", "Icons", &note);
    let columns = 12;
    let rows = Icon::ALL.len().div_ceil(columns);
    for (i, icon) in Icon::ALL.iter().enumerate() {
        let c = r.grid(columns, rows, 0.0, i);
        let id = ui.id(("icon", i));
        let resp = ui.interact(id, c, Sense::HOVER);
        let color = ui.hover_mix(&resp, theme::BONE.alpha(0.92), theme::BONE);
        let at = vec2(c.center().x, c.y + c.h * 0.38);
        ui.p.icon(*icon, at, 28.0, color);
        let name = rect(c.x, c.y + c.h * 0.68, c.w, 14.0);
        let st = theme::small().size(theme::T_TINY);
        ui.p.text_in(name, Align::Center, icon.name(), &st);
        ui.tooltip(&resp, || Tip::new(icon.name()));
    }
}
