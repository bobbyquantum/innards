//! How it comes together: an arrangement above a rack of x-rayed devices.

use innards_ui::theme::Hue;
use innards_ui::widgets::*;
use innards_ui::*;

use crate::fake::{self, Kind, Noise};

pub struct State {
    waves: Vec<Vec<[f32; 2]>>,
    knobs: Vec<f32>,
    faders: Vec<f32>,
    tempo: f32,
    selected: usize,
    export: bool,
    file: String,
    format: usize,
    diver: Diver,
    inside: bool,
    patch: crate::patch::State,
}

impl Default for State {
    fn default() -> Self {
        let kinds = [Kind::Drums, Kind::Bass, Kind::Pad, Kind::Voice];
        Self {
            waves: (0..4)
                .map(|i| fake::columns(kinds[i], 1400, 16.0, i as u32))
                .collect(),
            knobs: vec![
                0.62, 0.35, 0.8, 0.3, 0.55, 0.2, 0.7, 0.45, 0.28, 0.6, 0.5, 0.36,
            ],
            faders: vec![-4.0, -7.5, -11.0, -6.0, -18.0],
            tempo: 104.0,
            selected: 1,
            export: false,
            file: "Rain on a tin roof".into(),
            format: 0,
            diver: Diver::default(),
            inside: false,
            patch: crate::patch::State::default(),
        }
    }
}

struct Track {
    name: &'static str,
    icon: Icon,
    hue: usize,
    level: f32,
}

const TRACKS: [Track; 5] = [
    Track {
        name: "Kitchen drums",
        icon: Icon::Drum,
        hue: 0,
        level: 0.7,
    },
    Track {
        name: "Struck glass",
        icon: Icon::Synth,
        hue: 1,
        level: 0.5,
    },
    Track {
        name: "Far choir",
        icon: Icon::Voice,
        hue: 2,
        level: 0.3,
    },
    Track {
        name: "Voice",
        icon: Icon::Mic,
        hue: 4,
        level: 0.42,
    },
    Track {
        name: "Tape hiss",
        icon: Icon::Noise,
        hue: 5,
        level: 0.05,
    },
];

pub fn sheet(ui: &mut Ui, w: Rect, s: &mut State) {
    let mut r = w;
    let bar = r.take_top(48.0);
    let rail = r.take_left(RAIL_W + 8.0);
    commands(ui, s);
    let h = theme::track_hue(1);
    let levels = [
        Depth {
            label: "Song",
            hue: theme::NEUTRAL,
            icon: Icon::Layers,
        },
        Depth {
            label: "Track",
            hue: h,
            icon: Icon::Synth,
        },
        Depth {
            label: "Glass",
            hue: h,
            icon: Icon::Cable,
        },
    ];
    let depth = if s.inside { 3 } else { 2 };
    let up = depth_rail(
        ui,
        rail.inset_xy(4.0, 12.0),
        &levels[..depth],
        depth - 1,
        |ui, i, r| {
            if i == 0 {
                song_thumb(ui, r);
            }
            i == 0
        },
    );
    if s.inside && (up.picked.is_some() || ui.key_pressed(Key::Escape)) {
        s.diver.surface();
    }
    match s.diver.update(ui, r) {
        Some(d) => {
            let mut patch = std::mem::take(&mut s.patch);
            d.show(
                ui,
                |ui| song(ui, r, s),
                |ui| crate::patch::view(ui, r, &mut patch),
            );
            s.patch = patch;
        }
        None if s.inside => crate::patch::view(ui, r, &mut s.patch),
        None => song(ui, r, s),
    }
    if s.diver.surfaced() {
        s.inside = false;
    }
    top_bar(ui, bar, s);
    export(ui, s);
    Palette::show(ui, &[]);
}

fn song(ui: &mut Ui, r: Rect, s: &mut State) {
    let mut r = r;
    r.take_right(16.0);
    let mut rack = r.take_bottom(372.0);
    rack.take_bottom(16.0);
    arrangement(ui, r, s);
    self::rack(ui, rack, s);
}

fn commands(ui: &mut Ui, s: &mut State) {
    let c = |name, category, keys, icon| {
        Command::new(name)
            .category(category)
            .shortcut(keys)
            .icon(icon)
    };
    ui.command(c("Play or stop", "Transport", "space", Icon::Play));
    ui.command(c("Record", "Transport", "r", Icon::Record));
    if ui.command(c("Loop the selection", "Transport", "cmd+l", Icon::Loop)) {
        ui.toast(Toast::new("Looping bars 5 to 12").action("Undo", "Edit", "Undo"));
    }
    ui.command(c("Undo", "Edit", "cmd+z", Icon::Undo));
    ui.command(c("Reverse the clip", "Clip", "shift+r", Icon::Rewind));
    ui.command(c(
        "Freeze and splice",
        "Clip",
        "cmd+shift+f",
        Icon::Scissors,
    ));
    ui.command(c("Reveal the wiring", "Device", "cmd+down", Icon::XRay));
    ui.command(c("Add an instrument", "Track", "cmd+t", Icon::Synth));
    ui.command(c("Add a return", "Track", "", Icon::Plus));
    if ui.command(c("Export the song", "File", "cmd+e", Icon::Export)) {
        s.export = true;
    }
    if ui.command(Command::new("Command palette").shortcut("cmd+k").hidden()) {
        Palette::open(ui);
    }
}

fn export(ui: &mut Ui, s: &mut State) {
    let mut open = s.export;
    let mut done = false;
    ui.modal("Export the song", vec2(420.0, 252.0), &mut open, |ui, r| {
        let mut r = r;
        ui.p.text_in(r.take_top(16.0), Align::Left, "Name", &theme::small());
        r.take_top(6.0);
        TextField::new("file").show(ui, r.take_top(28.0), &mut s.file);
        r.take_top(16.0);
        ui.p.text_in(r.take_top(16.0), Align::Left, "Format", &theme::small());
        r.take_top(6.0);
        Segmented::new("format").show(
            ui,
            r.take_top(28.0),
            &mut s.format,
            &["WAV, 24 bit", "WAV, float", "FLAC"],
        );
        let mut foot = r.take_bottom(28.0);
        done |= Button::new("Export")
            .primary()
            .show(ui, foot.take_right(88.0))
            .clicked;
        foot.take_right(8.0);
        done |= Button::new("Cancel")
            .ghost()
            .show(ui, foot.take_right(76.0))
            .clicked;
    });
    s.export = open && !done;
}

fn song_thumb(ui: &mut Ui, r: Rect) {
    for (i, t) in TRACKS.iter().enumerate() {
        let row = r.inset(2.0).row(i, TRACKS.len(), 1.5);
        let h = theme::track_hue(t.hue);
        let mut n = Noise::new(i as u32 + 3);
        let mut x = 0.0;
        while x < 1.0 {
            let len = 0.15 + 0.2 * n.unit();
            if n.unit() > 0.3 {
                let c = rect(
                    row.x + row.w * x,
                    row.y,
                    row.w * (len.min(1.0 - x) - 0.04),
                    row.h,
                );
                ui.p.fill(c, 0.5, h.base.alpha(0.8));
            }
            x += len;
        }
    }
}

fn top_bar(ui: &mut Ui, r: Rect, s: &mut State) {
    ui.window_drag_area(r);
    let hair = ui.p.hair();
    ui.p.hline(r.x, r.right(), r.bottom(), hair, theme::EDGE);
    // Where the system puts its window buttons.
    for i in 0..3 {
        ui.p.ring(
            vec2(20.0 + 20.0 * i as f32, r.center().y),
            6.0,
            1.0,
            theme::BONE_FAINT,
        );
    }
    let mut left = r;
    left.take_left(84.0);
    ui.p.text_in(left, Align::Left, "Rain on a tin roof", &theme::strong());

    let mid = r.centered(430.0, 48.0);
    let mut row = mid.flow_x(4.0);
    for (icon, on) in [
        (Icon::Rewind, false),
        (Icon::Play, true),
        (Icon::Record, false),
        (Icon::Loop, true),
    ] {
        Button::icon(icon)
            .id(icon.name())
            .on(on)
            .show(ui, row.next_centered(32.0, 28.0));
    }
    row.skip(16.0);
    let clock = row.next(132.0);
    let st = theme::number().size(theme::T_LARGE);
    let mut x = clock.x;
    let base = ui.p.baseline_in(clock, &st);
    for (i, part) in ["9", "3", "120"].iter().enumerate() {
        let c = if i == 2 { theme::BONE_DIM } else { theme::BONE };
        x += ui.p.text(x, base, part, &st.color(c)) + 6.0;
        if i < 2 {
            ui.p.vline(
                x,
                clock.center().y - 6.0,
                clock.center().y + 6.0,
                1.0,
                theme::BONE_FAINT,
            );
            x += 6.0;
        }
    }
    let bpm = ValueRange::linear(20.0, 300.0);
    NumberField::new("Tempo").range(bpm).unit(Unit::Bpm).show(
        ui,
        row.next_centered(72.0, 24.0),
        &mut s.tempo,
    );

    let mut right = r;
    right.take_right(16.0);
    let m = right.take_right(120.0).centered(120.0, 9.0);
    let l = |p: f32| Level {
        peak: p,
        rms: p * 0.6,
    };
    Meter::new("master")
        .graded()
        .horizontal()
        .show(ui, m, &[l(0.83), l(0.74)]);
    right.take_right(16.0);
    let find = right.take_right(176.0).centered(176.0, 28.0);
    let hair = ui.p.hair();
    ui.p.plate(
        find,
        theme::R_CONTROL,
        theme::FILM.alpha(0.6),
        hair,
        theme::EDGE,
    );
    let inner = find.inset_xy(10.0, 0.0);
    ui.p.icon(
        Icon::Search,
        vec2(inner.x + 6.0, inner.center().y),
        14.0,
        theme::BONE_DIM,
    );
    let mut t = inner;
    t.take_left(20.0);
    ui.p.text_in(t, Align::Left, "Do anything", &theme::small());
    ui.p.text_in(t, Align::Right, "⌘K", &theme::small());
}

fn arrangement(ui: &mut Ui, r: Rect, s: &mut State) {
    const HEAD: f32 = 224.0;
    let mut r = r;
    let mut ruler = r.take_top(28.0);
    ruler.take_left(HEAD);
    let hair = ui.p.hair();
    let bars = 16;
    for i in 0..bars {
        let x = ruler.x + ruler.w * i as f32 / bars as f32;
        ui.p.vline(
            x,
            ruler.bottom() - 7.0,
            ruler.bottom(),
            hair,
            theme::BONE_FAINT,
        );
        let st = theme::number()
            .size(theme::T_TINY + 0.5)
            .color(theme::BONE_DIM);
        ui.p.text(x + 5.0, ruler.bottom() - 6.0, &format!("{}", i + 1), &st);
    }
    // Loop region.
    let lp = rect(ruler.x + ruler.w * 0.25, ruler.y + 6.0, ruler.w * 0.5, 3.0);
    ui.p.fill(lp, 1.5, theme::BONE_DIM);
    let all = r;
    for (i, t) in TRACKS.iter().enumerate() {
        let row = r.row(i, TRACKS.len(), 0.0);
        let mut lane = row;
        let head = lane.take_left(HEAD);
        ui.p.hline(
            row.x,
            row.right(),
            row.bottom(),
            hair,
            theme::EDGE.alpha(0.8),
        );
        track_head(ui, head, i, t, s);
        clips(ui, lane.inset_xy(0.0, 3.0), i, t, s);
    }
    let mut lanes = all;
    lanes.take_left(HEAD);
    for i in 0..bars {
        let x = lanes.x + lanes.w * i as f32 / bars as f32;
        ui.p.vline(x, lanes.y, lanes.bottom(), hair, theme::EDGE.alpha(0.35));
    }
    playhead(&mut ui.p, lanes, lanes.x + lanes.w * 0.5313, 72.0);
}

fn track_head(ui: &mut Ui, r: Rect, i: usize, t: &Track, s: &mut State) {
    let h = theme::track_hue(t.hue);
    let on = i == s.selected;
    let resp = ui.interact(ui.id(("track", i)), r, Sense::CLICK);
    if resp.clicked {
        s.selected = i;
    }
    ui.context_menu(&resp, |m| {
        m.item_with(Icon::Pencil, "Rename", "enter");
        m.item_with(Icon::Duplicate, "Duplicate", "cmd+d");
        m.submenu("Send to", |m| {
            m.heading("Returns");
            for (k, name) in ["Long hall", "Tape echo", "Cassette in a jar"]
                .into_iter()
                .enumerate()
            {
                let hue = Some(theme::track_hue(k + 6));
                m.row(MenuRow {
                    text: name,
                    hue,
                    ..Default::default()
                });
            }
            m.separator();
            m.item_with(Icon::Plus, "New return", "");
        });
        m.check("Record from input", i == 3);
        m.separator();
        m.item_with(Icon::Scissors, "Freeze and splice", "cmd+shift+f");
        m.row(MenuRow {
            text: "Unfreeze",
            disabled: true,
            ..Default::default()
        });
        m.separator();
        m.item_with(Icon::Trash, "Delete track", "backspace");
    });
    if on {
        ui.p.fill(r, 0.0, h.base.alpha(0.07));
        ui.p.fill(rect(r.x, r.y, 2.0, r.h), 0.0, h.base);
    }
    let mut x = r.inset_xy(14.0, 0.0);
    x.take_right(2.0);
    let icon = x.take_left(28.0);
    ui.p.icon(t.icon, vec2(icon.x + 9.0, r.y + 28.0), 18.0, h.base);
    let m = x.take_right(7.0).inset_xy(0.0, 7.0);
    let l = Level {
        peak: t.level,
        rms: t.level * 0.6,
    };
    Meter::new(("track", i)).hue(h).show(
        ui,
        m,
        &[
            l,
            Level {
                peak: l.peak * 0.8,
                rms: l.rms * 0.8,
            },
        ],
    );
    x.take_right(10.0);
    let (name, tools) = (x, x);
    let st = if on {
        theme::strong()
    } else {
        theme::strong().color(theme::BONE.alpha(0.85))
    };
    let name = rect(name.x, r.y + 19.0, name.w, 18.0);
    ui.p.text_in(name, Align::Left, t.name, &st);
    let mut row = rect(tools.x, r.y + 46.0, tools.w, 20.0).flow_x(4.0);
    for (k, label) in ["M", "S"].into_iter().enumerate() {
        let solo = k == 1 && i == 3;
        Button::new(label)
            .id((label, i))
            .framed()
            .on(solo)
            .hue(h)
            .show(ui, row.next(22.0));
    }
    row.skip(4.0);
    let v = &mut s.faders[i];
    Slider::new("")
        .id(("volume", i))
        .range(ValueRange::FADER)
        .unit(Unit::Db)
        .hue(h)
        .show(ui, row.rest(), v);
}

fn clips(ui: &mut Ui, r: Rect, i: usize, t: &Track, s: &State) {
    let h = theme::track_hue(t.hue);
    let spans: &[(f32, f32, &str)] = match i {
        0 => &[
            (0.0, 0.25, "Pans"),
            (0.25, 0.25, "Pans"),
            (0.5, 0.375, "Pans, louder"),
        ],
        1 => &[
            (0.125, 0.25, "Motif"),
            (0.375, 0.25, "Motif, turned"),
            (0.75, 0.25, "Motif"),
        ],
        2 => &[(0.25, 0.5, "Swell")],
        3 => &[(0.3125, 0.21, "Take 4"), (0.5625, 0.3, "Take 6")],
        _ => &[(0.0, 1.0, "Side B")],
    };
    let hair = ui.p.hair();
    for (k, (a, len, name)) in spans.iter().enumerate() {
        let c = rect(r.x + r.w * a, r.y, r.w * len - 1.0, r.h);
        let on = i == 1 && k == 1;
        let edge = if on { theme::BONE } else { h.dim.alpha(0.8) };
        ui.p.plate(
            c,
            theme::R_CONTROL,
            h.ink.alpha(0.72),
            if on { 1.0 } else { hair },
            edge,
        );
        let mut body = c.inset_xy(1.0, 2.0);
        let head = body.take_top(13.0);
        let st = theme::small().size(theme::T_TINY).color(h.base);
        ui.p.text_in(head.inset_xy(5.0, 0.0), Align::Left, name, &st);
        if i == 1 {
            notes(ui, body.inset_xy(3.0, 3.0), h, k as u32);
        } else {
            let w = &s.waves[[0, 0, 2, 3, 2][i]];
            let n = (w.len() as f32 * len * 1.0) as usize;
            let k = if i == 4 { 0.12 } else { 1.0 };
            let body = body.centered(body.w, body.h * k);
            ui.p.with_glow(0.35, |p| p.wave(body, &w[..n], h.base.alpha(0.8), h.bright));
        }
    }
}

fn notes(ui: &mut Ui, r: Rect, h: Hue, seed: u32) {
    let mut n = Noise::new(seed + 11);
    let steps = 32;
    for i in 0..steps {
        if n.unit() < 0.42 {
            continue;
        }
        let pitch = (n.unit() * 9.0).floor() / 9.0;
        let v = 0.45 + 0.55 * n.unit();
        let w = r.w / steps as f32;
        let len = if n.unit() > 0.7 { 2.6 } else { 0.85 };
        let c = rect(
            r.x + w * i as f32,
            r.y + pitch * (r.h - 2.5),
            (w * len).min(r.right() - r.x - w * i as f32),
            2.5,
        );
        ui.p.with_glow(0.5 * v, |p| {
            p.fill(c, 1.0, h.base.mix(h.bright, v * 0.6).alpha(v))
        });
    }
}

/// One device of the rack.
struct Device {
    name: &'static str,
    preset: &'static str,
    width: f32,
    knobs: &'static [&'static str],
}

const TIPS: [&str; 6] = [
    "How hard it is hit.",
    "From a thimble to a bathtub. Bigger rings lower and longer.",
    "How much of the high ringing survives.",
    "How long it rings before it is still.",
    "Cracks in the glass: partials drift apart and buzz.",
    "Spreads the partials between left and right.",
];

const DEVICES: [Device; 3] = [
    Device {
        name: "Struck glass",
        preset: "Wine at 2 am",
        width: 0.42,
        knobs: &["Strike", "Size", "Bright", "Decay", "Damage", "Spread"],
    },
    Device {
        name: "Tin roof",
        preset: "Light rain",
        width: 0.27,
        knobs: &["Drive", "Tone", "Bias"],
    },
    Device {
        name: "Long hall",
        preset: "No people",
        width: 0.31,
        knobs: &["Length", "Damping", "Mix"],
    },
];

fn rack(ui: &mut Ui, r: Rect, s: &mut State) {
    let h = theme::track_hue(1);
    let gap = 36.0;
    let room = r.w - gap * 2.0 - 40.0;
    let mut x = r.x + 20.0;
    let mut r = r;
    r.take_top(20.0);
    let y = r.y + r.h * 0.52;
    let t = ui.time() as f32;
    let sig = fake::tone(300, 5.0, 0.5, t * 2.0);
    // Between the devices the signal runs in the open.
    let mut ends = vec![r.x - 4.0];
    let mut plates = Vec::new();
    for d in &DEVICES {
        let p = rect(x, r.y, room * d.width, r.h);
        ends.extend([p.x, p.right()]);
        plates.push(p);
        x = p.right() + gap;
    }
    ends.push(r.right() + 16.0);
    let mut at = 0;
    for (i, (d, p)) in DEVICES.iter().zip(&plates).enumerate() {
        let plate = ui.interact(ui.id(("device", i)), *p, Sense::CLICK);
        if plate.double_clicked && i == 0 {
            s.diver.dive(ui.p.to_window().apply_rect(*p));
            s.inside = true;
        }
        device(ui, *p, d, h, y, &mut s.knobs[at..], i);
        at += d.knobs.len();
    }
    for i in 0..=DEVICES.len() {
        let (a, b) = (vec2(ends[i * 2], y), vec2(ends[i * 2 + 1], y));
        let kind = if i == 0 {
            CableKind::Poly
        } else {
            CableKind::Mono
        };
        Cable::new(a, b, h)
            .kind(kind)
            .signal(&sig)
            .swing(6.0)
            .width(2.0)
            .draw(&mut ui.p);
        if i > 0 {
            jack(&mut ui.p, a, 5.0, h, true, 0.5);
        }
        if i < DEVICES.len() {
            jack(&mut ui.p, b, 5.0, h, true, 0.5);
        }
    }
}

fn device(ui: &mut Ui, r: Rect, d: &Device, h: Hue, y: f32, knobs: &mut [f32], i: usize) {
    let hair = ui.p.hair();
    ui.p.fill(r, theme::R_PLATE, theme::PLATE.alpha(0.55));
    beneath(ui, r, 0.5, |ui| wiring(ui, r, WIRING[i], y, h));
    // The plate over it: glass, a little denser where the lettering is.
    let mut inner = r;
    let head = inner.take_top(40.0);
    ui.p.plate(
        r,
        theme::R_PLATE,
        theme::PLATE_HI.alpha(0.22),
        hair.max(0.75),
        theme::BONE_FAINT.alpha(0.75),
    );
    let mut x = head.inset_xy(14.0, 0.0);
    let power = x.take_left(20.0);
    ui.p.with_glow(0.5, |p| {
        p.icon(
            Icon::Power,
            vec2(power.x + 6.0, power.center().y),
            14.0,
            h.base,
        )
    });
    x.take_left(4.0);
    let w = ui.p.text_in(x, Align::Left, d.name, &theme::strong());
    x.take_left(w + 10.0);
    ui.p.text_in(x, Align::Left, d.preset, &theme::small());
    ui.p.icon(
        Icon::DiveIn,
        vec2(x.right() - 6.0, x.center().y),
        14.0,
        theme::BONE_DIM,
    );
    ui.p.hline(
        r.x + 14.0,
        r.right() - 14.0,
        head.bottom(),
        hair,
        theme::EDGE,
    );

    let n = d.knobs.len();
    let columns = 3;
    let rows = n.div_ceil(columns);
    let foot = inner.take_bottom(if rows == 1 { 176.0 } else { 0.0 });
    if foot.h > 0.0 {
        display(ui, foot.inset_xy(14.0, 14.0), h, i);
    }
    let mut knob_area = inner.inset_xy(10.0, 0.0);
    if rows == 2 {
        let view = knob_area.take_right(knob_area.w * 0.42);
        display(
            ui,
            rect(view.x + 8.0, view.y + 14.0, view.w - 12.0, view.h - 28.0),
            h,
            i,
        );
    }
    for (k, name) in d.knobs.iter().enumerate() {
        let cell = knob_area.grid(columns, rows, 0.0, k);
        let size = if rows == 1 { 56.0 } else { 60.0 };
        let c = cell.centered(size, size + 16.0);
        // Clear glass behind a control, so the wiring never fights it.
        let well = vec2(c.center().x, c.y + size * 0.5);
        let clear = Paint::radial(
            theme::PLATE.alpha(1.8),
            theme::PLATE.alpha(0.0),
            size * 0.82,
        );
        ui.p.circle(well, size * 0.82, clear);
        let tw = ui.p.text_width(name, &theme::engraved()) + 12.0;
        let label = Rect::from_center(vec2(c.center().x, c.bottom() - 6.0), tw, 15.0);
        ui.p.fill(label, 7.5, theme::PLATE.alpha(0.8));
        let mut k_ = Knob::new(name).id((i, k)).hue(h);
        if (i, k) == (0, 2) {
            k_ = k_
                .modulated((knobs[k] - 0.25).max(0.0))
                .mod_range(knobs[k] - 0.3, knobs[k] + 0.12);
        }
        k_.tip(TIPS[k]).show(ui, c, &mut knobs[k]);
    }
}

fn display(ui: &mut Ui, r: Rect, h: Hue, i: usize) {
    let hair = ui.p.hair();
    ui.p.plate(
        r,
        theme::R_CONTROL,
        theme::FILM.alpha(0.94),
        hair,
        theme::EDGE,
    );
    let s = r.inset(10.0);
    let t = ui.time() as f32;
    match i {
        0 => {
            // Partials of the glass, ringing out.
            let mut n = Noise::new(9);
            for k in 0..22 {
                let x = s.x + s.w * ((k as f32 + 0.5) / 22.0).powf(0.9);
                let a = (-(k as f32) * 0.09).exp() * (0.35 + 0.65 * n.unit());
                let top = s.bottom() - s.h * a;
                let stroke = Stroke::new(1.5, h.bright).to(h.base.alpha(0.15));
                ui.p.with_glow(0.8 * a, |p| {
                    p.line(vec2(x, top), vec2(x, s.bottom()), stroke)
                });
                ui.p.with_glow(1.0, |p| p.circle(vec2(x, top), 1.75, h.bright));
            }
            caption(&mut ui.p, r, Align::Right, "Partials");
        }
        1 => {
            scope_grid(&mut ui.p, s);
            let sig = fake::tone(900, 6.0, 0.78, t * 0.4);
            let from = trigger(&sig);
            scope(&mut ui.p, s, &sig[from..from + 450], h);
            caption(&mut ui.p, r, Align::Right, "Out");
        }
        _ => {
            let mut n = Noise::new(21);
            let cols: Vec<[f32; 2]> = (0..700)
                .map(|k| {
                    let t = k as f32 / 700.0;
                    let v = (-t * 4.2).exp() * (0.3 + 0.7 * n.unit());
                    [-v, v]
                })
                .collect();
            ui.p.with_glow(0.5, |p| p.wave(s, &cols, h.base.alpha(0.75), h.bright));
            caption(&mut ui.p, r, Align::Right, "Tail");
        }
    }
}

/// The patch beneath a faceplate, laid out in the gaps between controls:
/// `(x, y, icon)` in the plate's proportions, then pairs to connect.
type Wiring = (&'static [(f32, f32, Icon)], &'static [(usize, usize)]);

const WIRING: [Wiring; 3] = [
    (
        &[
            (0.11, 0.53, Icon::Noise),
            (0.205, 0.30, Icon::Envelope),
            (0.30, 0.53, Icon::Sine),
            (0.395, 0.30, Icon::Steps),
            (0.395, 0.755, Icon::Capacitor),
            (0.495, 0.53, Icon::Mixer),
            (0.205, 0.755, Icon::Diode),
        ],
        &[
            (0, 1),
            (0, 6),
            (1, 2),
            (6, 2),
            (2, 3),
            (2, 4),
            (3, 5),
            (4, 5),
        ],
    ),
    (
        &[
            (0.345, 0.20, Icon::Capacitor),
            (0.345, 0.355, Icon::Diode),
            (0.665, 0.275, Icon::Mixer),
        ],
        &[(0, 2), (1, 2)],
    ),
    (
        &[
            (0.345, 0.275, Icon::Clock),
            (0.665, 0.20, Icon::Sine),
            (0.665, 0.355, Icon::Loop),
        ],
        &[(0, 1), (0, 2)],
    ),
];

fn wiring(ui: &mut Ui, r: Rect, (nodes, wires): Wiring, y: f32, h: Hue) {
    let sig = fake::tone(240, 9.0, 0.4, nodes.len() as f32 * 0.3 + ui.time() as f32);
    let boxes: Vec<Rect> = nodes
        .iter()
        .map(|(u, v, _)| Rect::from_center(r.at(*u, *v), 40.0, 26.0))
        .collect();
    let left = |b: &Rect| vec2(b.x, b.center().y);
    let right = |b: &Rect| vec2(b.right(), b.center().y);
    let wire = |ui: &mut Ui, a: Vec2, b: Vec2, k: usize| {
        let kind = [CableKind::Mono, CableKind::Poly][k % 2];
        Cable::new(a, b, h)
            .kind(kind)
            .signal(&sig)
            .swing(5.0)
            .width(1.25)
            .draw(&mut ui.p);
    };
    for (k, b) in boxes.iter().enumerate() {
        if wires.iter().all(|w| w.1 != k) {
            wire(ui, vec2(r.x, y), left(b), 1);
        }
        if wires.iter().all(|w| w.0 != k) {
            wire(ui, right(b), vec2(r.right(), y), 0);
        }
    }
    for (k, (a, b)) in wires.iter().enumerate() {
        wire(ui, right(&boxes[*a]), left(&boxes[*b]), k);
    }
    for (b, (_, _, icon)) in boxes.iter().zip(nodes) {
        ui.p.plate(*b, 4.0, theme::PLATE, 1.0, theme::BONE_DIM);
        ui.p.icon(*icon, b.center(), 15.0, theme::BONE);
    }
}
