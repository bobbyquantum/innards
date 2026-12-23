use innards_ui::widgets::*;
use innards_ui::*;

use crate::{block, page};

pub struct State {
    pub knobs: [f32; 12],
    pub faders: [f32; 5],
    pub sliders: [f32; 4],
    pub range: (f32, f32),
    pub xy: (f32, f32),
    pub mode: usize,
    pub tool: usize,
    pub tab: usize,
    pub wave: usize,
    pub toggles: [bool; 4],
    pub name: String,
    pub search: String,
    pub tempo: f32,
    pub transpose: f32,
    pub hue: f32,
    pub steps: Vec<f32>,
    pub pan_steps: Vec<f32>,
    pub curve: Vec<CurvePoint>,
    pub env: Adsr,
    pub open: [bool; 2],
    pub row: usize,
}

impl Default for State {
    fn default() -> Self {
        let steps = [
            0.9, 0.0, 0.35, 0.5, 0.75, 0.2, 0.0, 0.6, 1.0, 0.0, 0.42, 0.3, 0.66, 0.0, 0.8, 0.25,
        ];
        let pan = [0.0, 0.4, -0.3, 0.8, 0.2, -0.7, 0.0, 0.5];
        Self {
            knobs: [
                1240.0, 0.42, 6.0, -0.35, 0.62, 3.0, 0.5, 0.2, 0.8, 0.35, 0.66, 0.5,
            ],
            faders: [-3.2, -8.5, 0.0, -14.0, -1.5],
            sliders: [0.62, 0.28, -0.3, 420.0],
            range: (0.22, 0.71),
            xy: (0.64, 0.38),
            mode: 1,
            tool: 0,
            tab: 0,
            wave: 1,
            toggles: [true, false, true, false],
            name: "Glass harmonica".into(),
            search: String::new(),
            tempo: 128.0,
            transpose: -5.0,
            hue: theme::TRACK_HUES[0],
            steps: steps.to_vec(),
            pan_steps: pan.to_vec(),
            curve: vec![
                CurvePoint::new(0.0, 0.05, 0.45),
                CurvePoint::new(0.28, 0.92, -0.4),
                CurvePoint::new(0.6, 0.35, 0.0),
                CurvePoint::new(1.0, 0.7, 0.0),
            ],
            env: Adsr {
                attack: 0.012,
                decay: 0.34,
                sustain: 0.55,
                release: 0.9,
            },
            open: [true, true],
            row: 3,
        }
    }
}

pub fn sheet(ui: &mut Ui, w: Rect, s: &mut State) {
    let r = page(
        ui,
        w,
        "3",
        "Controls",
        "Every one with cursor, tooltip, keyboard and undo gesture",
    );
    let gap = 40.0;
    let a = r.col(0, 3, gap);
    let b = r.col(1, 3, gap);
    let c = r.col(2, 3, gap);
    left(ui, a, s);
    middle(ui, b, s);
    right(ui, c, s);
}

fn left(ui: &mut Ui, r: Rect, s: &mut State) {
    let mut r = r;
    let h = theme::track_hue(0);
    let k = block(ui, r.take_top(188.0), "Knobs");
    let mut row = k.flow_x(0.0);
    let cell = k.w / 6.0;
    let mut knob = |ui: &mut Ui, k: Knob, v: &mut f32| {
        let c = row.next(cell);
        k.show(ui, rect(c.center().x - 24.0, c.y, 48.0, 64.0), v);
    };
    let [k0, k1, k2, k3, k4, k5, rest @ ..] = &mut s.knobs;
    let log = ValueRange::log(20.0, 20_000.0);
    knob(
        ui,
        Knob::new("Bright")
            .range(log)
            .unit(Unit::Hz)
            .default(1000.0)
            .hue(h)
            .modulated(3600.0)
            .mod_range(500.0, 5200.0)
            .tip("How bright the tone is: the filter's cutoff frequency."),
        k0,
    );
    knob(ui, Knob::new("Reso").hue(h).tip("Rings at the cutoff."), k1);
    let db = ValueRange::linear(0.0, 24.0);
    knob(
        ui,
        Knob::new("Drive")
            .range(db)
            .unit(Unit::Db)
            .hue(h)
            .show_value(),
        k2,
    );
    knob(
        ui,
        Knob::new("Pan")
            .range(ValueRange::BIPOLAR)
            .unit(Unit::Pan)
            .hue(h),
        k3,
    );
    knob(ui, Knob::new("Mix").hue(theme::track_hue(1)), k4);
    let voices = ValueRange::stepped(1.0, 8.0, 1.0);
    knob(
        ui,
        Knob::new("Voices")
            .range(voices)
            .unit(Unit::None)
            .hue(theme::NEUTRAL),
        k5,
    );
    let mut k = k;
    k.take_top(84.0);
    let sizes = [96.0, 64.0, 40.0, 32.0, 28.0, 24.0];
    let mut x = k.x + 4.0;
    for (i, (v, d)) in rest.iter_mut().zip(sizes).enumerate() {
        let r = rect(x, k.y + (92.0 - d) * 0.5, d, d);
        Knob::new("")
            .id(("size", i))
            .hue(theme::track_hue(i))
            .show(ui, r, v);
        x += d + 14.0;
    }

    r.take_top(28.0);
    let mut k = block(ui, r.take_top(180.0), "Buttons");
    let mut row = k.take_top(28.0).flow_x(8.0);
    let mut button = |ui: &mut Ui, b: Button| {
        let w = b.width(ui, 28.0);
        b.show(ui, row.next(w))
    };
    button(ui, Button::new("Add track").with_icon(Icon::Plus).primary());
    button(ui, Button::new("Export").with_icon(Icon::Export));
    button(ui, Button::new("Presets").menu_arrow());
    button(ui, Button::new("Cancel").ghost());
    button(ui, Button::new("Freeze").enabled(false));
    k.take_top(12.0);
    let line = k.take_top(28.0);
    let mut row = line.flow_x(4.0);
    for (i, icon) in [
        Icon::Rewind,
        Icon::Play,
        Icon::Record,
        Icon::Loop,
        Icon::Metronome,
    ]
    .into_iter()
    .enumerate()
    {
        let on = i == 2 || i == 3;
        let mut b = Button::icon(icon).id(("transport", i)).on(on);
        if i == 2 {
            b = b.solid().hue(theme::DYE_HUE);
        }
        b.show(ui, row.next(32.0));
    }
    row.skip(12.0);
    for (i, (t, hue)) in [("M", None), ("S", Some(theme::track_hue(1))), ("Arm", None)]
        .into_iter()
        .enumerate()
    {
        let mut b = Button::new(t).id(("strip", i)).framed().on(i == 1);
        if let Some(h) = hue {
            b = b.hue(h).solid();
        }
        b.show(ui, row.next(if i == 2 { 40.0 } else { 28.0 }));
    }
    k.take_top(12.0);
    let mut row = k.take_top(28.0).flow_x(12.0);
    let modes = ["Mono", "Poly", "Legato"];
    Segmented::new("mode").show(ui, row.next(186.0), &mut s.mode, &modes);
    let tools = [
        (Icon::Pointer, "Select"),
        (Icon::Pencil, "Draw"),
        (Icon::Scissors, "Split"),
        (Icon::Eraser, "Erase"),
    ];
    Segmented::new("tool").show(ui, row.next(140.0), &mut s.tool, &tools);
    k.take_top(12.0);
    let mut row = k.take_top(24.0).flow_x(18.0);
    for (i, name) in ["Limiter", "Oversample", "Auto gain"].iter().enumerate() {
        Switch::new(name).show(ui, row.next(98.0 + i as f32 * 10.0), &mut s.toggles[i]);
    }

    r.take_top(28.0);
    let mut k = block(ui, r, "Text and numbers");
    let mut row = k.take_top(28.0).flow_x(8.0);
    TextField::new("name").show(ui, row.next(200.0), &mut s.name);
    TextField::search("search")
        .placeholder("Search presets")
        .show(ui, row.rest(), &mut s.search);
    k.take_top(12.0);
    let mut row = k.take_top(28.0).flow_x(8.0);
    Dropdown::new("Waveform").icon(Icon::Saw).hue(h).show(
        ui,
        row.next(132.0),
        &mut s.wave,
        &["Sine", "Sawtooth", "Pulse", "Noise"],
    );
    let bpm = ValueRange::linear(20.0, 300.0);
    NumberField::new("Tempo")
        .range(bpm)
        .unit(Unit::Bpm)
        .show(ui, row.next(76.0), &mut s.tempo);
    let semis = ValueRange::stepped(-24.0, 24.0, 1.0);
    NumberField::new("Transpose")
        .range(semis)
        .unit(Unit::Semitones)
        .show(ui, row.next(64.0), &mut s.transpose);
    k.take_top(12.0);
    let mut row = k.take_top(CHIP_H).flow_x(6.0);
    for (i, t) in ["warm", "analog", "slow attack", "wide"]
        .into_iter()
        .enumerate()
    {
        let mut c = Chip::new(t).selected(i == 1);
        if i == 3 {
            c = c.removable();
        }
        let w = c.width(ui);
        c.show(ui, row.next(w));
    }
    k.take_top(18.0);
    HuePicker::new("hue").show(ui, k.take_top(50.0), &mut s.hue);
}

fn middle(ui: &mut Ui, r: Rect, s: &mut State) {
    let mut r = r;
    let k = block(ui, r.take_top(300.0), "Faders and meters");
    let cell = k.w / 5.0;
    let mut row = k.flow_x(0.0);
    for (i, v) in s.faders.iter_mut().enumerate() {
        let mut c = row.next(cell);
        let master = i == 4;
        let h = if master {
            theme::NEUTRAL
        } else {
            theme::track_hue(i)
        };
        let name = ["Drums", "Bass", "Choir", "Dust", "Master"][i];
        let st = theme::small().color(if master { theme::BONE } else { h.base });
        let label = c.take_bottom(16.0);
        ui.p.text_in(label, Align::Center, name, &st);
        c.take_bottom(10.0);
        let f = rect(c.x, c.y, 48.0, c.h);
        Fader::new(name).hue(h).show(ui, f, v);
        let t = Fader::travel(f);
        let level = [0.78, 0.42, 0.55, 0.11, 0.92][i];
        let m = rect(c.x + 54.0, t.y, 9.0, t.h);
        let l = Level {
            peak: level,
            rms: level * 0.55,
        };
        let r2 = Level {
            peak: level * 0.86,
            rms: level * 0.5,
        };
        let mut meter = Meter::new(name).hue(h);
        if master {
            meter = meter.graded();
        }
        meter.show(ui, m, &[l, r2]);
    }

    r.take_top(28.0);
    let k = block(ui, r.take_top(196.0), "Plane and lines");
    let (pad, lines) = k.split_x(0.42, 24.0);
    let (x, y) = &mut s.xy;
    XyPad::new("Air", "Body").hue(theme::track_hue(2)).show(
        ui,
        pad.centered(pad.w, pad.w.min(pad.h)),
        x,
        y,
    );
    let mut l = lines;
    let [a, b, c, _] = &mut s.sliders;
    Slider::new("Width")
        .hue(theme::track_hue(0))
        .show(ui, l.take_top(34.0), a);
    l.take_top(4.0);
    Slider::new("Tape age")
        .hue(theme::track_hue(0))
        .show(ui, l.take_top(34.0), b);
    l.take_top(4.0);
    Slider::new("Tilt")
        .range(ValueRange::BIPOLAR)
        .hue(theme::track_hue(0))
        .show(ui, l.take_top(34.0), c);
    l.take_top(4.0);
    let (lo, hi) = &mut s.range;
    RangeSlider::new("Velocity")
        .hue(theme::track_hue(4))
        .show(ui, l.take_top(34.0), lo, hi);

    r.take_top(28.0);
    let mut k = block(ui, r, "Tree");
    Tabs::new("tabs").show(
        ui,
        k.take_top(28.0),
        &mut s.tab,
        &["Library", "Project", "Splices"],
    );
    k.take_top(8.0);
    let rows: [(&str, usize, Option<usize>, Icon, &str); 6] = [
        ("Instruments", 0, Some(0), Icon::Folder, "24"),
        ("Struck", 1, Some(1), Icon::Folder, "7"),
        ("Glass harmonica", 2, None, Icon::Waveform, "2:14"),
        ("Bowed saw", 2, None, Icon::Waveform, "0:48"),
        ("Rust percussion", 2, None, Icon::Waveform, "1:02"),
        ("Voices", 1, None, Icon::Folder, "11"),
    ];
    for (i, (name, depth, open, icon, detail)) in rows.into_iter().enumerate() {
        let mut row = ListRow::new(name)
            .depth(depth)
            .icon(icon)
            .detail(detail)
            .selected(i == s.row);
        if let Some(o) = open {
            row = row.expanded(s.open[o]);
        }
        if i == s.row {
            row = row.hue(theme::track_hue(3));
        }
        if row.show(ui, k.take_top(24.0)).response.clicked {
            s.row = i;
        }
    }
}

fn right(ui: &mut Ui, r: Rect, s: &mut State) {
    let mut r = r;
    let mut k = block(ui, r.take_top(300.0), "Shapes");
    let env = k.take_top(122.0);
    AdsrEditor::new("env")
        .hue(theme::track_hue(0))
        .level(Some(0.55))
        .show(ui, env, &mut s.env);
    k.take_top(12.0);
    CurveEditor::new("curve")
        .hue(theme::track_hue(3))
        .playhead(Some(0.42))
        .show(ui, k.take_top(122.0), &mut s.curve);
    r.take_top(28.0);
    let mut k = block(ui, r.take_top(196.0), "Steps");
    StepBars::new("steps")
        .hue(theme::track_hue(1))
        .current(Some(8))
        .show(ui, k.take_top(84.0), &mut s.steps);
    k.take_top(12.0);
    StepBars::new("pan steps")
        .bipolar()
        .hue(theme::track_hue(5))
        .show(ui, k.take_top(60.0), &mut s.pan_steps);
    r.take_top(28.0);
    let mut k = block(ui, r, "Keys, progress");
    let held = [(55, 0.9), (60, 0.7), (63, 0.8), (67, 0.4)];
    Piano::new("keys")
        .range(48, 72)
        .hue(theme::track_hue(0))
        .held(&held)
        .show(ui, k.take_top(92.0));
    k.take_top(20.0);
    progress(ui, k.take_top(6.0), Some(0.64), theme::track_hue(0));
    k.take_top(12.0);
    let line = k.take_top(16.0);
    ui.p.text_in(line, Align::Left, "Reading 214 samples", &theme::small());
    let n = theme::number();
    ui.p.text_in(line, Align::Right, "64 %", &n);
}
