//! Everything about the selection, beside the canvas.

use std::collections::HashMap;

use innards_dsp::KernelSpec;
use innards_engine::{Curve, Edge, Node, NodeId, NodeKind, ParamSpec, Port, Prim, Unit as E};
use innards_ui::theme;
use innards_ui::widgets::{
    Button, Dial, Dropdown, NumberField, Segmented, SpectrumView, StepBars, TextArea, TextField, TextResponse, TextStatus, Unit, ValueRange, scope_grid, section, spectrum,
};
use innards_ui::{Align, Edit, Icon, Id, Rect, Sense, Tip, Ui, rect, vec2};

use super::actions::{Do, change_knob};
use super::canvas::{draw_trace, read};
use super::{Here, Level, PatchView, edits};
use crate::desk::{Desk, id_of};
use crate::parts::ear::Analyzer;
use crate::parts::nodeface::{self, capital, input_facts, param_range, param_unit};

const WIDTH: f32 = 304.0;

#[derive(Default)]
pub(super) struct Inspector {
    pub open: bool,
    /// The output being looked at, per node.
    chosen: HashMap<NodeId, usize>,
    /// Show the spectrum instead of the wave.
    bands: bool,
    analyzer: Analyzer,
    ear: Option<super::probes::Key>,
    text: Option<(NodeId, String)>,
    /// Text being typed in one of the fields of a knob.
    typing: Option<(Id, String)>,
    /// The section of the front that is open in the list, per device.
    pub(super) front: Option<(u64, usize)>,
}

/// Positions of a stepped knob that can still be named by hand.
const MOST_NAMES: usize = 24;

/// How many positions a stepped knob has.
fn positions(s: &ParamSpec) -> usize {
    (s.max - s.min).round().max(0.0) as usize + 1
}

/// One name for every position; those without one are called by their number.
fn name_all(s: &mut ParamSpec) {
    let (n, from) = (positions(s).min(MOST_NAMES), s.min.round() as i32);
    s.choices.truncate(n);
    s.choices.extend((s.choices.len()..n).map(|i| (from + i as i32).to_string()));
}

impl Inspector {
    /// Text kept in `now` that is edited in a field; returns it once it is
    /// finished and different.
    pub(super) fn entry(&mut self, id: Id, now: &str, show: impl FnOnce(&mut String) -> TextResponse) -> Option<String> {
        let mut text = self.typing.take_if(|t| t.0 == id).map_or(now.to_string(), |t| t.1);
        let resp = show(&mut text);
        if resp.finished() {
            return Some(text.trim().to_string()).filter(|t| t != now && resp.status != TextStatus::Cancelled);
        }
        if text != now {
            self.typing = Some((id, text));
        }
        None
    }

    pub fn width(&self, ui: &mut Ui) -> f32 {
        let w = ui.window().w;
        let full = if w < 900.0 { WIDTH - 40.0 } else { WIDTH };
        (ui.animate_bool(innards_ui::Id::new("patch inspector"), self.open) * full).round()
    }
    pub fn output(&self, id: NodeId) -> usize {
        self.chosen.get(&id).copied().unwrap_or(0)
    }
}

/// Names of the structural modes of a chip, starting at the given number.
fn modes(kind: &str) -> Option<(u32, &'static [&'static str])> {
    Some(match kind {
        "fm4" => (0, &[
            "4 › 3 › 2 › 1", "(3 + 4) › 2 › 1", "4 › 3 › 1, 2 › 1", "4 › 3, 2 › 1", "4 › 1, 2, 3", "(2 + 3 + 4) › 1", "4 › 3, 1, 2",
            "All sound", "4 › (2 + 3) › 1", "4 › 3 › 2, 1", "4 › 3 › (1 + 2)", "Ring: 4 › 2 › 1, 3 › 1",
        ]),
        "chaos" => (0, &["Rössler, growling", "Lorenz, rumbling", "Duffing, gritty", "Double scroll, torn"]),
        "string" => (0, &["Guitar body", "Bass body", "Small and bright", "Metal resonator"]),
        "bow" => (0, &["Cello", "Double bass", "Violin", "Metal resonator"]),
        "epiano" => (0, &["Tines", "Reeds"]),
        "slicer" => (0, &["Whole slice", "While held", "Repeats while held", "Plays on"]),
        "granular" => (0, &["Grains of the sample", "Grains of the input"]),
        "singer" | "words" => (0, &["Live", "Looks ahead"]),
        "autotune" => (0, &["Any voice", "Voice above C3"]),
        "harmony" => (0, &["Any voice", "Voice above C3"]),
        "pitch.track" => (0, &["Voice", "High and fast", "Bass"]),
        "pitch.shift" => (0, &["Balanced", "Tight", "Smooth"]),
        "eqband" => (0, &["Bell", "Low shelf", "High shelf", "Low cut", "High cut"]),
        "eq8" => (0, &["Gentle cuts, 12 dB an octave", "Steep cuts, 24 dB an octave", "Very steep cuts, 48 dB an octave"]),
        "limiter" => (0, &["Looks 4 ms ahead", "Looks 1.5 ms ahead, quicker", "Looks 8 ms ahead, cleaner"]),
        "allpass" => (1, &[
            "1 stage", "2 stages, one notch", "3 stages", "4 stages, two notches", "5 stages", "6 stages, three notches", "7 stages",
            "8 stages, four notches", "9 stages", "10 stages, five notches", "11 stages", "12 stages, six notches",
        ]),
        "supersaw" => (1, &["1 saw", "2 saws", "3 saws", "4 saws", "5 saws", "6 saws", "7 saws", "8 saws", "9 saws"]),
        _ => return None,
    })
}

/// Words a chip understands in its text, with what the text is called.
fn words(kind: &str) -> Option<(&'static str, &'static [&'static str])> {
    Some(match kind {
        "wavetable" => ("Waves", &[
            "analog", "pwm", "vowels", "choir", "organ", "pipes", "digital", "glass", "growl", "sweep", "bell", "comb", "sync", "fifths", "fold",
            "fm", "bits", "metal", "breath", "reed",
        ]),
        "convolve" => ("Place", &[
            "cathedral", "chapel", "tunnel", "tin can", "forest", "canyon", "cave", "bathroom", "stairwell", "warehouse", "car", "pipe", "underwater",
        ]),
        "quantize" => ("Scale", &["major", "minor", "dorian", "harmonic minor", "minor pentatonic", "blues", "hirajoshi"]),
        "autotune" | "harmony" => ("Scale", &["major", "minor", "dorian", "harmonic minor", "minor pentatonic", "blues"]),
        "singer" | "words" => ("Words", &[]),
        _ => return None,
    })
}

fn takes_sample(kind: &str) -> bool {
    matches!(kind, "sampler" | "slicer" | "granular" | "tapedeck" | "sample.read" | "convolve")
}

/// A running position from top to bottom.
pub(super) struct Column {
    x: f32,
    y: f32,
    w: f32,
}
impl Column {
    pub(super) fn row(&mut self, h: f32) -> Rect {
        let r = rect(self.x, self.y, self.w, h);
        self.y += h;
        r
    }
    pub(super) fn gap(&mut self, h: f32) {
        self.y += h;
    }
    pub(super) fn text(&mut self, ui: &mut Ui, s: &str) {
        let st = theme::small().color(theme::BONE_DIM.mix(theme::BONE, 0.25));
        let h = ui.p.paragraph(rect(self.x, self.y, self.w, 1000.0), Align::Left, s, &st);
        self.y += h;
    }
    pub(super) fn section(&mut self, ui: &mut Ui, title: &str) {
        self.gap(16.0);
        let r = self.row(16.0);
        section(&mut ui.p, r, title);
        self.gap(8.0);
    }
}

impl PatchView {
    pub(super) fn inspect(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, here: &Here, l: &mut Level, todo: &mut Vec<Do>) {
        ui.interact(ui.id("inspector ground"), r, Sense::BLOCK);
        ui.p.fill(r, 0.0, theme::PLATE);
        ui.p.vline(r.x, r.y, r.bottom(), ui.p.hair(), theme::EDGE);
        let node = l.one().and_then(|id| here.patch().node(id).cloned());
        let what = (here.device, here.level, node.as_ref().map(|n| n.id), l.sel.len() > 1);
        ui.clip(r, 0.0, |ui| {
            innards_ui::widgets::ScrollArea::new(("inspector", what)).show(ui, r.inset_xy(1.0, 0.0), |ui, view| {
                let mut c = Column { x: view.x + 16.0, y: view.y + 14.0, w: view.w - 32.0 };
                match &node {
                    Some(n) => self.one_node(ui, desk, &mut c, here, l, n, todo),
                    None if l.sel.len() > 1 => self.many(ui, &mut c, here, l, todo),
                    None => self.whole(ui, desk, &mut c, here, l),
                }
                vec2(view.w, c.y - view.y + 24.0)
            });
        });
    }

    fn whole(&mut self, ui: &mut Ui, desk: &mut Desk, c: &mut Column, here: &Here, l: &Level) {
        let p = here.patch();
        ui.p.text_in(c.row(24.0), Align::Left, &p.name, &theme::title());
        c.gap(4.0);
        let blurb = if p.meta.blurb.is_empty() { "A patch inside this device." } else { &p.meta.blurb };
        c.text(ui, blurb);
        if here.path.is_empty() {
            self.front(ui, desk, c, here);
        }
        c.section(ui, "Inside");
        let count = |f: &dyn Fn(&NodeKind) -> bool| p.nodes.iter().filter(|n| f(&n.kind)).count();
        let rows = [
            ("Parts", l.scene.items.len()),
            ("Cables", l.scene.wires.len()),
            ("Knobs", count(&|k| matches!(k, NodeKind::Prim(Prim::Param(_))))),
            ("Circuits", count(&|k| matches!(k, NodeKind::Prim(Prim::Circuit { .. })))),
            ("Patches inside", count(&|k| matches!(k, NodeKind::Sub(_)))),
        ];
        for (name, n) in rows.into_iter().filter(|r| r.1 > 0) {
            let r = c.row(20.0);
            ui.p.text_in(r, Align::Left, name, &theme::small().color(theme::BONE_DIM));
            ui.p.text_in(r, Align::Right, &n.to_string(), &theme::number());
        }
        if let Some(h) = desk.studio.device(here.device) {
            let r = c.row(20.0);
            ui.p.text_in(r, Align::Left, "Voices sounding", &theme::small().color(theme::BONE_DIM));
            ui.p.text_in(r, Align::Right, &h.sounding_voices().to_string(), &theme::number());
        }
        c.section(ui, "Hands");
        for (key, what) in [
            ("Double-click", "add a part"),
            ("Drag a socket", "connect, or feed from a new part"),
            ("⌥ click", "cut a cable"),
            ("⌥ drop", "a plain cable, nothing added"),
            ("P", "make a knob of an input"),
            ("Double-click a cable", "put a part into it"),
            ("⌥ drag", "copy a part, or move the canvas"),
            ("⌘ G", "group the selection"),
            ("H", "listen to the selected part"),
        ] {
            let r = c.row(21.0);
            let key = ui.hands(key);
            let w = ui.p.text_in(r, Align::Left, &key, &theme::small().color(theme::BONE));
            ui.p.text_in(rect(r.x + w + 8.0, r.y, r.w - w - 8.0, r.h), Align::Left, what, &theme::small().color(theme::BONE_DIM));
        }
    }

    fn many(&mut self, ui: &mut Ui, c: &mut Column, here: &Here, l: &Level, todo: &mut Vec<Do>) {
        ui.p.text_in(c.row(24.0), Align::Left, &format!("{} parts", l.sel.len()), &theme::title());
        c.gap(6.0);
        let p = here.patch();
        let names: Vec<&str> = p.nodes.iter().filter(|n| l.sel.contains(&n.id)).map(|n| n.label.as_str()).take(12).collect();
        c.text(ui, &names.join(", "));
        c.gap(14.0);
        for (icon, name, d) in [
            (Icon::Layers, "Group into a patch", Do::Group),
            (Icon::Duplicate, "Duplicate", Do::Duplicate),
            (Icon::Power, "Switch off or on", Do::Bypass),
            (Icon::Trash, "Delete", Do::Delete),
        ] {
            let r = c.row(28.0);
            if Button::new(name).with_icon(icon).framed().align(Align::Left).show(ui, r).clicked {
                todo.push(d);
            }
            c.gap(6.0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn one_node(&mut self, ui: &mut Ui, desk: &mut Desk, c: &mut Column, here: &Here, l: &mut Level, n: &Node, todo: &mut Vec<Do>) {
        let boundary = here.patch().is_boundary(n.id);
        // Name.
        let head = c.row(30.0);
        ui.p.icon(nodeface::icon(&n.kind), vec2(head.x + 9.0, head.center().y), 16.0, here.hue.base);
        let name = match &n.kind {
            NodeKind::Prim(Prim::Param(s)) => s.name.clone(),
            NodeKind::Input(i) => here.patch().inputs.get(*i).cloned().unwrap_or_default(),
            NodeKind::Output(i) => here.patch().outputs.get(*i).cloned().unwrap_or_default(),
            _ => n.label.clone(),
        };
        let mut text = name.clone();
        let field = rect(head.x + 24.0, head.y + 1.0, head.w - 24.0, 28.0);
        let resp = TextField::new(("node name", n.id)).bare().style(theme::title()).show(ui, field, &mut text);
        if resp.finished() && text.trim() != name {
            todo.push(Do::NameIt(n.id, text));
        }
        let title = nodeface::title(&n.kind);
        if title.to_lowercase() != name.to_lowercase() {
            ui.p.text_in(c.row(16.0), Align::Left, &title, &theme::small().color(here.hue.base));
            c.gap(4.0);
        }
        c.gap(2.0);
        c.text(ui, &nodeface::explain(&n.kind));
        c.gap(12.0);

        // What can be done.
        let bar = c.row(28.0);
        let listening = desk.listening().is_some_and(|t| t.device == here.device && t.path == here.path && t.port.node == n.id);
        let inner = matches!(n.kind, NodeKind::Sub(_) | NodeKind::Prim(Prim::Circuit { .. })) || crate::parts::zones::is_sampler(&n.kind);
        let mut tools: Vec<(Icon, bool, &str, &str, &str, Do)> = Vec::new();
        if n.kind.num_outputs() > 0 {
            tools.push((Icon::Headphones, listening, "Listen here", "Hear this part alone. Nothing is changed in the patch.", "h", Do::ListenSelected));
        }
        if !boundary {
            tools.push((Icon::Power, !n.off, if n.off { "Switch on" } else { "Switch off" }, "While it is off, its first input passes through.", "m", Do::Bypass));
            tools.push((Icon::Link, false, "Swap", "Put another part in its place. Matching cables stay.", "s", Do::Swap));
        }
        if inner {
            tools.push((Icon::DiveIn, false, "Look inside", "Or double-click it.", "cmd+down", Do::DiveSelected));
        }
        if !boundary {
            tools.push((Icon::Duplicate, false, "Duplicate", "", "cmd+d", Do::Duplicate));
            tools.push((Icon::Trash, false, "Delete", "Cables close the gap where they can.", "backspace", Do::Delete));
        }
        let n_tools = tools.len().max(6);
        for (i, (icon, on, name, text, key, d)) in tools.into_iter().enumerate() {
            if Button::icon(icon).framed().on(on).hue(here.hue).tip_key(name, text, key).show(ui, bar.col(i, n_tools, 6.0)).clicked {
                todo.push(d);
            }
        }

        self.picture(ui, desk, c, here, n);
        match &n.kind {
            NodeKind::Prim(Prim::Kernel(k)) => self.config(ui, desk, c, here, n, k),
            NodeKind::Prim(Prim::Param(s)) => self.knob(ui, desk, c, here, s),
            NodeKind::Prim(Prim::Const(v)) => {
                c.section(ui, "Value");
                let mut v = *v;
                let r = c.row(28.0);
                let resp = NumberField::new("Number").range(nodeface::free_range(v)).show(ui, r, &mut v);
                self.turn(desk, here, l, n, nodeface::Turned { input: None, value: v, edit: resp.edit, held: resp.held });
            }
            NodeKind::Prim(Prim::Circuit { oversample, .. }) => {
                c.section(ui, "Precision");
                let steps = [1, 2, 4, 8];
                let mut i = steps.iter().position(|s| s == oversample).unwrap_or(1);
                if Segmented::new("oversampling").hue(here.hue).show(ui, c.row(26.0), &mut i, &["1×", "2×", "4×", "8×"]).edit.changed {
                    here.edit(desk, l, "Oversampling", |p| {
                        if let Some(NodeKind::Prim(Prim::Circuit { oversample, .. })) = p.node_mut(n.id).map(|n| &mut n.kind) {
                            *oversample = steps[i];
                        }
                    });
                }
                c.gap(6.0);
                c.text(ui, "Higher is cleaner when driven hard, and costs more.");
            }
            _ => {}
        }
        self.ports(ui, desk, c, here, l, n, todo);
    }

    /// The chosen output, big.
    fn picture(&mut self, ui: &mut Ui, desk: &Desk, c: &mut Column, here: &Here, n: &Node) {
        let names = edits::outputs(&n.kind);
        // An output of the patch shows what arrives.
        let port = if names.is_empty() {
            here.patch().edge_into(Port { node: n.id, port: 0 }).map(|e| e.from)
        } else {
            Some(Port { node: n.id, port: self.inspector.output(n.id).min(names.len() - 1) })
        };
        let Some(port) = port else { return };
        c.section(ui, "Signal");
        let key = here.tap(port);
        self.probes.want(key, 11.0);
        let r = c.row(112.0);
        ui.p.plate(r, theme::R_CONTROL, theme::FILM, ui.p.hair(), theme::EDGE);
        let trace = self.probes.get(key);
        let sounding = trace.is_some_and(|t| t.sound > 0.5);
        let ins = &mut self.inspector;
        if ins.ear != Some(key) {
            ins.ear = Some(key);
            ins.analyzer = Analyzer::default();
        }
        let hue = here.hue;
        let rate = desk.studio.sample_rate();
        ui.clip(r.inset(1.0), 3.0, |ui| {
            if ins.bands && sounding {
                if let Some(t) = trace
                    && t.raw.len() >= 2048
                {
                    let s = &t.raw[t.raw.len() - 2048..];
                    ins.analyzer.feed(s, s, ui.dt());
                }
                let view = SpectrumView::default();
                view.grid(&mut ui.p, r);
                spectrum(&mut ui.p, r.inset(1.0), &ins.analyzer.db, rate * 0.5, &view, hue);
            } else {
                let q = r.inset_xy(1.0, 8.0);
                scope_grid(&mut ui.p, q);
                if let Some(t) = trace {
                    draw_trace(ui, q, t, hue);
                }
            }
        });
        let foot = c.row(24.0);
        let facts = read(trace, here.signal(desk, port), rate);
        let mut x = foot.x;
        for (k, v) in facts {
            let a = ui.p.text_in(rect(x, foot.y, foot.w, foot.h), Align::Left, k, &theme::small().size(10.5).color(theme::BONE_DIM));
            let b = ui.p.text_in(rect(x + a + 5.0, foot.y, foot.w, foot.h), Align::Left, &v, &theme::number().size(11.5));
            x += a + b + 18.0;
        }
        c.gap(4.0);
        let bar = c.row(24.0);
        let mut bar_left = bar;
        let right = bar_left.take_right(92.0);
        let mut bands = ins.bands as usize;
        if Segmented::new("wave or bands").show(ui, right, &mut bands, &["Wave", "Bands"]).edit.changed {
            ins.bands = bands == 1;
        }
        if names.len() > 1 {
            bar_left.take_right(8.0);
            let mut i = port.port;
            let shown: Vec<String> = names.iter().map(|n| capital(n)).collect();
            let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
            if Dropdown::new("Output").show(ui, bar_left, &mut i, &shown).edit.changed {
                ins.chosen.insert(n.id, i);
            }
        }
    }

    // ---- what a chip is set up with ------------------------------------------------------

    fn config(&mut self, ui: &mut Ui, desk: &mut Desk, c: &mut Column, here: &Here, n: &Node, k: &KernelSpec) {
        let kind = k.kind.as_str();
        let set = |desk: &mut Desk, name: &str, f: &dyn Fn(&mut innards_dsp::Config)| {
            desk.rewire(name, here.device, here.path, |p| {
                if let Some(NodeKind::Prim(Prim::Kernel(k))) = p.node_mut(n.id).map(|n| &mut n.kind) {
                    f(&mut k.config);
                }
            });
        };
        let points = matches!(kind, "steps" | "env.points" | "multitap");
        if modes(kind).is_none() && words(kind).is_none() && !takes_sample(kind) && !points && kind != "vocoder" {
            return;
        }
        c.section(ui, "Set-up");
        if let Some((first, names)) = modes(kind) {
            let mut i = (k.config.mode.max(first) - first) as usize;
            if kind == "supersaw" && k.config.mode == 0 {
                i = 6;
            }
            if Dropdown::new("Mode").hue(here.hue).show(ui, c.row(28.0), &mut i, names).edit.changed {
                set(desk, "Change mode", &|c| c.mode = first + i as u32);
            }
            c.gap(8.0);
        }
        if kind == "vocoder" {
            let mut v = if k.config.mode == 0 { 28.0 } else { k.config.mode as f32 };
            let r = c.row(26.0);
            ui.p.text_in(r, Align::Left, "Bands", &theme::small().color(theme::BONE_DIM));
            let f = rect(r.right() - 90.0, r.y, 90.0, r.h);
            if NumberField::new("Bands").range(ValueRange::stepped(16.0, 40.0, 1.0)).default(28.0).show(ui, f, &mut v).edit.ended {
                set(desk, "Change bands", &|c| c.mode = v.round() as u32);
            }
            c.gap(8.0);
        }
        if let Some((what, list)) = words(kind) {
            let now = k.config.text.clone().unwrap_or_default();
            if !list.is_empty() {
                let mut names: Vec<String> = list.iter().map(|s| capital(s)).collect();
                let mut i = list.iter().position(|s| *s == now).unwrap_or(if now.is_empty() { 0 } else { list.len() });
                if i == list.len() {
                    names.push(now.clone());
                }
                let shown: Vec<&str> = names.iter().map(String::as_str).collect();
                if Dropdown::new(what).hue(here.hue).show(ui, c.row(28.0), &mut i, &shown).edit.changed && i < list.len() {
                    set(desk, &format!("Change {}", what.to_lowercase()), &|c| c.text = Some(list[i].into()));
                }
                c.gap(6.0);
            }
            // Or in one's own words.
            if kind != "wavetable" {
                let edited = self.inspector.text.take().filter(|t| t.0 == n.id);
                let mut text = edited.map_or(now.clone(), |t| t.1);
                let hint = match kind {
                    "convolve" => "or describe it: dark stone hall",
                    "singer" | "words" => "words to sing",
                    _ => "or semitones: 0 3 5 7 10",
                };
                let resp = TextField::new(("set-up text", n.id)).placeholder(hint).show(ui, c.row(28.0), &mut text);
                if resp.finished() && text != now {
                    let t = (!text.trim().is_empty()).then(|| text.trim().to_string());
                    set(desk, &format!("Change {}", what.to_lowercase()), &|c| c.text = t.clone());
                } else if !resp.finished() && text != now && resp.status != innards_ui::widgets::TextStatus::Cancelled {
                    self.inspector.text = Some((n.id, text));
                }
                c.gap(8.0);
            }
        }
        if takes_sample(kind) {
            self.sample_choice(ui, desk, c, here, n, k);
        }
        match kind {
            "steps" => self.steps(ui, desk, c, here, n, k),
            "env.points" | "multitap" => self.point_list(ui, desk, c, here, n, k),
            _ => {}
        }
    }

    fn sample_choice(&mut self, ui: &mut Ui, desk: &mut Desk, c: &mut Column, here: &Here, n: &Node, k: &KernelSpec) {
        let names: Vec<String> = desk.p.samples.names();
        let zones = k.config.zones.len();
        let now = k.config.sample.clone().or(k.config.zones.first().map(|z| z.sample.clone()));
        if names.is_empty() {
            c.text(ui, "No recordings in this project yet. Drop a sound file onto a track, then choose it here.");
            c.gap(8.0);
            return;
        }
        let mut list: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut i = now.as_ref().and_then(|s| names.iter().position(|x| x == s)).unwrap_or(list.len());
        if i == list.len() {
            list.push(now.as_deref().unwrap_or("Choose a recording"));
        }
        if Dropdown::new("Recording").icon(Icon::Waveform).show(ui, c.row(28.0), &mut i, &list).edit.changed && i < names.len() {
            let name = names[i].clone();
            desk.rewire("Change recording", here.device, here.path, |p| {
                if let Some(NodeKind::Prim(Prim::Kernel(k))) = p.node_mut(n.id).map(|n| &mut n.kind) {
                    // Only a sampler reads its zones.
                    match k.config.zones.first_mut().filter(|_| k.kind == "sampler") {
                        Some(z) => z.sample = name,
                        None => k.config.sample = Some(name),
                    }
                }
            });
        }
        if zones > 1 {
            c.gap(4.0);
            c.text(ui, &format!("The first of {zones} zones across the keyboard. Look inside for all of them."));
        }
        c.gap(8.0);
    }

    fn steps(&mut self, ui: &mut Ui, desk: &mut Desk, c: &mut Column, here: &Here, n: &Node, k: &KernelSpec) {
        let mut points = k.config.points.clone();
        if points.is_empty() {
            points = vec![[0.0, 0.5]; 8];
        }
        let key = id_of(&(here.device, here.level, n.id, "steps"));
        let set = |desk: &mut Desk, points: Vec<[f32; 2]>, e: Edit| {
            if e.changed {
                desk.rewire_drag("Change steps", key, here.device, here.path, |p| {
                    if let Some(NodeKind::Prim(Prim::Kernel(k))) = p.node_mut(n.id).map(|n| &mut n.kind) {
                        k.config.points = points;
                    }
                });
            }
            if e.ended {
                desk.seal();
            }
        };
        let big = points.iter().fold(1.0_f32, |m, p| m.max(p[0].abs()));
        let scale = if big > 1.0 { 24.0_f32.max(big) } else { 1.0 };
        let current = self.probes.telemetry(here.key(n.id)).first().filter(|v| **v >= 0.0).map(|v| *v as usize);
        for (i, (name, scale, both)) in [("Values", scale, true), ("Lengths", 1.0, false)].into_iter().enumerate() {
            ui.p.text_in(c.row(16.0), Align::Left, name, &theme::small().size(10.5).color(theme::BONE_DIM));
            let mut v: Vec<f32> = points.iter().map(|p| if both { p[0] / scale } else { p[1].clamp(0.0, 1.0) }).collect();
            let r = c.row(if i == 0 { 76.0 } else { 40.0 });
            let mut bars = StepBars::new((n.id, name)).hue(here.hue).current(current.map(|c| c % v.len().max(1)));
            if both {
                bars = bars.bipolar();
            }
            let e = bars.show(ui, r, &mut v).edit;
            if e.changed {
                for (p, v) in points.iter_mut().zip(&v) {
                    // Whole semitones when it plays notes.
                    p[i] = if both && scale > 1.0 { (v * scale).round() } else { v * scale };
                }
            }
            set(desk, points.clone(), e);
            c.gap(8.0);
        }
        let r = c.row(26.0);
        ui.p.text_in(r, Align::Left, "Steps", &theme::small().color(theme::BONE_DIM));
        let mut count = points.len() as f32;
        let f = rect(r.right() - 90.0, r.y, 90.0, r.h);
        let e = NumberField::new("Steps").range(ValueRange::stepped(1.0, 64.0, 1.0)).show(ui, f, &mut count).edit;
        if e.changed {
            let old = points.clone();
            points = (0..count.round().max(1.0) as usize).map(|i| old[i % old.len()]).collect();
        }
        set(desk, points, e);
        c.gap(4.0);
    }

    /// Pairs of numbers, for curves whose axes have units.
    fn point_list(&mut self, ui: &mut Ui, desk: &mut Desk, c: &mut Column, here: &Here, n: &Node, k: &KernelSpec) {
        let tap = k.kind == "multitap";
        if !tap && !k.config.points.is_empty() {
            let mut names = vec!["Straight through".to_string()];
            names.extend((1..=k.config.points.len()).map(|i| format!("Holds at point {i}")));
            let shown: Vec<&str> = names.iter().map(String::as_str).collect();
            let mut i = (k.config.mode as usize).min(k.config.points.len());
            let r = c.row(28.0);
            ui.p.text_in(r, Align::Left, "While held", &theme::small().color(theme::BONE_DIM));
            if Dropdown::new("While held").hue(here.hue).show(ui, rect(r.x + 92.0, r.y, r.w - 92.0, r.h), &mut i, &shown).edit.changed {
                desk.rewire("Change hold", here.device, here.path, |p| {
                    if let Some(NodeKind::Prim(Prim::Kernel(k))) = p.node_mut(n.id).map(|n| &mut n.kind) {
                        k.config.mode = i as u32;
                    }
                });
            }
            c.gap(8.0);
        }
        let mut points = k.config.points.clone();
        let key = id_of(&(here.device, here.level, n.id, "points"));
        let mut edit = Edit::NONE;
        let small = theme::small().size(10.5).color(theme::BONE_DIM);
        let head = c.row(16.0);
        ui.p.text_in(head.col(0, 5, 8.0), Align::Left, "", &small);
        ui.p.text_in(rect(head.x + 26.0, head.y, 90.0, 16.0), Align::Left, if tap { "Steps" } else { "Seconds" }, &small);
        ui.p.text_in(rect(head.x + 130.0, head.y, 90.0, 16.0), Align::Left, "Level", &small);
        let mut gone = None;
        for (i, p) in points.iter_mut().enumerate() {
            let r = c.row(26.0);
            ui.p.text_in(r, Align::Left, &(i + 1).to_string(), &small);
            let time = if tap { ValueRange::linear(0.0, 32.0) } else { ValueRange::linear(0.0, 20.0) };
            let a = NumberField::new("Time").id(("time", i)).range(time).show(ui, rect(r.x + 26.0, r.y + 2.0, 92.0, 22.0), &mut p[0]).edit;
            let b = NumberField::new("Level").id(("level", i)).range(ValueRange::linear(-1.0, 1.0)).show(ui, rect(r.x + 130.0, r.y + 2.0, 92.0, 22.0), &mut p[1]).edit;
            edit = edit.or(a).or(b);
            if Button::icon(Icon::Close).id(("remove", i)).ghost().show(ui, rect(r.right() - 24.0, r.y + 2.0, 22.0, 22.0)).clicked {
                gone = Some(i);
            }
        }
        c.gap(4.0);
        if let Some(i) = gone {
            points.remove(i);
            edit = Edit::ONCE;
        }
        if points.len() < 64 && Button::new("Add a point").with_icon(Icon::Plus).framed().show(ui, c.row(26.0)).clicked {
            let last = points.last().copied().unwrap_or([-0.25, 1.0]);
            points.push([last[0] + if tap { 1.0 } else { 0.25 }, last[1] * 0.5]);
            edit = Edit::ONCE;
        }
        if edit.changed {
            if !tap {
                points.sort_by(|a, b| a[0].total_cmp(&b[0]));
            }
            desk.rewire_drag("Change points", key, here.device, here.path, |p| {
                if let Some(NodeKind::Prim(Prim::Kernel(k))) = p.node_mut(n.id).map(|n| &mut n.kind) {
                    k.config.points = points;
                }
            });
        }
        if edit.ended {
            desk.seal();
        }
    }

    // ---- a knob of the front ------------------------------------------------------------------

    fn knob(&mut self, ui: &mut Ui, desk: &mut Desk, c: &mut Column, here: &Here, s: &ParamSpec) {
        c.section(ui, "Knob");
        let label = |ui: &mut Ui, r: Rect, s: &str| {
            ui.p.text_in(r, Align::Left, s, &theme::small().color(theme::BONE_DIM));
        };
        let mut new = s.clone();
        let mut edit = Edit::NONE;
        let unit = param_unit(s);
        // Now.
        let r = c.row(28.0);
        label(ui, r, "Now");
        let mut v = here.knob(desk, &s.name, s.default);
        let f = rect(r.right() - 120.0, r.y + 2.0, 120.0, 24.0);
        let e = NumberField::new("Now").range(param_range(s)).unit(unit).default(s.default).show(ui, f, &mut v).edit;
        if e.changed {
            desk.turn(here.device, &s.name, v);
        }
        if e.ended {
            desk.seal();
        }
        let wide = |v: f32| ValueRange::linear(-1.0_f32.max(v.abs() * 4.0), 1.0_f32.max(v.abs() * 4.0));
        for (i, name) in ["Lowest", "Highest", "At rest"].into_iter().enumerate() {
            let r = c.row(28.0);
            label(ui, r, name);
            let f = rect(r.right() - 120.0, r.y + 2.0, 120.0, 24.0);
            let v = match i {
                0 => &mut new.min,
                1 => &mut new.max,
                _ => &mut new.default,
            };
            let range = if i == 2 { ValueRange::linear(s.min, s.max) } else { wide(*v) };
            edit = edit.or(NumberField::new(name).range(range).unit(unit).show(ui, f, v).edit);
        }
        c.gap(6.0);
        let curves = [Curve::Linear, Curve::Log, Curve::Steps, Curve::Switch];
        let mut i = curves.iter().position(|x| *x == s.curve).unwrap_or(0);
        if Segmented::new("curve").hue(here.hue).show(ui, c.row(26.0), &mut i, &["Even", "Ratio", "Steps", "Switch"]).edit.changed {
            if curves[i] == Curve::Log && s.max <= 0.0 {
                desk.notice("Ratio is for numbers above 0: raise “Highest” first");
            } else {
                new.curve = curves[i];
                if new.curve == Curve::Switch {
                    (new.min, new.max) = (0.0, 1.0);
                }
                edit = Edit::ONCE;
            }
        }
        c.gap(8.0);
        let units = [
            E::None, E::Percent, E::Hz, E::Seconds, E::Millis, E::Db, E::Semitones, E::Cents, E::Beats, E::Ratio, E::Volts, E::Metres, E::Ips,
        ];
        let names = [
            "No unit", "Percent", "Hertz", "Seconds", "Milliseconds", "Decibels", "Semitones", "Cents", "Beats", "Ratio", "Volts", "Metres",
            "Tape speed (in/s)",
        ];
        let r = c.row(28.0);
        label(ui, r, "Shown as");
        let mut i = units.iter().position(|x| *x == s.unit).unwrap_or(0);
        if Dropdown::new("Unit").show(ui, rect(r.right() - 150.0, r.y, 150.0, 26.0), &mut i, &names).edit.changed {
            new.unit = units[i];
            edit = Edit::ONCE;
        }
        if s.curve == Curve::Steps {
            self.choices(ui, c, s, &mut new, &mut edit);
        }
        c.gap(6.0);
        label(ui, c.row(20.0), "Help text");
        let (id, r) = (ui.id(("knob help", &s.name)), c.row(62.0));
        ui.name("knob help", r);
        let hint = "What it does. Shown when someone points at it.";
        if let Some(t) = self.inspector.entry(id, &s.doc, |t| TextArea::new(("knob help", &s.name)).placeholder(hint).show(ui, r, t)) {
            new.doc = t;
            edit = Edit::ONCE;
        }
        c.gap(6.0);
        // Where it is on the front.
        let sections: Vec<String> = here.root.meta.sections.iter().map(|s| s.title.clone()).collect();
        let at = here.root.meta.sections.iter().position(|x| x.params.contains(&s.name));
        let mut names: Vec<&str> = vec!["Not on the front"];
        names.extend(sections.iter().map(String::as_str));
        names.push("New section");
        let r = c.row(30.0);
        label(ui, r, "On the front");
        let mut i = at.map_or(0, |i| i + 1);
        let q = rect(r.right() - 150.0, r.y + 2.0, 150.0, 26.0);
        if Dropdown::new("Section").show(ui, q, &mut i, &names).edit.changed && Some(i) != at.map(|a| a + 1) {
            let name = s.name.clone();
            desk.rewire("Move knob on the front", here.device, &[], |p| {
                edits::hide_from_front(p, &name);
                if i > 0 {
                    let title = sections.get(i - 1).cloned().unwrap_or_else(|| {
                        (1..).map(|i| if i == 1 { "Extra".to_string() } else { format!("Extra {i}") }).find(|t| !sections.contains(t)).unwrap_or_default()
                    });
                    edits::show_on_front(p, &name, &title);
                }
            });
        }
        if edit.changed {
            if new.curve == Curve::Log && new.min < 0.0 {
                new.min = 0.0;
            }
            if new.max <= new.min {
                new.max = new.min + 1e-3;
            }
            new.default = new.default.clamp(new.min, new.max);
            if new.curve != Curve::Steps {
                new.choices.clear();
            } else if !new.choices.is_empty() {
                name_all(&mut new);
            }
            let (device, name) = (here.device, s.name.clone());
            desk.drag("Change knob", id_of(&(device, &name, "spec")), |p| change_knob(p, device, &name, &new));
        }
        if edit.ended {
            desk.seal();
        }
    }

    /// Names for the positions of a stepped knob.
    fn choices(&mut self, ui: &mut Ui, c: &mut Column, s: &ParamSpec, new: &mut ParamSpec, edit: &mut Edit) {
        c.gap(4.0);
        let n = positions(s);
        if s.choices.is_empty() {
            let b = Button::new("Name the steps").with_icon(Icon::Pencil).framed().enabled((2..=MOST_NAMES).contains(&n));
            if b.tip("Name the steps", "Words instead of numbers, such as Saw, Square, Noise. The knob becomes a list to choose from. For knobs with up to 24 steps.").show(ui, c.row(26.0)).clicked {
                name_all(new);
                *edit = Edit::ONCE;
            }
            return;
        }
        let small = theme::small().color(theme::BONE_DIM);
        for (i, name) in s.choices.iter().enumerate() {
            let mut r = c.row(28.0);
            ui.p.text_in(r.take_left(24.0), Align::Left, &(s.min.round() as i32 + i as i32).to_string(), &small);
            let gone = s.choices.len() > 2 && i + 1 == s.choices.len() && {
                let q = r.take_right(24.0);
                Button::icon(Icon::Close).id("one choice less").ghost().tip("Remove the last choice", "").show(ui, q.centered(22.0, 22.0)).clicked
            };
            let (id, r) = (ui.id(("choice", i)), r.inset_xy(0.0, 1.0));
            ui.name(&format!("choice {}", i + 1), r);
            if let Some(t) = self.inspector.entry(id, name, |t| TextField::new(("choice", i)).show(ui, r, t)).filter(|t| !t.is_empty()) {
                new.choices[i] = t;
                *edit = Edit::ONCE;
            }
            if gone {
                new.choices.pop();
                new.max = new.min + new.choices.len() as f32 - 1.0;
                *edit = Edit::ONCE;
            }
        }
        c.gap(4.0);
        let (mut l, r) = (c.row(26.0), 8.0);
        let left = l.take_left((l.w - r) / 2.0);
        l.take_left(r);
        if Button::new("Add a choice").with_icon(Icon::Plus).framed().enabled(n < MOST_NAMES).show(ui, left).clicked {
            new.max = new.min + n as f32;
            new.choices.push(format!("Choice {}", n + 1));
            *edit = Edit::ONCE;
        }
        if Button::new("Only numbers").ghost().show(ui, l).clicked {
            new.choices.clear();
            *edit = Edit::ONCE;
        }
    }

    // ---- sockets ----------------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn ports(&mut self, ui: &mut Ui, desk: &mut Desk, c: &mut Column, here: &Here, l: &mut Level, n: &Node, todo: &mut Vec<Do>) {
        let p = here.patch();
        let Some(face) = l.scene.get(n.id).map(|i| i.face.clone()) else { return };
        if !face.inputs.is_empty() {
            c.section(ui, "Inputs");
        }
        let small = theme::small().color(theme::BONE_DIM);
        for (i, s) in face.inputs.iter().enumerate() {
            let to = Port { node: n.id, port: i };
            let r = c.row(26.0);
            let row = ui.interact(ui.id(("port row", i)), r, Sense::HOVER);
            if row.hovered {
                ui.p.fill(r.inset_xy(-6.0, 0.0), 4.0, theme::BONE.alpha(0.04));
            }
            let edge = p.edge_into(to);
            let live = edge.map(|e| self.value_at(desk, here, e.from));
            nodeface::socket(&mut ui.p, vec2(r.x + 6.0, r.center().y), s.role, here.hue, edge.is_some(), 0.4, 0.0);
            let name = rect(r.x + 20.0, r.y, 104.0, r.h);
            let shown = ui.p.ellipsize(&capital(&s.name), &theme::body(), name.w);
            ui.p.text_in(name, Align::Left, &shown, &theme::body());
            let mut right = rect(r.x + 126.0, r.y, r.w - 126.0, r.h);
            // A knob on the front for it.
            let knob = right.take_right(24.0);
            let fed_by_knob = edge.is_some_and(|e: Edge| matches!(p.node(e.from.node).map(|n| &n.kind), Some(NodeKind::Prim(Prim::Param(_)))));
            if input_facts(p, to).is_some() && !fed_by_knob {
                let b = Button::icon(Icon::Knob).id(("expose", i)).ghost();
                if b.tip("Make a knob", "Puts a knob for this input on the front of the device.").show(ui, knob.inset(1.0)).clicked {
                    todo.push(Do::Expose(to));
                }
            }
            right.take_right(6.0);
            match &s.rest {
                Some(rest) => {
                    let mut v = rest.value;
                    let dial = rect(right.right() - 18.0, r.center().y - 8.0, 16.0, 16.0);
                    let entry = rect(right.x, r.y + 3.0, right.w - 24.0, r.h - 6.0);
                    let d = Dial::new(("rest", i)).range(rest.range).unit(rest.unit).default(rest.default).hue(here.hue);
                    let (resp, typing) = d.show(ui, right, dial, entry, &mut v);
                    if !typing {
                        let st = theme::number().color(if rest.node.is_some() { theme::BONE } else { theme::BONE_DIM });
                        ui.p.text_in(entry, Align::Right, &rest.unit.format(v), &st);
                    }
                    self.turn(desk, here, l, n, nodeface::Turned { input: Some(i), value: v, edit: resp.edit, held: resp.held });
                }
                None => {
                    if let Some(e) = edge {
                        let from = p.node(e.from.node).map_or(String::new(), nodeface::name_of);
                        let v = live.map_or(String::new(), |v| nodeface::brief(Unit::None, v));
                        let w = ui.p.text_in(right, Align::Right, &v, &theme::number());
                        let q = rect(right.x, r.y, right.w - w - 8.0, r.h);
                        let text = ui.p.ellipsize(&from, &small, q.w);
                        let resp = ui.interact(ui.id(("source", i)), q, Sense::CLICK);
                        ui.p.text_in(q, Align::Left, &text, &if resp.hovered { small.color(here.hue.bright) } else { small.color(here.hue.base) });
                        ui.tooltip(&resp, || Tip::new("Fed by this part").value(from.clone()).text("Click to go there."));
                        if resp.clicked {
                            todo.push(Do::Select(e.from.node));
                        }
                    }
                }
            }
            if !s.doc.is_empty() {
                ui.tooltip(&row, || Tip::new(capital(&s.name)).text(capital(&s.doc)));
            }
        }
        if !face.outputs.is_empty() {
            c.section(ui, "Outputs");
        }
        for (i, s) in face.outputs.iter().enumerate() {
            let from = Port { node: n.id, port: i };
            let r = c.row(26.0);
            let mut at = r;
            let ear = at.take_right(24.0);
            let resp = ui.interact(ui.id(("out row", i)), at, Sense::CLICK);
            let chosen = self.inspector.output(n.id) == i && face.outputs.len() > 1;
            if resp.hovered || chosen {
                ui.p.fill(r.inset_xy(-6.0, 0.0), 4.0, theme::BONE.alpha(if chosen { 0.07 } else { 0.04 }));
            }
            if resp.clicked {
                self.inspector.chosen.insert(n.id, i);
            }
            let plugged = p.edges.iter().any(|e| e.from == from);
            nodeface::socket(&mut ui.p, vec2(r.x + 6.0, r.center().y), s.role, here.hue, plugged, 0.4, 0.0);
            ui.p.text_in(rect(r.x + 20.0, r.y, 120.0, r.h), Align::Left, &capital(&s.name), &theme::body());
            self.probes.want(here.tap(from), 7.0);
            let t = self.probes.get(here.tap(from));
            let text = read(t, here.signal(desk, from), desk.studio.sample_rate()).first().map_or(String::new(), |f| f.1.clone());
            ui.p.text_in(rect(at.x, at.y, at.w - 6.0, at.h), Align::Right, &text, &theme::number().color(theme::BONE_DIM));
            let on = desk.listening().is_some_and(|t| t.device == here.device && t.path == here.path && t.port == from);
            let b = Button::icon(Icon::Headphones).id(("ear", i)).ghost().on(on);
            if Self::listenable(desk, here, from) && b.tip("Listen here", "Hear only this output.").show(ui, ear.inset(1.0)).clicked {
                todo.push(Do::Listen(from));
            }
        }
    }
}
