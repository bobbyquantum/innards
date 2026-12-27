//! How the nodes of a patch look: their size, sockets and pictures.
//!
//! [`Scene`] is the geometry of a whole patch, computed once per edit;
//! [`draw`] paints one node of it.

mod arrange;
mod draw;
pub mod layouts;
mod pictures;
mod route;
mod scene;
mod schematic;
#[cfg(test)]
mod tests;

pub use draw::{Live, Style, Turned, brief, capital, draw, glass, mini, socket, symbol};
pub use pictures::unit_curve;
pub use scene::{Item, Outline, Scene, Wire, keep_outline, outline, outline_scale, outline_soon, unplaced, xray};
pub use schematic::schematic;

use std::collections::HashMap;

use innards_dsp::PortDef;
use innards_engine::{Curve, Node, NodeId, NodeKind, ParamSpec, Patch, Port, Prim};
use innards_ui::widgets::{Unit, ValueRange};
use innards_ui::{Icon, Rect, Vec2, rect, vec2};

/// What runs through a socket; told apart by its shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Sound: a big ring.
    Audio,
    /// A value that moves something: a small ring.
    Control,
    /// Gates and triggers: a diamond.
    Trigger,
}

/// The value an input has while nothing is plugged in.
#[derive(Clone, Debug)]
pub struct Rest {
    pub range: ValueRange,
    pub unit: Unit,
    pub default: f32,
    pub value: f32,
    /// The constant node that sets it, drawn as part of this socket.
    pub node: Option<NodeId>,
}

impl Rest {
    pub fn text(&self) -> String {
        self.unit.format(self.value)
    }
}

#[derive(Clone, Debug)]
pub struct Socket {
    pub name: String,
    /// From the node's top left corner.
    pub at: Vec2,
    pub role: Role,
    pub doc: String,
    /// Its sensible range, for inputs.
    pub scale: Option<(ValueRange, Unit)>,
    /// Inputs without a cable only.
    pub rest: Option<Rest>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Round, with the sign of the operation.
    Math,
    /// Its curve and name.
    Function,
    /// Three inputs with names.
    Rows,
    Number,
    Knob,
    /// What a voice or the song provides.
    Tag,
    Input,
    Output,
    /// A plate; `true` with the picture beside the sockets.
    Chip(bool),
    Sub,
    Circuit,
}

impl Shape {
    pub fn is_plate(self) -> bool {
        matches!(self, Shape::Chip(_) | Shape::Sub | Shape::Circuit)
    }
}

#[derive(Clone, Debug)]
pub struct Face {
    pub shape: Shape,
    pub size: Vec2,
    pub inputs: Vec<Socket>,
    pub outputs: Vec<Socket>,
    /// Where the picture goes, from the top left corner.
    pub picture: Rect,
    /// Width of the column with the inputs' names and values.
    pub column: f32,
}

/// Height of a row with a socket on a plate.
pub const ROW: f32 = 20.0;
pub const HEAD: f32 = 34.0;

/// The icon of a kernel group.
pub fn group_icon(group: &str) -> Icon {
    match group {
        "oscillator" => Icon::Sine,
        "physical" => Icon::Drum,
        "sampler" => Icon::Sampler,
        "filter" => Icon::Envelope,
        "time" => Icon::Clock,
        "dynamics" => Icon::Fader,
        "space" => Icon::Layers,
        "pitch" => Icon::Note,
        "spectral" => Icon::Pads,
        "voice" => Icon::Voice,
        "modulation" => Icon::Automation,
        _ => Icon::Chip,
    }
}

pub fn icon(kind: &NodeKind) -> Icon {
    match kind {
        NodeKind::Sub(_) => Icon::XRay,
        NodeKind::Input(_) => Icon::Plug,
        NodeKind::Output(_) => Icon::Speaker,
        NodeKind::Prim(p) => match p {
            Prim::Kernel(k) => k.def().map_or(Icon::Chip, |d| group_icon(d.group)),
            Prim::Circuit { .. } => Icon::Circuit,
            Prim::Param(_) => Icon::Knob,
            Prim::Const(_) => Icon::Tag,
            Prim::VoiceSum => Icon::Mixer,
            Prim::Delay1 => Icon::Clock,
            p if p.is_poly_source() => Icon::Piano,
            Prim::Tempo | Prim::Beat | Prim::Playing | Prim::SampleRate => Icon::Tempo,
            Prim::ModWheel => Icon::Automation,
            _ => Icon::Plus,
        },
    }
}

/// What a node does, in one or two sentences.
pub fn explain(kind: &NodeKind) -> String {
    use Prim::*;
    let s = match kind {
        NodeKind::Sub(p) if p.meta.blurb.is_empty() => {
            return format!("A patch of its own with {} parts. Double-click to look inside.", p.nodes.len());
        }
        NodeKind::Sub(p) => return p.meta.blurb.clone(),
        NodeKind::Input(_) => "What comes in from outside.",
        NodeKind::Output(_) => "What goes out.",
        NodeKind::Prim(p) => match p {
            Kernel(k) => return k.def().map_or("A chip this version doesn't know.".into(), |d| plain(d.doc)),
            Circuit { circuit, .. } if circuit.blurb.is_empty() => {
                "An electrical circuit, solved in real time. Double-click to open it."
            }
            Circuit { circuit, .. } => return circuit.blurb.clone(),
            Param(p) if p.doc.is_empty() => "A knob on the front of the device.",
            Param(p) => return p.doc.clone(),
            Const(_) => "A number that doesn't change.",
            SampleRate => "Samples per second of the sound card.",
            Tempo => "The song's tempo in beats per minute.",
            Beat => "Position in the song, in beats. Keeps counting while stopped.",
            Playing => "1 while the song plays, 0 while it's stopped.",
            ModWheel => "The modulation wheel, 0 to 1.",
            AudioIn(_) => "Sound from outside.",
            VoiceNote => "Which note each voice plays: 60 is middle C, 12 is an octave.",
            VoiceGate => "1 while the key is held, 0 after it's released.",
            VoiceVelocity => "How hard the key was hit, 0 to 1.",
            VoiceTrigger => "A single tick at the start of every note.",
            VoiceRandom => "A random number from −1 to 1, new for every note.",
            VoiceUnison => "Where a voice sits in the unison stack, −1 to 1.",
            VoicePressure => "How hard the key is pressed after the hit, 0 to 1.",
            VoiceSyllable => "The syllable to sing, for the singer.",
            VoiceSlide => "How far a slide still has to go, in semitones; 0 when it has arrived.",
            Add => "Adds two signals: mixes sounds, shifts values.",
            Sub => "The first minus the second.",
            Mul => "Multiplies: sets the level of a sound, or lets one signal control another's.",
            Div => "The first divided by the second.",
            Min => "The smaller of the two.",
            Max => "The larger of the two.",
            Gt => "1 while a is greater than b, else 0.",
            Select => "Passes a while the condition is above 0.5, else b.",
            Mix => "Blends from a to b as t goes from 0 to 1.",
            Clamp => "Keeps a signal between a low and a high limit.",
            Floor => "Rounds down to a whole number.",
            Wrap => "The part after the decimal point: turns a ramp into a saw.",
            Abs => "Drops the sign: folds the lower half up.",
            Sqrt => "The square root.",
            Sin2Pi => "A sine wave from a phase counted in cycles.",
            Tanh => "Soft saturation: bends loud peaks towards ±1.",
            Exp2 => "Two to the power of the input: turns octaves into ratios.",
            Log2 => "The opposite of a power of two: turns ratios into octaves.",
            Delay1 => "Waits one sample. The only way to close a feedback loop.",
            VoiceSum => "Adds all voices together, from many strands to one.",
        },
    };
    s.into()
}

/// Name of a kind for people, e.g. `Ladder filter`.
/// What to call a node in a sentence.
pub fn name_of(n: &innards_engine::Node) -> String {
    match &n.kind {
        // Labels nobody chose: "mul#3", "voice.gate".
        NodeKind::Prim(p) if !matches!(p, Prim::Kernel(_) | Prim::Param(_)) && n.label.contains(['#', '.']) => title(&n.kind).to_lowercase(),
        _ => n.label.clone(),
    }
}

pub fn title(kind: &NodeKind) -> String {
    use Prim::*;
    let s = match kind {
        NodeKind::Sub(p) => return p.name.clone(),
        NodeKind::Input(_) => "Input",
        NodeKind::Output(_) => "Output",
        NodeKind::Prim(p) => match p {
            Kernel(k) => return k.def().map_or(k.kind.clone(), |d| d.title.to_string()),
            Circuit { circuit, .. } => return circuit.name.clone(),
            Param(_) => "Knob",
            Const(_) => "Number",
            SampleRate => "Sample rate",
            Tempo => "Tempo",
            Beat => "Beat",
            Playing => "Playing",
            ModWheel => "Mod wheel",
            AudioIn(_) => "Audio in",
            VoiceNote => "Note",
            VoiceGate => "Gate",
            VoiceVelocity => "Velocity",
            VoiceTrigger => "Trigger",
            VoiceRandom => "Random",
            VoiceUnison => "Unison",
            VoicePressure => "Pressure",
            VoiceSyllable => "Syllable",
            VoiceSlide => "Slide",
            Add => "Add",
            Sub => "Subtract",
            Mul => "Multiply",
            Div => "Divide",
            Min => "Minimum",
            Max => "Maximum",
            Gt => "Greater than",
            Select => "Select",
            Mix => "Mix",
            Clamp => "Clamp",
            Floor => "Floor",
            Wrap => "Wrap",
            Abs => "Absolute",
            Sqrt => "Square root",
            Sin2Pi => "Sine",
            Tanh => "Tanh",
            Exp2 => "Power of two",
            Log2 => "Log of two",
            Delay1 => "One sample delay",
            VoiceSum => "Sum voices",
        },
    };
    s.into()
}

/// The palette section a primitive belongs to.
pub fn family(p: &Prim) -> &'static str {
    match p {
        Prim::Const(_) | Prim::Param(_) => "Values",
        Prim::Tempo | Prim::Beat | Prim::Playing | Prim::ModWheel | Prim::SampleRate => "Song",
        Prim::VoiceSum => "Voice",
        p if p.is_poly_source() => "Voice",
        _ => "Maths",
    }
}

fn unit_of(name: &str, doc: &str, max: f32) -> Unit {
    if name == "ratio" {
        return Unit::None;
    }
    let first = doc.split([',', ';', ':', ' ']).next().unwrap_or("");
    if name == "hz" || name.contains("freq") || name == "cutoff" || name == "centre" || first == "Hz" || doc.contains(" in Hz") {
        Unit::Hz
    } else if first == "seconds" || (doc.contains("seconds") && max <= 60.0) {
        Unit::Seconds
    } else if first == "dB" || doc.contains(" dB") && max > 1.0 {
        Unit::Db
    } else if first == "semitones" {
        Unit::Semitones
    } else {
        Unit::None
    }
}

fn spread(min: f32, max: f32) -> ValueRange {
    if min > 0.0 && max / min >= 50.0 {
        ValueRange::log(min, max)
    } else if min == 0.0 && max >= 2.0 && max.fract() == 0.0 && max < 60.0 {
        ValueRange::power(min, max, 2.0)
    } else {
        ValueRange::linear(min, max)
    }
}

/// The range of a knob for people.
pub fn param_range(s: &ParamSpec) -> ValueRange {
    match s.curve {
        Curve::Log if s.min > 0.0 => ValueRange::log(s.min, s.max),
        Curve::Log => ValueRange::power(s.min, s.max, 4.0),
        Curve::Steps | Curve::Switch => ValueRange::stepped(s.min, s.max, 1.0),
        Curve::Linear => ValueRange::linear(s.min, s.max),
    }
}

pub fn param_unit(s: &ParamSpec) -> Unit {
    use innards_engine::Unit as U;
    match s.unit {
        U::None | U::Beats => Unit::None,
        U::Percent => Unit::Percent,
        U::Hz => Unit::Hz,
        U::Seconds => Unit::Seconds,
        U::Db => Unit::Db,
        U::Semitones => Unit::Semitones,
        U::Cents => Unit::Cents,
        U::Ratio => Unit::Ratio,
        U::Volts => Unit::Suffix(" V"),
        U::Millis => Unit::Suffix(" ms"),
        U::Metres => Unit::Suffix(" m"),
        U::Ips => Unit::Suffix(" in/s"),
    }
}

/// A range to turn a number in that has none of its own.
pub fn free_range(v: f32) -> ValueRange {
    let mut m = 1.0;
    while m < v.abs() * 1.5 {
        m *= 10.0;
    }
    ValueRange::linear(-m, m)
}

/// Range, unit, resting value and explanation of an input.
pub fn input_facts(p: &Patch, to: Port) -> Option<(ValueRange, Unit, f32, String)> {
    let from_def = |d: &PortDef| (spread(d.min, d.max), unit_of(d.name, d.doc, d.max), d.default, plain(d.doc));
    match &p.node(to.node)?.kind {
        NodeKind::Prim(Prim::Kernel(k)) => k.def()?.inputs.get(to.port).map(from_def),
        NodeKind::Prim(Prim::Circuit { circuit, .. }) => {
            let i = circuit.inputs().into_iter().nth(to.port)?;
            Some((ValueRange::linear(i.min, i.max), Unit::None, i.default, String::new()))
        }
        NodeKind::Prim(x) => {
            let v = x.input_default(to.port);
            Some((free_range(v), Unit::None, v, String::new()))
        }
        NodeKind::Sub(inner) => {
            let input = inner.nodes.iter().find(|n| matches!(n.kind, NodeKind::Input(i) if i == to.port))?;
            let user = inner.edges.iter().find(|e| e.from.node == input.id);
            let facts = user.and_then(|e| input_facts(inner, e.to));
            // An open input of a sub-patch reads 0, whatever is inside.
            let facts = facts.map_or((ValueRange::UNIT, Unit::None, 0.0, String::new()), |f| (f.0, f.1, 0.0, f.3));
            // Behind some maths, the name still says what it is.
            Some(match inner.inputs.get(to.port).and_then(|n| by_name(n)) {
                Some((range, unit, doc)) if facts.3.is_empty() => (range, unit, 0.0, doc.into()),
                _ => facts,
            })
        }
        _ => None,
    }
}

/// What an input of that name usually is.
fn by_name(name: &str) -> Option<(ValueRange, Unit, &'static str)> {
    let r = ValueRange::linear;
    Some(match name {
        "hz" | "cutoff" | "damping" | "freq" => (ValueRange::log(20.0, 20_000.0), Unit::Hz, "frequency"),
        "semitones" => (r(-36.0, 36.0), Unit::Semitones, "up or down in semitones"),
        "cents" => (r(-100.0, 100.0), Unit::Cents, "fine tuning, hundredths of a semitone"),
        "octaves" => (r(-8.0, 8.0), Unit::None, "how far it moves, in octaves"),
        "seconds" | "time" => (ValueRange::power(0.0, 10.0, 3.0), Unit::Seconds, "seconds"),
        "beats" => (ValueRange::power(0.0, 16.0, 2.0), Unit::None, "beats of the song; ¼ is a sixteenth"),
        "per beat" => (ValueRange::power(0.25, 16.0, 2.0), Unit::None, "how many in a beat"),
        "by" => (r(-1.0, 1.0), Unit::None, "what moves it: an envelope, an LFO, velocity"),
        "depth" => (r(-2.0, 2.0), Unit::None, "how much of it; below 0 the other way round"),
        "drive" => (ValueRange::power(0.0, 12.0, 2.0), Unit::None, "how hard it is pushed in"),
        "pan" => (r(-1.0, 1.0), Unit::None, "−1 left, 0 middle, 1 right"),
        "shift" => (r(-1.0, 1.0), Unit::None, "off centre: adds even overtones"),
        "feedback" => (r(0.0, 1.0), Unit::None, "how much goes round again"),
        "touch" => (ValueRange::UNIT, Unit::None, "0: all keys are equally loud, 1: as hard as they're hit"),
        "length" => (ValueRange::UNIT, Unit::None, "how much of each step sounds"),
        "gate" => (ValueRange::UNIT, Unit::None, "above ½ while a key is held"),
        "in" | "left" | "right" => (r(-1.0, 1.0), Unit::None, "sound"),
        n if n.starts_with("in ") => (r(-1.0, 1.0), Unit::None, "sound"),
        n if n.starts_with("level") => (ValueRange::power(0.0, 2.0, 2.0), Unit::None, "loudness: 0 silent, 1 unchanged"),
        _ => return None,
    })
}

/// Explanations are written with `names` marked; on screen they are quoted.
pub fn plain(doc: &str) -> String {
    let mut open = false;
    let quote = |c| {
        if c != '`' {
            return c;
        }
        open = !open;
        if open { '“' } else { '”' }
    };
    doc.chars().map(quote).collect()
}

/// What an input does and how far it goes, as sentences.
pub fn about(s: &Socket) -> String {
    if s.doc.is_empty() {
        return String::new();
    }
    let far = s.scale.as_ref().filter(|_| s.role != Role::Audio).map_or(String::new(), |(r, u)| format!("From {}. ", reach(r, *u)));
    format!("{}. {far}", capital(s.doc.trim_end_matches('.')))
}

/// "20 Hz to 20 kHz".
pub fn reach(range: &ValueRange, unit: Unit) -> String {
    format!("{} to {}", brief(unit, range.min), brief(unit, range.max))
}

pub fn role(name: &str, range: Option<&ValueRange>, output: bool) -> Role {
    let name = name.to_lowercase();
    let is = |l: &[&str]| l.contains(&name.as_str());
    if is(&["gate", "trig", "sync", "reset", "trigger", "freeze", "clear", "record", "hold", "playing", "step", "voiced", "click"]) {
        return Role::Trigger;
    }
    if is(&["gain", "value", "phase", "unipolar", "position", "env", "db", "note", "hz", "pitch", "track", "held"]) {
        return Role::Control;
    }
    let starts = |l: &[&str]| l.iter().any(|s| name.starts_with(s));
    match range {
        Some(r) if !output && r.min < 0.0 && (is(&["in", "left", "right", "l", "r"]) || starts(&["dry", "wet", "side", "carrier"])) => Role::Audio,
        Some(r) if !output => {
            let listens = is(&["voice", "a", "b"]) || starts(&["in ", "a ", "b "]);
            if r.min == -1.0 && r.max == 1.0 && listens { Role::Audio } else { Role::Control }
        }
        _ => Role::Audio,
    }
}

/// Constants that are drawn as the value of the one input they feed: those
/// nobody has given a place of their own.
pub fn docks(p: &Patch) -> HashMap<NodeId, Port> {
    let mut users: HashMap<NodeId, (usize, Port)> = HashMap::new();
    for e in &p.edges {
        let u = users.entry(e.from.node).or_insert((0, e.to));
        u.0 += 1;
    }
    let loose = |n: &&Node| n.pos.is_none() && !n.off && matches!(n.kind, NodeKind::Prim(Prim::Const(_)));
    let fits = |to: Port| p.node(to.node).is_some_and(|n| !matches!(n.kind, NodeKind::Output(_)));
    p.nodes
        .iter()
        .filter(loose)
        .filter_map(|n| users.get(&n.id).filter(|u| u.0 == 1 && fits(u.1)).map(|u| (n.id, u.1)))
        .collect()
}

impl Face {
    /// The face of `n`. `rest(port)` tells whether an input is open, and
    /// with which constant docked to it.
    pub fn new(p: &Patch, n: &Node, rest: &dyn Fn(usize) -> Option<Option<(NodeId, f32)>>) -> Face {
        let kind = &n.kind;
        let ins = kind.num_inputs();
        let names: Vec<String> = (0..ins).map(|i| p.input_name(Port { node: n.id, port: i })).collect();
        let mut inputs: Vec<Socket> = names
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let facts = input_facts(p, Port { node: n.id, port: i });
                let named = matches!(kind, NodeKind::Prim(Prim::Kernel(_) | Prim::Circuit { .. }) | NodeKind::Sub(_));
                let role = if named { role(&name, facts.as_ref().map(|f| &f.0), false) } else { Role::Audio };
                let doc = facts.as_ref().map_or(String::new(), |f| f.3.clone());
                let scale = facts.as_ref().map(|f| (f.0, f.1));
                let rest = facts.zip(rest(i)).map(|((range, unit, default, _), docked)| {
                    let value = docked.map_or(default, |d| d.1);
                    let range = if named { range } else { free_range(value) };
                    Rest { range, unit, default, value, node: docked.map(|d| d.0) }
                });
                Socket { name, at: Vec2::ZERO, role, doc, scale, rest }
            })
            .collect();
        let outs = match kind {
            NodeKind::Sub(s) => s.outputs.clone(),
            NodeKind::Prim(x) => x.output_names(),
            NodeKind::Input(i) => vec![p.inputs.get(*i).cloned().unwrap_or_default()],
            NodeKind::Output(_) => vec![],
        };
        let mut outputs: Vec<Socket> = outs
            .into_iter()
            .map(|name| {
                let role = role(&name, None, true);
                Socket { name, at: Vec2::ZERO, role, doc: String::new(), scale: None, rest: None }
            })
            .collect();

        let mut place = |w: f32, h: f32, ys: &[f32]| {
            for (s, y) in inputs.iter_mut().zip(ys) {
                s.at = vec2(0.0, *y);
            }
            if let Some(o) = outputs.first_mut() {
                o.at = vec2(w, h * 0.5);
            }
            vec2(w, h)
        };
        let mut picture = Rect::ZERO;
        let mut column = 0.0;
        use Prim::*;
        let (shape, size) = match kind {
            NodeKind::Input(_) => (Shape::Input, place(92.0, 30.0, &[])),
            NodeKind::Output(_) => (Shape::Output, place(92.0, 30.0, &[15.0])),
            NodeKind::Prim(x) if x.arity() == 0 && !matches!(x, Kernel(_) | Circuit { .. }) => match x {
                Const(_) => (Shape::Number, place(68.0, 26.0, &[])),
                Param(_) => (Shape::Knob, place(156.0, 34.0, &[])),
                _ => (Shape::Tag, place(104.0, 28.0, &[])),
            },
            NodeKind::Prim(x) if x.arity() == 1 && !matches!(x, Kernel(_) | Circuit { .. }) => {
                (Shape::Function, place(84.0, 36.0, &[18.0]))
            }
            NodeKind::Prim(Select | Mix | Clamp) => (Shape::Rows, place(112.0, 62.0, &[13.0, 31.0, 49.0])),
            NodeKind::Prim(x) if x.arity() == 2 && !matches!(x, Kernel(_) | Circuit { .. }) => {
                let set = |i: usize| rest(i).is_some();
                let size = place(if set(0) || set(1) { 84.0 } else { 40.0 }, 40.0, &[11.0, 29.0]);
                // The input with a number of its own steps aside, so that
                // a chain of these runs straight.
                let aside = if set(1) { 1 } else { 0 };
                if set(0) != set(1) {
                    inputs[1 - aside].at = vec2(0.0, 20.0);
                    inputs[aside].at = vec2(13.0, if aside == 1 { 38.5 } else { 1.5 });
                }
                (Shape::Math, size)
            }
            _ => {
                let chip = matches!(kind, NodeKind::Prim(Kernel(_)));
                let plain = inputs.iter().all(|s| s.role == Role::Audio);
                let wide = |l: &[Socket]| l.iter().map(|s| s.name.chars().count()).max().unwrap_or(0) as f32 * 6.5;
                let names = wide(&inputs) + 22.0;
                column = if inputs.is_empty() { 8.0 } else if plain { names.max(50.0) } else { (names + 72.0).clamp(124.0, 204.0) };
                let (ni, no) = (inputs.len(), outputs.len());
                let beside = !chip || ni >= 7;
                let row = |i: usize, top: f32| top + ROW * (i as f32 + 0.5);
                let size = if !chip && ni <= no.max(3) {
                    // Few inputs: the picture has the whole width below them.
                    let w = (column + wide(&outputs) + 116.0).max(250.0);
                    let top = HEAD + 2.0;
                    let rows = ni.max(no) as f32 * ROW + 6.0;
                    picture = rect(12.0, top + rows, w - 24.0, 112.0);
                    for (i, s) in inputs.iter_mut().enumerate() {
                        s.at = vec2(0.0, row(i, top));
                    }
                    for (i, s) in outputs.iter_mut().enumerate() {
                        s.at = vec2(w, row(i, top));
                    }
                    vec2(w, picture.bottom() + 12.0)
                } else if beside {
                    // What comes out is level with what goes in, so that
                    // chains run straight; the picture is below.
                    let w = column + if chip { 236.0 } else { 216.0 };
                    let top = HEAD + 2.0;
                    let above = no as f32 * ROW + if no > 0 { 6.0 } else { 0.0 };
                    let h = (ni as f32 * ROW).max(above + if chip { 104.0 } else { 112.0 }) + HEAD + 12.0;
                    let ph = h - HEAD - 14.0 - above;
                    picture = rect(column + 6.0, top + above, w - column - 18.0, if chip { ph.min(196.0) } else { ph });
                    for (i, s) in inputs.iter_mut().enumerate() {
                        s.at = vec2(0.0, row(i, top));
                    }
                    for (i, s) in outputs.iter_mut().enumerate() {
                        s.at = vec2(w, row(i, top));
                    }
                    vec2(w, h)
                } else {
                    let w = (column + wide(&outputs) + 26.0).max(196.0);
                    picture = rect(12.0, HEAD + 2.0, w - 24.0, 84.0);
                    let top = picture.bottom() + 8.0;
                    for (i, s) in inputs.iter_mut().enumerate() {
                        s.at = vec2(0.0, row(i, top));
                    }
                    for (i, s) in outputs.iter_mut().enumerate() {
                        s.at = vec2(w, row(i, top));
                    }
                    vec2(w, top + ROW * ni.max(no).max(1) as f32 + 10.0)
                };
                let shape = match kind {
                    NodeKind::Sub(_) => Shape::Sub,
                    NodeKind::Prim(Circuit { .. }) => Shape::Circuit,
                    _ => Shape::Chip(beside),
                };
                (shape, size)
            }
        };
        Face { shape, size, inputs, outputs, picture, column }
    }

    /// The part of a row that turns the value of input `i`.
    pub fn value_rect(&self, i: usize) -> Rect {
        let s = &self.inputs[i];
        match self.shape {
            Shape::Math => rect(10.0, 0.0, self.size.x - 22.0, self.size.y),
            Shape::Rows => rect(10.0, s.at.y - 9.0, 62.0, 18.0),
            _ => rect(12.0, s.at.y - ROW * 0.5, self.column - 14.0, ROW),
        }
    }
}
