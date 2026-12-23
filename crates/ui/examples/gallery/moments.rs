//! Things that only show while something happens.

use innards_ui::widgets::*;
use innards_ui::*;

use crate::fake::Noise;
use crate::{block, page};

pub struct State {
    material: usize,
    name: String,
    cutoff: f32,
    width: f32,
    keys: Axis,
    time: Axis,
    toasted: bool,
}

impl Default for State {
    fn default() -> Self {
        let mut keys = Axis::new(12.0, 4.0, 40.0);
        keys.start = 47.0;
        Self {
            material: 0,
            name: "Rain on a tin roof".into(),
            cutoff: 640.0,
            width: 190.0,
            keys,
            time: Axis::new(48.0, 4.0, 400.0),
            toasted: false,
        }
    }
}

const SOUNDS: [&str; 14] = [
    "Bowl, small",
    "Bowl, large",
    "Spoon on glass",
    "Radiator",
    "Lift door",
    "Rain gutter",
    "Bicycle spokes",
    "Oven rack",
    "Bottle, half full",
    "Bottle, empty",
    "Fence",
    "Music box",
    "Saw blade",
    "Typewriter",
];

pub fn sheet(ui: &mut Ui, w: Rect, s: &mut State) {
    if !std::mem::replace(&mut s.toasted, true) {
        ui.toast(Toast::new("Exported 3:42 to Rain on a tin roof.wav").kind(ToastKind::Ok));
        ui.toast(Toast::new("The microphone was unplugged").kind(ToastKind::Warning));
    }
    let r = page(
        ui,
        w,
        "5",
        "Moments",
        "What shows only while you do something",
    );
    let (top, bottom) = r.split_y(0.42, 28.0);
    let gap = 40.0;
    inputs(ui, top.col(0, 3, gap), s);
    empty(ui, top.col(1, 3, gap));
    roll(ui, top.col(2, 3, gap), s);
    browser(ui, bottom, s);
}

fn inputs(ui: &mut Ui, r: Rect, s: &mut State) {
    let mut k = block(ui, r, "Asking");
    let line = k.take_top(20.0);
    breadcrumbs(ui, line, &["Rain on a tin roof", "Struck glass", "Damage"]);
    k.take_top(14.0);
    let field = k.take_top(28.0);
    ui.name("File name", field);
    TextField::new("file").show(ui, field, &mut s.name);
    k.take_top(12.0);
    let mut row = k.take_top(66.0);
    let knob = row.take_right(56.0);
    Knob::new("Bright")
        .range(ValueRange::log(20.0, 20_000.0))
        .unit(Unit::Hz)
        .hue(theme::track_hue(0))
        .tip("How bright the tone is: the filter's cutoff frequency.")
        .show(ui, rect(knob.x + 4.0, knob.y, 48.0, 64.0), &mut s.cutoff);
    row.take_right(16.0);
    let drop = row.take_top(28.0);
    let items = [
        "Wine glass",
        "Bone china",
        "Cast iron",
        "Bell bronze",
        "Ice",
    ];
    Dropdown::new("Material").show(ui, drop, &mut s.material, &items);
}

fn empty(ui: &mut Ui, r: Rect) {
    let k = block(ui, r, "Nothing yet");
    panel(&mut ui.p, k);
    let text = "This track is silent. Drop a sample here or play something in.";
    empty_state(ui, k, Icon::Waveform, text, "Add an instrument");
}

fn roll(ui: &mut Ui, r: Rect, s: &mut State) {
    let k = block(ui, r, "Vertical keys, one axis for both");
    let mut lanes = k;
    let keys = lanes.take_left(56.0);
    let h = theme::track_hue(4);
    let held = [(55u8, 0.8f32), (62, 0.6)];
    Piano::new("roll keys")
        .hue(h)
        .held(&held)
        .show_vertical(ui, keys, &s.keys);
    ui.clip(lanes, 0.0, |ui| {
        ui.p.fill(lanes, 0.0, theme::FILM);
        let hair = ui.p.hair();
        for n in 40..80u8 {
            let y = lanes.bottom() - s.keys.px(n as f64);
            let row = rect(
                lanes.x,
                y - s.keys.scale as f32,
                lanes.w,
                s.keys.scale as f32,
            );
            if !is_black(n) {
                ui.p.fill(row, 0.0, theme::BONE.alpha(0.035));
            }
            if n % 12 == 0 {
                ui.p.hline(row.x, row.right(), row.bottom(), hair, theme::BONE_FAINT);
            }
        }
        for beat in 0..12 {
            let x = lanes.x + s.time.px(beat as f64);
            let c = if beat % 4 == 0 {
                theme::EDGE
            } else {
                theme::EDGE.alpha(0.4)
            };
            ui.p.vline(x, lanes.y, lanes.bottom(), hair, c);
        }
        let mut n = Noise::new(3);
        let mut at = 0.0;
        for pitch in [55, 58, 62, 60, 63, 58, 55, 53, 51, 55, 62, 57] {
            let len = if n.unit() > 0.5 { 1.0 } else { 0.5 };
            let y = lanes.bottom() - s.keys.px(pitch as f64 + 1.0);
            let x = lanes.x + s.time.px(at);
            let v = 0.4 + 0.6 * n.unit();
            let c = rect(
                x,
                y + 1.0,
                s.time.scale as f32 * len - 2.0,
                s.keys.scale as f32 - 2.0,
            );
            let fill = h.base.mix(h.bright, v * 0.5).alpha(0.35 + 0.65 * v);
            ui.p.with_glow(0.6 * v, |p| p.fill(c, 2.0, fill));
            at += len as f64;
        }
    });
}

fn browser(ui: &mut Ui, r: Rect, s: &mut State) {
    let k = block(
        ui,
        r,
        "A list to drag from, a plate to drop on, a divider to pull",
    );
    let mut rest = k;
    let left = rest.take_left(s.width + 40.0);
    let gap = rest.take_left(9.0);
    splitter(ui, "browser", gap, &mut s.width, 120.0..=400.0, false);
    list(
        ui,
        ScrollArea::new("sounds"),
        left,
        SOUNDS.len(),
        26.0,
        |ui, i, row| {
            let row = rect(row.x, row.y, row.w - 12.0, row.h);
            let seconds = format!("0:{:02}", 3 + i * 7 % 40);
            let resp = ListRow::new(SOUNDS[i])
                .icon(Icon::Waveform)
                .detail(&seconds)
                .show(ui, row);
            if resp.response.drag_started {
                ui.start_drag(i, SOUNDS[i], theme::track_hue(0));
            }
        },
    );
    let mut pads = rest;
    pads.take_left(24.0);
    for (i, sound) in SOUNDS.iter().take(8).enumerate() {
        let c = pads.grid(4, 2, 12.0, i);
        let d = ui.drop_target::<usize>(i, c);
        let h = theme::track_hue(i);
        let lit = ui.animate_bool(ui.id(("pad", i)), d.over.is_some());
        let edge = theme::EDGE.mix(theme::DYE, lit);
        ui.p.plate(c, theme::R_PLATE, theme::PLATE.alpha(0.7), 1.0, edge);
        let inner = c.inset(14.0);
        let empty = i == 5 || i == 6;
        let st = theme::strong().color(if empty { theme::BONE_DIM } else { theme::BONE });
        let name = if empty { "Empty" } else { sound };
        ui.p.text_in(
            rect(inner.x, inner.y, inner.w, 16.0),
            Align::Left,
            name,
            &st,
        );
        if !empty {
            let w = rect(inner.x, inner.y + 28.0, inner.w, inner.h - 28.0);
            let columns = crate::fake::columns(crate::fake::Kind::Drums, 400, 1.0, i as u32);
            ui.p.with_glow(0.45, |p| p.wave(w, &columns, h.base.alpha(0.8), h.bright));
        }
    }
}
