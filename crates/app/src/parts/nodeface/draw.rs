//! One node of a patch, with the controls on it.

use innards_engine::{Node, NodeKind, ParamSpec, Port, Prim};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{Dial, Unit, note_name, scope, trigger};
use innards_ui::{Align, Color, Edit, Painter, Rect, Tip, Ui, Vec2, rect, vec2};

use super::{Face, HEAD, ROW, Rest, Role, Shape, Socket, explain, free_range, icon, param_range, param_unit, pictures, title, unit_curve, xray};

/// What a node is doing right now, as far as known.
#[derive(Clone, Default)]
pub struct Live<'a> {
    /// Present value of each input.
    pub values: Vec<f32>,
    /// Knob position, for knobs.
    pub knob: f32,
    pub telemetry: &'a [f32],
    /// Recent samples of each output, newest last.
    pub outs: Vec<Option<&'a [f32]>>,
    /// The first output over the last seconds, one value per frame.
    pub history: &'a [f32],
    /// Outline (0..1) of the sample it plays.
    pub sample: &'a [f32],
    pub time: f32,
    /// How much runs through the cables inside a sub-patch, by the output
    /// they come from.
    pub inside: Option<&'a dyn Fn(Port) -> f32>,
}

#[derive(Clone, Copy)]
pub struct Style {
    pub hue: Hue,
    pub zoom: f32,
    pub selected: bool,
    pub hovered: bool,
    /// Something is wrong here.
    pub fault: bool,
    /// Light of a note that has just arrived, fading.
    pub struck: f32,
}

/// A control on the node was used.
pub struct Turned {
    /// The input whose value it is; `None` for the node's own value.
    pub input: Option<usize>,
    pub value: f32,
    pub edit: Edit,
    /// Being changed right now; the pointer is busy.
    pub held: bool,
}

/// From this zoom on a face shows everything: rows with names and values.
/// Below, it is a big name, a big picture and what matters most.
pub const DETAIL: f32 = 0.66;

pub fn draw(ui: &mut Ui, n: &Node, face: &Face, at: Vec2, live: &Live, st: &Style) -> Option<Turned> {
    let r = rect(at.x, at.y, face.size.x, face.size.y);
    let mut out = None;
    let body = |ui: &mut Ui, out: &mut Option<Turned>| match face.shape {
        Shape::Math => math(ui, n, face, r, live, st, out),
        Shape::Function => function(ui, n, r, live, st),
        Shape::Rows => rows(ui, n, face, r, live, st, out),
        Shape::Number => number(ui, n, r, st, out),
        Shape::Knob => knob(ui, n, r, live, st, out),
        Shape::Tag => tag(ui, n, r, live, st),
        Shape::Input | Shape::Output => edge(ui, face, r, st),
        Shape::Chip(_) | Shape::Sub | Shape::Circuit => plate(ui, n, face, r, live, st, out),
    };
    if st.struck > 0.02 {
        // The note lands: light spills over the edge.
        let round = if face.shape.is_plate() { theme::R_PLATE } else { r.h * 0.5 };
        let c = st.hue.base.alpha(0.55 * st.struck);
        ui.p.with_glow(2.2 * st.struck, |p| p.stroke(r, round, 1.5, c));
    }
    if n.off {
        ui.opacity(0.4, |ui| body(ui, &mut out));
        let c = theme::BONE_DIM;
        ui.p.line(vec2(r.x + 6.0, r.bottom() - 6.0), vec2(r.right() - 6.0, r.y + 6.0), (1.0, c));
    } else {
        body(ui, &mut out);
    }
    out
}

fn rim(st: &Style) -> (f32, Color) {
    if st.selected {
        (1.5, theme::DYE)
    } else if st.fault {
        (1.5, theme::WARN)
    } else if st.hovered {
        (1.0, theme::BONE_DIM)
    } else {
        (1.0 + 0.8 * st.struck, theme::BONE_FAINT.mix(st.hue.bright, st.struck))
    }
}

/// A socket. `level` 0..1 lights it.
pub fn socket(p: &mut Painter, c: Vec2, role: Role, hue: Hue, plugged: bool, level: f32, reach: f32) {
    let r = match role {
        Role::Audio => 5.0,
        Role::Control => 3.8,
        Role::Trigger => 4.4,
    } + 2.5 * reach;
    let line = if plugged { hue.base } else { theme::BONE_DIM };
    if role == Role::Trigger {
        let d = r * 1.15;
        let q = [c + vec2(-d, 0.0), c + vec2(0.0, -d), c + vec2(d, 0.0), c + vec2(0.0, d)];
        p.polygon(&q, theme::FILM);
        p.closed_polyline(&q, (1.3, line));
    } else {
        p.disc(c, r, theme::FILM, if role == Role::Audio { 1.5 } else { 1.2 }, line);
    }
    if plugged || reach > 0.0 {
        let core = hue.base.mix(hue.bright, level);
        p.with_glow(0.35 + level + reach, |p| p.circle(c, r * 0.42, core));
    }
}

/// A number small enough for a narrow place.
pub fn brief(unit: Unit, v: f32) -> String {
    let s = unit.format(v);
    if s.contains('.') && unit == Unit::None { s.trim_end_matches('0').trim_end_matches('.').into() } else { s }
}

#[allow(clippy::too_many_arguments)]
fn value(ui: &mut Ui, face: &Face, i: usize, r: Rest, area: Rect, dial: Rect, entry: Rect, hue: Hue, name: &str) -> (Option<Turned>, bool, bool) {
    let mut v = r.value;
    let (resp, typing) =
        Dial::new(("value", i)).range(r.range).unit(r.unit).default(r.default).hue(hue).show(ui, area, dial, entry, &mut v);
    ui.name(name, area);
    let tip = super::about(&face.inputs[i]) + "Drag or type to set it, or plug a cable in.";
    ui.tooltip(&resp, || Tip::new(capital(name)).value(r.unit.format(v)).text(tip));
    let turned = (resp.edit != Edit::NONE || resp.held).then_some(Turned { input: Some(i), value: v, edit: resp.edit, held: resp.held });
    (turned, typing, resp.hovered || resp.held)
}

pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

/// The sign of an operation with two inputs.
pub fn sign(p: &Prim) -> Option<&'static str> {
    Some(match p {
        Prim::Add => "+",
        Prim::Sub => "−",
        Prim::Mul => "×",
        Prim::Div => "÷",
        Prim::Min => "min",
        Prim::Max => "max",
        Prim::Gt => ">",
        _ => return None,
    })
}

fn sign_mark(p: &mut Painter, prim: &Prim, c: Vec2, s: f32, color: Color) {
    let w = (s * 0.2).max(1.4);
    let d = s * 0.5;
    match prim {
        Prim::Add => {
            p.line(c - vec2(d, 0.0), c + vec2(d, 0.0), (w, color));
            p.line(c - vec2(0.0, d), c + vec2(0.0, d), (w, color));
        }
        Prim::Sub => p.line(c - vec2(d, 0.0), c + vec2(d, 0.0), (w, color)),
        Prim::Mul => {
            let d = d * 0.76;
            p.line(c - vec2(d, d), c + vec2(d, d), (w, color));
            p.line(c + vec2(-d, d), c + vec2(d, -d), (w, color));
        }
        Prim::Div => {
            p.line(c - vec2(d, 0.0), c + vec2(d, 0.0), (w, color));
            p.circle(c - vec2(0.0, d * 0.8), w * 0.75, color);
            p.circle(c + vec2(0.0, d * 0.8), w * 0.75, color);
        }
        Prim::Gt => p.polyline(&[c + vec2(-d * 0.6, -d * 0.8), c + vec2(d * 0.6, 0.0), c + vec2(-d * 0.6, d * 0.8)], (w, color)),
        _ => {
            let st = theme::number().size(s * 0.85).color(color);
            p.text_in(Rect::from_center(c, s * 3.0, s * 1.6), Align::Center, sign(prim).unwrap_or(""), &st);
        }
    }
}

fn math(ui: &mut Ui, n: &Node, face: &Face, r: Rect, _live: &Live, st: &Style, out: &mut Option<Turned>) {
    let NodeKind::Prim(prim) = &n.kind else { return };
    let (w, edge) = rim(st);
    ui.p.plate(r, r.h * 0.5, theme::PLATE.alpha(0.96), w, edge);
    let ink = theme::BONE;
    // The open input's value sits beside the sign, in reading order.
    let open = face.inputs.iter().rposition(|s| s.rest.as_ref().is_some_and(|r| r.node.is_some()));
    let open = open.or(face.inputs.iter().rposition(|s| s.rest.is_some()));
    let Some(i) = open else {
        return sign_mark(&mut ui.p, prim, r.center(), 13.0, ink);
    };
    let first = i == 0 && !matches!(prim, Prim::Add | Prim::Mul | Prim::Min | Prim::Max);
    let mark = if first { r.right() - 21.0 } else { r.x + 23.0 };
    sign_mark(&mut ui.p, prim, vec2(mark, r.center().y), 12.0, ink);
    let area = if first { rect(r.x + 9.0, r.y + 4.0, r.w - 40.0, r.h - 8.0) } else { rect(r.x + 34.0, r.y + 4.0, r.w - 42.0, r.h - 8.0) };
    number_value(ui, face, i, area, st, out);
}

fn number_value(ui: &mut Ui, face: &Face, i: usize, area: Rect, st: &Style, out: &mut Option<Turned>) {
    let Some(rest) = face.inputs[i].rest.clone() else { return };
    let set = rest.node.is_some();
    let name = face.inputs[i].name.clone();
    let text = brief(rest.unit, rest.value);
    let (t, typing, hot) = value(ui, face, i, rest, area, Rect::ZERO, area.centered(area.w, 20.0), st.hue, &name);
    if t.is_some() {
        *out = t;
    }
    if !typing && st.zoom > 0.35 {
        let c = if hot { theme::BONE } else if set { theme::BONE.alpha(0.9) } else { theme::BONE_DIM };
        let n = text.chars().count() as f32;
        let size = (10.5 / st.zoom).min(area.w / (n * 0.54)).clamp(if n > 5.0 { 10.5 } else { 12.5 }, 19.0);
        ui.p.text_in(area, Align::Center, &text, &theme::number().size(size).color(c));
    }
}

fn function(ui: &mut Ui, n: &Node, r: Rect, live: &Live, st: &Style) {
    let NodeKind::Prim(prim) = &n.kind else { return };
    let (w, edge) = rim(st);
    ui.p.plate(r, r.h * 0.5, theme::PLATE.alpha(0.96), w, edge);
    let pic = rect(r.x + 13.0, r.y + 8.0, 24.0, r.h - 16.0);
    let x = live.values.first().copied().unwrap_or(0.0);
    symbol(&mut ui.p, prim, pic, st.hue, Some(x));
    let own = prim.name();
    let name = match prim {
        Prim::Delay1 => "1 sample",
        Prim::VoiceSum => "sum",
        Prim::Sin2Pi => "sin",
        Prim::Exp2 => "2ˣ",
        Prim::Log2 => "log₂",
        Prim::Sqrt => "√",
        Prim::Abs => "abs",
        _ => &own,
    };
    let q = rect(pic.right() + 4.0, r.y, r.right() - pic.right() - 9.0, r.h);
    let size = (10.0 / st.zoom).min(q.w / (name.chars().count() as f32 * 0.55)).clamp(10.5, 17.0);
    if size * st.zoom > 5.5 {
        ui.p.text_in(q, Align::Center, name, &theme::small().size(size).color(theme::BONE_DIM));
    }
}

/// The little sign of a primitive, in `r`. `x` marks where on a curve the
/// signal is.
pub fn symbol(p: &mut Painter, prim: &Prim, r: Rect, hue: Hue, x: Option<f32>) {
    let c = r.center();
    let ink = theme::BONE;
    match prim {
        _ if sign(prim).is_some() => sign_mark(p, prim, c, r.h * 0.7, ink),
        Prim::Delay1 => {
            let b = r.centered(r.w * 0.8, r.h * 0.6);
            p.stroke(b, 2.0, 1.2, theme::BONE_DIM);
            p.with_glow(0.6, |p| p.vline(b.center().x, b.y - 2.0, b.bottom() + 2.0, 1.6, hue.base));
        }
        Prim::VoiceSum => {
            for k in [-1.0, 0.0, 1.0] {
                let a = vec2(r.x, c.y + k * r.h * 0.4);
                let col = hue.base;
                p.with_glow(0.4, |p| p.bezier(a, a + vec2(r.w * 0.5, 0.0), c - vec2(r.w * 0.1, 0.0), vec2(r.right(), c.y), (1.2, col)));
            }
        }
        Prim::Mix | Prim::Select | Prim::Clamp => {
            let (a, b) = (vec2(r.x, r.y + 2.0), vec2(r.x, r.bottom() - 2.0));
            match prim {
                Prim::Mix => {
                    p.bezier(a, vec2(c.x, a.y), vec2(c.x, c.y), vec2(r.right(), c.y), (1.4, ink));
                    p.bezier(b, vec2(c.x, b.y), vec2(c.x, c.y), vec2(r.right(), c.y), (1.4, theme::BONE_DIM));
                }
                Prim::Select => {
                    p.circle(a, 1.8, ink);
                    p.circle(b, 1.8, theme::BONE_DIM);
                    p.line(a + vec2(2.0, 1.0), vec2(r.right(), c.y), (1.4, ink));
                }
                _ => {
                    let y = [r.bottom() - 2.0, r.y + 2.0];
                    let k = r.w * 0.3;
                    p.polyline(&[vec2(r.x, y[0]), vec2(r.x + k, y[0]), vec2(r.right() - k, y[1]), vec2(r.right(), y[1])], (1.4, ink));
                }
            }
        }
        Prim::Const(_) => {
            p.text_in(r, Align::Center, "1.0", &theme::number().size(r.h * 0.6));
        }
        Prim::Param(_) => {
            p.arc(c, r.h * 0.38, 2.36, 7.07, (1.3, theme::BONE_DIM));
            p.arc(c, r.h * 0.38, 2.36, 5.0, (1.8, hue.base));
            p.line(c, c + Vec2::polar(5.0, r.h * 0.3), (1.4, ink));
        }
        // Another height for every note.
        Prim::VoiceRandom => {
            p.hline(r.x, r.right(), c.y, 1.0, theme::BONE_FAINT);
            for (i, y) in [-0.35f32, 0.8, -0.85, 0.3, 0.95, -0.55].into_iter().enumerate() {
                let q = vec2(r.x + r.w * (i as f32 + 0.5) / 6.0, c.y - y * r.h * 0.46);
                p.vline(q.x, c.y.min(q.y), c.y.max(q.y), 1.0, hue.dim);
                p.with_glow(0.6, |p| p.circle(q, 1.7, hue.base));
            }
        }
        p2 if p2.arity() == 1 => {
            let line: Vec<Vec2> = unit_curve(p2).iter().map(|q| vec2(r.x + r.w * q.x, r.bottom() - r.h * q.y)).collect();
            p.with_glow(0.4, |p| p.polyline(&line, (1.4, hue.base)));
            if let Some(x) = x {
                // −2..2 across, close enough to show it move.
                let t = match p2 {
                    Prim::Sin2Pi | Prim::Wrap => x.rem_euclid(1.0),
                    _ => (x / 4.0 + 0.5).clamp(0.0, 1.0),
                };
                let q = line[((t * 48.0) as usize).min(48)];
                p.with_glow(1.0, |p| p.circle(q, 1.9, hue.bright));
            }
        }
        other => p.icon(icon(&NodeKind::Prim(other.clone())), c, r.h.min(r.w), ink),
    }
}

fn rows(ui: &mut Ui, n: &Node, face: &Face, r: Rect, _live: &Live, st: &Style, out: &mut Option<Turned>) {
    let NodeKind::Prim(prim) = &n.kind else { return };
    let (w, edge) = rim(st);
    ui.p.plate(r, 10.0, theme::PLATE.alpha(0.96), w, edge);
    symbol(&mut ui.p, prim, rect(r.right() - 34.0, r.center().y - 9.0, 20.0, 18.0), st.hue, None);
    if st.zoom < 0.4 {
        return;
    }
    for (i, s) in face.inputs.iter().enumerate() {
        let q = rect(r.x + 11.0, r.y + s.at.y - 9.0, 62.0, 18.0);
        ui.p.text_in(q, Align::Left, &s.name, &theme::small().size(10.5).color(theme::BONE_DIM));
        if s.rest.is_some() {
            let q = rect(q.x + 22.0, q.y, 40.0, q.h);
            number_value(ui, face, i, q, st, out);
        }
    }
}

fn number(ui: &mut Ui, n: &Node, r: Rect, st: &Style, out: &mut Option<Turned>) {
    let NodeKind::Prim(Prim::Const(v0)) = &n.kind else { return };
    let (w, edge) = rim(st);
    ui.p.plate(r, 4.0, theme::PLATE.alpha(0.96), w, edge);
    let mut v = *v0;
    // The ends of the plate are there to be grabbed.
    let area = r.inset_xy(13.0, 2.0);
    // The range must not change under the pointer.
    let id = ui.id("free range");
    let range = *ui.state::<Option<f32>>(id).get_or_insert(*v0);
    let (resp, typing) = Dial::new("number").range(free_range(range)).show(ui, area, Rect::ZERO, area, &mut v);
    if !resp.held {
        *ui.state::<Option<f32>>(id) = None;
    }
    ui.name(&n.label, area);
    ui.tooltip(&resp, || Tip::new("Number").value(brief(Unit::None, v)).text("Drag or type to change it."));
    if resp.edit != Edit::NONE || resp.held {
        *out = Some(Turned { input: None, value: v, edit: resp.edit, held: resp.held });
    }
    if !typing {
        let text = brief(Unit::None, v);
        ui.p.text_in(area, Align::Center, &text, &theme::number().size(if text.len() > 7 { 10.5 } else { 13.0 }));
    }
}

fn param(n: &Node) -> Option<&ParamSpec> {
    match &n.kind {
        NodeKind::Prim(Prim::Param(s)) => Some(s),
        _ => None,
    }
}

fn knob(ui: &mut Ui, n: &Node, r: Rect, live: &Live, st: &Style, out: &mut Option<Turned>) {
    let Some(s) = param(n) else { return };
    let (w, edge) = rim(st);
    ui.p.plate(r, r.h * 0.5, theme::PLATE.alpha(0.96), w, edge);
    let dial = rect(r.x + 5.0, r.y + 5.0, r.h - 10.0, r.h - 10.0);
    // The dial turns; the rest of the pill is there to be grabbed.
    let area = rect(r.x + 2.0, r.y + 2.0, dial.right() + 3.0 - r.x, r.h - 4.0);
    let mut v = live.knob;
    let entry = rect(dial.right() + 4.0, r.y + 6.0, r.right() - dial.right() - 20.0, r.h - 12.0);
    let (resp, typing) = Dial::new("knob")
        .range(param_range(s))
        .unit(param_unit(s))
        .default(s.default)
        .hue(st.hue)
        .show(ui, area, dial, entry, &mut v);
    ui.name(&s.name, area);
    let doc = explain(&n.kind);
    ui.tooltip(&resp, || Tip::new(capital(&s.name)).value(s.format(v)).text(doc));
    if resp.edit != Edit::NONE || resp.held {
        *out = Some(Turned { input: None, value: v, edit: resp.edit, held: resp.held });
    }
    if typing {
        return;
    }
    let q = rect(dial.right() + 7.0, r.y, r.right() - dial.right() - 20.0, r.h);
    if st.zoom < DETAIL {
        return far_name(ui, q, &s.name, &s.format(v), st);
    }
    let k = grow(st.zoom);
    let (top, bottom) = (rect(q.x, r.y + 4.5, q.w, 13.0), rect(q.x, r.y + 17.5, q.w, 12.0));
    let style = theme::small().size(theme::small().size * k.min(1.12));
    let name = ui.p.ellipsize(&s.name, &style, q.w);
    ui.p.text_in(top, Align::Left, &name, &style.color(theme::BONE));
    let style = theme::number().size(10.0 * k.min(1.12));
    let text = ui.p.ellipsize(&s.format(v), &style, q.w);
    ui.p.text_in(bottom, Align::Left, &text, &style.color(theme::BONE_DIM));
}

/// A name and its value in one big line, for seeing them from afar; the
/// name alone where there is no room for both.
fn far_name(ui: &mut Ui, r: Rect, name: &str, value: &str, st: &Style) {
    let r = rect(r.x, r.y, r.w + 6.0, r.h);
    let best = (10.0 / st.zoom).min(r.h * 0.62);
    if best * st.zoom < 5.0 {
        return;
    }
    let (a, b) = (theme::small().color(theme::BONE), theme::number().color(st.hue.base));
    let need = (ui.p.text_width(name, &a.size(best)) + ui.p.text_width(value, &b.size(best))) / best + 0.5;
    let both = (r.w / need).min(best);
    if !value.is_empty() && both * st.zoom >= 6.0 {
        ui.p.text_in(r, Align::Left, name, &a.size(both));
        ui.p.text_in(r, Align::Right, value, &b.size(both));
    } else {
        let a = a.size(best);
        let name = ui.p.ellipsize(name, &a, r.w);
        ui.p.text_in(r, Align::Left, &name, &a);
    }
}

fn tag(ui: &mut Ui, n: &Node, r: Rect, live: &Live, st: &Style) {
    let NodeKind::Prim(prim) = &n.kind else { return };
    let (w, edge) = rim(st);
    // A label tag: cut corners on the left.
    ui.p.plate(r, [3.0, r.h * 0.5, r.h * 0.5, 3.0], theme::PLATE_HI.alpha(0.96), w, edge);
    ui.p.icon(icon(&n.kind), vec2(r.x + 14.0, r.center().y), 12.0, theme::BONE_DIM);
    let q = rect(r.x + 25.0, r.y, r.w - 36.0, r.h);
    let v = live.outs.first().copied().flatten().and_then(|s| s.last().copied());
    let text = v.map_or(String::new(), |v| match prim {
        Prim::VoiceNote if v > 0.5 => note_name(v.round().clamp(0.0, 127.0) as u8),
        Prim::VoiceNote | Prim::VoiceTrigger | Prim::VoiceSyllable | Prim::VoiceGate | Prim::Playing => String::new(),
        Prim::Tempo => format!("{v:.0}"),
        Prim::SampleRate => format!("{:.0}k", v / 1000.0),
        Prim::Beat => format!("{:.1}", v.rem_euclid(1000.0)),
        _ => format!("{v:.2}").replace('-', "−"),
    });
    if let (Prim::VoiceGate | Prim::Playing, Some(v)) = (prim, v) {
        let c = vec2(q.right() - 3.0, r.center().y);
        if v > 0.5 {
            ui.p.with_glow(1.2, |p| p.circle(c, 3.0, st.hue.bright));
        } else {
            ui.p.ring(c, 3.0, 1.0, theme::BONE_FAINT);
        }
    }
    if st.zoom < DETAIL {
        return far_name(ui, q, &title(&n.kind).to_lowercase(), &text, st);
    }
    let style = theme::small().size(theme::small().size * grow(st.zoom).min(1.15));
    ui.p.text_in(q, Align::Left, &title(&n.kind).to_lowercase(), &style.color(theme::BONE));
    ui.p.text_in(q, Align::Right, &text, &theme::number().size(10.5).color(st.hue.base));
}

fn edge(ui: &mut Ui, face: &Face, r: Rect, st: &Style) {
    let (w, edge) = rim(st);
    let input = face.shape == Shape::Input;
    let name = face.inputs.iter().chain(&face.outputs).next().map_or("", |s| &s.name);
    // An arrow into or out of the patch.
    let (y0, y1, m) = (r.y, r.bottom(), r.center().y);
    let k = 9.0;
    let line = [vec2(r.x, y0), vec2(r.right() - k, y0), vec2(r.right(), m), vec2(r.right() - k, y1), vec2(r.x, y1)];
    ui.p.polygon(&line, st.hue.ink);
    ui.p.closed_polyline(&line, (w, if st.selected || st.fault || st.hovered { edge } else { st.hue.dim }));
    if st.zoom > 0.25 {
        let q = rect(r.x + 10.0, r.y, r.w - 20.0, r.h);
        let style = theme::strong().size((9.5 / st.zoom).clamp(12.0, 21.0));
        let s = ui.p.ellipsize(name, &style, q.w);
        ui.p.text_in(q, if input { Align::Left } else { Align::Center }, &s, &style);
    }
}

fn plate(ui: &mut Ui, n: &Node, face: &Face, r: Rect, live: &Live, st: &Style, out: &mut Option<Turned>) {
    let (w, edge) = rim(st);
    let detail = st.zoom >= DETAIL;
    ui.p.plate(r, theme::R_PLATE, theme::PLATE.alpha(0.97), w, edge);
    if face.shape == Shape::Sub {
        // Two layers: there is something underneath.
        ui.p.stroke(r.inset(3.0), theme::R_PLATE - 2.5, ui.p.hair(), theme::EDGE);
    }
    let pic = face.picture.translate(r.min());
    let name = far_title(&n.label, face, st.zoom);
    let view = glass(&n.label, face, st.zoom).translate(r.min());
    let back = if face.shape == Shape::Sub { st.hue.ink.alpha(0.35) } else { theme::FILM.alpha(0.85) };
    ui.p.plate(view, theme::R_CONTROL, back, ui.p.hair(), theme::EDGE);
    if st.zoom > 0.14 {
        let inner = view.inset_xy(8.0, 7.0);
        ui.clip(view, theme::R_CONTROL, |ui| match &n.kind {
            NodeKind::Prim(Prim::Kernel(k)) => {
                if let Some(d) = k.def() {
                    pictures::chip(&mut ui.p, inner, k, d, live, st.hue);
                }
            }
            NodeKind::Prim(Prim::Circuit { circuit, .. }) => {
                super::schematic(&mut ui.p, circuit, inner, st.hue, live.telemetry);
            }
            NodeKind::Sub(s) => {
                let nothing = |_: Port| 0.0;
                let light = live.inside.unwrap_or(&nothing);
                let strength = if st.hovered { 1.0 } else if detail { 0.7 } else { 0.5 };
                xray(&mut ui.p, s, inner, st.hue, strength, light);
                // Too small for strips of their own: what comes out goes
                // right across.
                if !detail && let Some(x) = live.outs.first().copied().flatten() {
                    across(&mut ui.p, view, x, st);
                }
            }
            _ => {}
        });
    }
    if !detail {
        let q = rect(r.x + 10.0, r.y + 4.0, r.w - 20.0, name * 1.35);
        let strong = theme::strong().size(name);
        let used = ui.p.text_in(q, Align::Left, &n.label, &strong);
        if let Some(v) = headline(n, face, live) {
            let style = theme::number().size((name * 0.86).min(11.5 / st.zoom)).color(st.hue.base);
            if ui.p.text_width(&v, &style) + used + name < q.w {
                ui.p.text_in(q, Align::Right, &v, &style);
            }
        }
        return;
    }
    // Head: name, and what it is unless that's the same.
    let head = rect(r.x + 12.0, r.y, r.w - 24.0, HEAD);
    ui.p.icon(icon(&n.kind), vec2(head.x + 7.0, head.center().y), 14.0, theme::BONE_DIM);
    let name = rect(head.x + 22.0, head.y, head.w - 22.0, head.h);
    let what = title(&n.kind);
    let k = grow(st.zoom);
    let strong = theme::strong().size(theme::strong().size * k);
    let shown = ui.p.ellipsize(&n.label, &strong, name.w);
    let used = ui.p.text_in(name, Align::Left, &shown, &strong);
    let small = theme::small().size(10.5 * k).color(theme::BONE_FAINT.mix(theme::BONE_DIM, 0.6));
    if !what.eq_ignore_ascii_case(&n.label) && ui.p.text_width(&what, &small) + used + 14.0 < name.w {
        ui.p.text_in(name, Align::Right, &what, &small);
    }

    for (i, s) in face.inputs.iter().enumerate() {
        input_row(ui, face, i, s, r, live, st, out);
    }
    let beside = face.outputs.first().is_some_and(|o| o.at.y < face.picture.y);
    let label = theme::small().color(theme::BONE_DIM);
    let label = label.size(label.size * grow(st.zoom));
    let wide = face.outputs.iter().map(|o| ui.p.text_width(&o.name, &label)).fold(0.0, f32::max);
    for (i, s) in face.outputs.iter().enumerate() {
        let c = r.min() + s.at;
        if !beside {
            let q = rect(c.x - 92.0, c.y - ROW * 0.5, 80.0, ROW);
            ui.p.text_in(q, Align::Right, &s.name, &label);
            continue;
        }
        // A strip of what comes out.
        let left = r.x + face.column + 6.0;
        let strip = rect(left, c.y - 8.0, c.x - 22.0 - wide - left, 16.0);
        match live.outs.get(i).copied().flatten() {
            Some(x) => strip_scope(&mut ui.p, strip, x, st.hue),
            None => ui.p.hline(strip.x, strip.right(), c.y, ui.p.hair(), theme::EDGE),
        }
        ui.p.text_in(rect(c.x - 92.0, c.y - 10.0, 80.0, 20.0), Align::Right, &s.name, &label);
    }
    let end = face.picture.bottom() + 8.0;
    let space = r.h - end - 10.0;
    if beside && face.shape != Shape::Circuit && space > 34.0 {
        let style = theme::small().color(theme::BONE_FAINT.mix(theme::BONE_DIM, 0.55));
        let mut lines = ui.p.wrap(&explain(&n.kind), &style, pic.w);
        let lh = ui.p.line_height(&style);
        lines.truncate((space / lh) as usize);
        let y = r.bottom() - 12.0 - lh * lines.len() as f32;
        ui.p.paragraph(rect(pic.x, y, pic.w, space), Align::Left, &lines.join(" "), &style);
    }
}

/// Size of the one big name on a plate seen from afar.
fn far_title(label: &str, face: &Face, zoom: f32) -> f32 {
    let wide = label.chars().count().max(4) as f32 * 0.56;
    (13.0 / zoom).min((face.size.x - 20.0) / wide).min(face.size.y * 0.3)
}

/// The pane with the picture, from the node's top left corner: from afar it
/// takes everything below the name.
pub fn glass(label: &str, face: &Face, zoom: f32) -> Rect {
    if zoom >= DETAIL {
        return face.picture;
    }
    let mut q = rect(0.0, 0.0, face.size.x, face.size.y).inset(9.0);
    q.skip_top(far_title(label, face, zoom) * 1.3);
    q
}

/// The one value to know about a chip: its pitch, its cutoff, its time.
fn headline(n: &Node, face: &Face, live: &Live) -> Option<String> {
    if !matches!(n.kind, NodeKind::Prim(Prim::Kernel(_))) {
        return None;
    }
    let tells = |i: &usize| {
        let s = &face.inputs[*i];
        let set = s.rest.as_ref().is_none_or(|r| r.node.is_some());
        s.role == Role::Control && set && s.scale.is_some_and(|s| matches!(s.1, Unit::Hz | Unit::Seconds | Unit::Db | Unit::Semitones))
    };
    // Envelopes have four times and a picture that says it better.
    let times = face.inputs.iter().filter(|s| s.scale.is_some_and(|s| s.1 == Unit::Seconds)).count();
    let i = (0..face.inputs.len()).find(tells).filter(|_| times < 3)?;
    Some(brief(face.inputs[i].scale?.1, *live.values.get(i)?))
}

/// A signal over the whole width of `r`, brightly.
fn across(p: &mut Painter, r: Rect, s: &[f32], st: &Style) {
    if s.len() < SLOW {
        return strip_scope(p, r.inset_xy(8.0, 12.0), s, st.hue);
    }
    let Some((s, peak)) = wave(s, 1000) else { return };
    // Quiet looks quieter, but never like nothing.
    let s: Vec<f32> = s.iter().map(|v| v * peak.powf(0.35).min(1.0)).collect();
    let thick = (0.75 / st.zoom).clamp(1.0, 2.2);
    let mid = r.center().y;
    let n = s.len().max(2) as f32 - 1.0;
    let line: Vec<Vec2> = s.iter().enumerate().map(|(i, v)| vec2(r.x + r.w * i as f32 / n, mid - v * r.h * 0.4)).collect();
    let hue = st.hue;
    p.with_glow(0.9 + peak.min(1.0), |p| p.polyline(&line, (1.5 * thick, hue.base.mix(hue.bright, 0.35 + 0.65 * peak.min(1.0)))));
}

/// Text grows while a patch is seen from afar, as far as there is room.
fn grow(zoom: f32) -> f32 {
    (0.76 / zoom).clamp(1.0, 1.3)
}

/// Slow values come as their course over the last seconds.
const SLOW: usize = 600;

fn strip_scope(p: &mut Painter, r: Rect, s: &[f32], hue: Hue) {
    if s.len() < SLOW {
        let top = s.iter().fold(1.0f32, |m, v| m.max(v.abs()));
        let low = s.iter().any(|v| *v < 0.0);
        let y = |v: f32| if low { r.center().y - v / top * r.h * 0.5 } else { r.bottom() - v / top * r.h };
        let n = s.len().max(2) as f32 - 1.0;
        if s.iter().all(|v| (v - s[0]).abs() < 1e-3 * top) {
            return p.hline(r.x, r.right(), r.center().y, 1.0, hue.dim.alpha(0.7));
        }
        let line: Vec<Vec2> = s.iter().enumerate().map(|(i, v)| vec2(r.x + r.w * i as f32 / n, y(*v))).collect();
        return p.with_glow(0.5, |p| p.polyline(&line, (1.3, hue.base)));
    }
    p.hline(r.x, r.right(), r.center().y, p.hair(), theme::EDGE);
    let Some((s, peak)) = wave(s, 900) else { return };
    let tall = height(peak);
    let s: Vec<f32> = s.iter().map(|v| v * tall).collect();
    p.with_opacity((tall * 2.5).min(1.0), |p| scope(p, r, &s, hue));
}

/// The first `most` samples of a sound from where it crosses the middle, two
/// at a time and as tall as 1, and its peak. `None` if it would be a straight
/// line: what an effect does between two notes is often a tiny constant or a
/// hiss far below hearing.
fn wave(s: &[f32], most: usize) -> Option<(Vec<f32>, f32)> {
    let mean = s.iter().sum::<f32>() / s.len().max(1) as f32;
    let s: Vec<f32> = s.iter().map(|v| v - mean).collect();
    let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if height(peak) < 0.12 {
        return None;
    }
    let from = trigger(&s);
    let cut = &s[from..(from + most).min(s.len())];
    Some((cut.iter().step_by(2).map(|v| v / peak).collect(), peak))
}

/// Share of a strip that a sound fills.
fn height(peak: f32) -> f32 {
    (peak / 0.25).min(1.0).sqrt()
}

#[allow(clippy::too_many_arguments)]
fn input_row(ui: &mut Ui, face: &Face, i: usize, s: &Socket, r: Rect, live: &Live, st: &Style, out: &mut Option<Turned>) {
    let c = r.min() + s.at;
    let row = rect(r.x + 12.0, c.y - ROW * 0.5, face.column - 16.0, ROW);
    let k = grow(st.zoom);
    let number = theme::number().size(10.5 * k);
    let has_value = s.role != Role::Audio;
    let mut hot = false;
    if has_value {
        let dial = rect(row.right() - 14.0, c.y - 6.5, 13.0, 13.0);
        let text_at = rect(row.x, row.y, row.w - 19.0, row.h);
        match &s.rest {
            Some(rest) => {
                let set = rest.node.is_some();
                let text = brief(rest.unit, rest.value);
                let entry = rect(row.right() - 70.0, row.y + 1.0, 70.0, row.h - 2.0);
                let hue = if set { st.hue } else { theme::NEUTRAL };
                let (t, typing, h) = value(ui, face, i, rest.clone(), row, dial, entry, hue, &s.name);
                hot = h;
                if t.is_some() {
                    *out = t;
                }
                if !typing {
                    let c = if set || hot { theme::BONE } else { theme::BONE_FAINT.mix(theme::BONE_DIM, 0.5) };
                    ui.p.text_in(text_at, Align::Right, &text, &number.color(c));
                }
            }
            None => {
                // Driven by a cable: what arrives, as a dial that turns by itself.
                let v = live.values.get(i).copied().unwrap_or(0.0);
                let facts = face_range(face, i, v);
                ui.p.text_in(text_at, Align::Right, &brief(facts.1, v), &number.color(st.hue.base));
                let t = facts.0;
                let q = rect(dial.x + 0.5, dial.y + 5.0, 12.0, 3.0);
                ui.p.fill(q, 1.5, theme::EDGE);
                let w = (q.w * t).max(1.5);
                let h = st.hue;
                ui.p.with_glow(0.5, |p| p.fill(rect(q.x, q.y, w, q.h), 1.5, h.base));
            }
        }
    }
    let ink = if hot { theme::BONE } else { theme::BONE_DIM.mix(theme::BONE, 0.35) };
    let style = theme::small().size(theme::small().size * k).color(ink);
    let room = if has_value { row.w - 60.0 } else { row.w };
    let name = ui.p.ellipsize(&s.name, &style, room.max(40.0));
    ui.p.text_in(row, Align::Left, &name, &style);
}

/// Position 0..1 of a cabled input's value, and its unit.
fn face_range(face: &Face, i: usize, v: f32) -> (f32, Unit) {
    face.inputs[i].scale.map_or((v.abs().min(1.0), Unit::None), |(r, u)| (r.position(v), u))
}

/// A tiny picture of a kind of node, for the palette.
pub fn mini(ui: &mut Ui, kind: &NodeKind, r: Rect, hue: Hue, time: f32) {
    match kind {
        NodeKind::Prim(Prim::Kernel(k)) => {
            let Some(d) = k.def() else { return };
            let live = Live { values: d.inputs.iter().map(|i| i.default).collect(), time, ..Default::default() };
            ui.clip(r, 2.0, |ui| pictures::chip(&mut ui.p, r, k, d, &live, hue));
        }
        NodeKind::Prim(Prim::Circuit { circuit, .. }) => super::schematic(&mut ui.p, circuit, r, hue, &[]),
        NodeKind::Prim(p) => symbol(&mut ui.p, p, r.centered(r.h.min(r.w) * 1.1, r.h * 0.6), hue, None),
        NodeKind::Sub(s) => xray(&mut ui.p, s, r, hue, 1.0, &|_| 0.0),
        other => ui.p.icon(icon(other), r.center(), 16.0, theme::BONE_DIM),
    }
}

#[cfg(test)]
mod tests {
    use super::{height, wave};

    #[test]
    fn a_strip_shows_a_wave_or_nothing() {
        let tone = |level: f32, off: f32| -> Vec<f32> { (0..2048).map(|i| off + level * (i as f32 * 0.05).sin()).collect() };
        // What is left of a distorted bass between two notes, in "Undertow".
        assert!(wave(&tone(0.0, -0.0008), 900).is_none());
        assert!(wave(&tone(0.0, 0.3), 900).is_none());
        assert!(wave(&tone(0.0008, 0.0), 900).is_none());
        for (level, off) in [(0.01, 0.0), (0.05, 0.4), (0.25, 0.0), (0.9, -0.1)] {
            let (s, peak) = wave(&tone(level, off), 900).unwrap();
            let top = s.iter().fold(0.0f32, |m, v| m.max(v.abs())) * height(peak);
            // At least two of the strip's sixteen points.
            assert!((0.125..=1.0).contains(&top), "{level}: {top}");
        }
        assert!(wave(&[], 900).is_none());
    }
}
