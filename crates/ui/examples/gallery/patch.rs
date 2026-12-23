//! Inside a device: its patch, on a canvas that pans and zooms.

use innards_ui::widgets::*;
use innards_ui::*;

use crate::fake;

struct Node {
    name: &'static str,
    icon: Icon,
    at: Vec2,
    knobs: &'static [&'static str],
    values: [f32; 3],
    scope: Option<(f32, f32)>,
}

pub struct State {
    canvas: Canvas,
    nodes: Vec<Node>,
    selected: usize,
}

/// From node, to node, input index, kind.
const WIRES: [(usize, usize, usize, CableKind); 10] = [
    (0, 1, 0, CableKind::Mono),
    (0, 2, 0, CableKind::Poly),
    (1, 3, 0, CableKind::Mono),
    (2, 3, 1, CableKind::Poly),
    (4, 3, 2, CableKind::Constant),
    (3, 5, 0, CableKind::Poly),
    (3, 6, 0, CableKind::Poly),
    (5, 7, 0, CableKind::Poly),
    (6, 7, 1, CableKind::Mono),
    (4, 6, 1, CableKind::Unused),
];

impl Default for State {
    fn default() -> Self {
        let node = |name, icon, x, y, knobs, scope| Node {
            name,
            icon,
            at: vec2(x, y),
            knobs,
            values: [0.62, 0.35, 0.74],
            scope,
        };
        Self {
            canvas: Canvas::default(),
            nodes: vec![
                node("Note", Icon::Piano, 0.0, 190.0, &["Glide"], None),
                node(
                    "Mallet",
                    Icon::Noise,
                    230.0,
                    40.0,
                    &["Hard", "Noise"],
                    Some((9.0, 0.8)),
                ),
                node("Pitch", Icon::Sine, 230.0, 300.0, &["Tune", "Drift"], None),
                node(
                    "Glass modes",
                    Icon::Synth,
                    500.0,
                    130.0,
                    &["Size", "Bright", "Decay"],
                    Some((3.0, 0.62)),
                ),
                node("Damage", Icon::Knob, 230.0, 460.0, &["Damage"], None),
                node(
                    "Cracks",
                    Icon::Diode,
                    800.0,
                    20.0,
                    &["Drive", "Bias"],
                    Some((5.0, 0.75)),
                ),
                node(
                    "Rattle",
                    Icon::Steps,
                    800.0,
                    310.0,
                    &["Loose", "Rate"],
                    Some((7.0, 0.5)),
                ),
                node("Out", Icon::Speaker, 1080.0, 180.0, &["Spread"], None),
            ],
            selected: 3,
        }
    }
}

impl Node {
    fn rect(&self) -> Rect {
        let w = 40.0 + 60.0 * self.knobs.len().max(2) as f32;
        let h = 34.0 + 84.0 + if self.scope.is_some() { 72.0 } else { 0.0 };
        rect(self.at.x, self.at.y, w, h)
    }
    fn output(&self) -> Vec2 {
        let r = self.rect();
        vec2(r.right(), r.y + 17.0)
    }
    fn input(&self, i: usize) -> Vec2 {
        let r = self.rect();
        vec2(r.x, r.y + 17.0 + 30.0 * i as f32)
    }
}

pub fn view(ui: &mut Ui, r: Rect, s: &mut State) {
    let h = theme::track_hue(1);
    let world = s.nodes.iter().map(Node::rect).reduce(|a, b| a.union(b));
    s.canvas.fit_once(r, world.unwrap_or(r), 64.0);
    let State {
        canvas,
        nodes,
        selected,
    } = s;
    let zoom = canvas.zoom;
    canvas.show(ui, "patch", r, |ui, _| {
        grid(ui, zoom);
        let t = ui.time() as f32;
        for (k, (from, to, input, kind)) in WIRES.into_iter().enumerate() {
            let sig = fake::tone(360, 5.0 + k as f32, 0.45, t * 2.0 + k as f32 * 0.2);
            Cable::new(nodes[from].output(), nodes[to].input(input), h)
                .kind(kind)
                .signal(&sig)
                .swing(9.0)
                .width(2.0)
                .lit(from == *selected || to == *selected)
                .draw(&mut ui.p);
        }
        for (i, n) in nodes.iter_mut().enumerate() {
            let r = n.rect();
            let resp = ui.interact(ui.id(("node", i)), r, Sense::CLICK | Sense::DRAG);
            n.at += resp.drag;
            if resp.pressed {
                *selected = i;
            }
            node(ui, n, i, i == *selected);
        }
        for (from, to, input, kind) in WIRES {
            let plugged = kind != CableKind::Unused;
            jack(&mut ui.p, nodes[from].output(), 5.5, h, true, 0.5);
            jack(&mut ui.p, nodes[to].input(input), 5.5, h, plugged, 0.5);
        }
    });
}

/// Registration marks instead of a dot grid: enough to feel the movement.
fn grid(ui: &mut Ui, zoom: f32) {
    let vis = ui.p.clip_bounds();
    let step = 80.0;
    let c = theme::BONE_FAINT.alpha(0.45);
    let len = 3.0 / zoom;
    let (x0, y0) = ((vis.x / step).floor() as i32, (vis.y / step).floor() as i32);
    let (nx, ny) = ((vis.w / step) as i32 + 2, (vis.h / step) as i32 + 2);
    for i in x0..x0 + nx {
        for j in y0..y0 + ny {
            let p = vec2(i as f32 * step, j as f32 * step);
            ui.p.hline(p.x - len, p.x + len, p.y, 1.0 / zoom, c);
            ui.p.vline(p.x, p.y - len, p.y + len, 1.0 / zoom, c);
        }
    }
}

fn node(ui: &mut Ui, n: &mut Node, i: usize, selected: bool) {
    let h = theme::track_hue(1);
    let r = n.rect();
    let edge = if selected {
        theme::DYE
    } else {
        theme::BONE_FAINT
    };
    ui.p.plate(r, theme::R_PLATE, theme::PLATE.alpha(0.94), 1.0, edge);
    let mut inner = r;
    let head = inner.take_top(34.0).inset_xy(16.0, 0.0);
    ui.p.icon(
        n.icon,
        vec2(head.x + 7.0, head.center().y),
        15.0,
        theme::BONE_DIM,
    );
    let name = rect(head.x + 24.0, head.y, head.w - 24.0, head.h);
    ui.p.text_in(name, Align::Left, n.name, &theme::strong());
    if let Some((cycles, bright)) = n.scope {
        let view = inner.take_top(72.0).inset_xy(16.0, 4.0);
        ui.p.plate(
            view,
            theme::R_CONTROL,
            theme::FILM,
            ui.p.hair(),
            theme::EDGE,
        );
        let s = view.inset(6.0);
        let sig = fake::tone(700, cycles, bright, ui.time() as f32 * 0.7);
        ui.clip(view, theme::R_CONTROL, |ui| scope(&mut ui.p, s, &sig, h));
    }
    let row = inner.inset_xy(16.0, 0.0);
    for (k, (name, v)) in n.knobs.iter().zip(&mut n.values).enumerate() {
        let cell = row.col(k, n.knobs.len(), 0.0);
        let c = rect(cell.center().x - 24.0, inner.y + 8.0, 48.0, 64.0);
        Knob::new(name).id((i, k)).hue(h).show(ui, c, v);
    }
}
