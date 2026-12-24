//! A circuit's schematic in miniature, with its nets lit by their voltage.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::sync::Arc;

use innards_circuit::{Circuit, Part, PartKind, nets};
use innards_ui::theme::{self, Hue};
use innards_ui::{Painter, Rect, Vec2, vec2};

struct Drawing {
    bounds: Rect,
    /// Wires with their net.
    wires: Vec<(Vec<Vec2>, usize)>,
    symbols: Vec<Vec<Vec2>>,
    count: usize,
    parts: usize,
    _keep: Arc<Circuit>,
}

thread_local! {
    static DRAWN: RefCell<HashMap<usize, Rc<Drawing>>> = RefCell::default();
}

fn drawing(c: &Arc<Circuit>) -> Rc<Drawing> {
    DRAWN.with_borrow_mut(|all| {
        if all.len() > 100 {
            all.clear();
        }
        all.entry(Arc::as_ptr(c) as usize).or_insert_with(|| Rc::new(Drawing::new(c))).clone()
    })
}

impl Drawing {
    fn new(c: &Arc<Circuit>) -> Self {
        let net = nets(c);
        let v = |p: &[i32; 2]| vec2(p[0] as f32, p[1] as f32);
        let wires: Vec<(Vec<Vec2>, usize)> =
            c.wires.iter().zip(&net.wires).map(|(w, n)| (w.points.iter().map(v).collect(), *n)).collect();
        let symbols: Vec<Vec<Vec2>> =
            c.parts.iter().flat_map(|p| symbol(&p.kind).into_iter().map(|l| l.into_iter().map(|q| place(p, q)).collect())).collect();
        let points = wires.iter().flat_map(|w| &w.0).chain(symbols.iter().flatten());
        let bounds = points.fold(None, |b: Option<Rect>, p| {
            let q = Rect::from_points(*p, *p);
            Some(b.map_or(q, |b| Rect::from_points(vec2(b.x.min(p.x), b.y.min(p.y)), vec2(b.right().max(p.x), b.bottom().max(p.y)))))
        });
        Drawing {
            bounds: bounds.unwrap_or(Rect::ZERO),
            wires,
            symbols,
            count: net.count,
            parts: c.parts.len(),
            _keep: c.clone(),
        }
    }
}

/// Draw `c` as large as fits. `telemetry` is that of its node.
pub fn schematic(p: &mut Painter, c: &Arc<Circuit>, r: Rect, hue: Hue, telemetry: &[f32]) {
    let d = drawing(c);
    let b = d.bounds;
    let k = (r.w / b.w.max(1.0)).min(r.h / b.h.max(1.0)).min(9.0);
    let to = |q: &Vec2| r.center() + (*q - b.center()) * k;
    let peaks = telemetry.get(d.count + d.parts..).unwrap_or(&[]);
    let w = (k * 0.16).clamp(0.6, 1.2);
    for (line, net) in &d.wires {
        let level = peaks.get(*net).map_or(0.0, |v| (v.abs() / 4.0).sqrt().min(1.0));
        let line: Vec<Vec2> = line.iter().map(to).collect();
        p.with_glow(level * 0.9, |p| p.polyline(&line, (w + level * 0.5, hue.dim.mix(hue.bright, level).alpha(0.7 + 0.3 * level))));
    }
    for line in &d.symbols {
        let line: Vec<Vec2> = line.iter().map(to).collect();
        p.polyline(&line, (w, theme::BONE_DIM));
    }
}

/// `Part::place` for fractional points.
fn place(p: &Part, [mut x, mut y]: [f32; 2]) -> Vec2 {
    if p.flip {
        x = -x;
    }
    for _ in 0..p.rot % 4 {
        (x, y) = (-y, x);
    }
    vec2(p.at[0] as f32 + x, p.at[1] as f32 + y)
}

/// Lines on the grid around the part's centre, as in a printed schematic.
fn symbol(kind: &PartKind) -> Vec<Vec<[f32; 2]>> {
    use PartKind::*;
    let zig = vec![
        [-2.0, 0.0], [-1.2, 0.0], [-1.0, -0.4], [-0.6, 0.4], [-0.2, -0.4], [0.2, 0.4], [0.6, -0.4], [1.0, 0.4], [1.2, 0.0],
        [2.0, 0.0],
    ];
    let transistor = |arrow: Vec<[f32; 2]>| {
        vec![
            vec![[-2.0, 0.0], [-0.4, 0.0]],
            vec![[-0.4, -1.0], [-0.4, 1.0]],
            vec![[-0.4, -0.4], [1.0, -1.2], [1.0, -2.0]],
            vec![[-0.4, 0.4], [1.0, 1.2], [1.0, 2.0]],
            arrow,
        ]
    };
    match kind {
        Resistor(_) => vec![zig],
        Rheostat { .. } => vec![zig, vec![[-1.0, 1.0], [1.0, -1.0]]],
        Pot { .. } => vec![zig, vec![[0.0, 2.0], [0.0, 0.5]], vec![[-0.3, 0.9], [0.0, 0.5], [0.3, 0.9]]],
        Capacitor(_) => vec![
            vec![[-2.0, 0.0], [-0.25, 0.0]],
            vec![[-0.25, -0.8], [-0.25, 0.8]],
            vec![[0.25, -0.8], [0.25, 0.8]],
            vec![[0.25, 0.0], [2.0, 0.0]],
        ],
        Inductor(_) => vec![vec![
            [-2.0, 0.0], [-1.2, 0.0], [-1.0, -0.6], [-0.6, -0.6], [-0.4, 0.0], [-0.2, -0.6], [0.2, -0.6], [0.4, 0.0],
            [0.6, -0.6], [1.0, -0.6], [1.2, 0.0], [2.0, 0.0],
        ]],
        Diode(_) => vec![
            vec![[-2.0, 0.0], [2.0, 0.0]],
            vec![[-0.6, -0.7], [-0.6, 0.7], [0.6, 0.0], [-0.6, -0.7]],
            vec![[0.6, -0.7], [0.6, 0.7]],
        ],
        Npn(_) => transistor(vec![[0.4, 1.2], [1.0, 1.2], [0.7, 0.7]]),
        Pnp(_) => transistor(vec![[0.2, -0.3], [-0.2, -0.5], [0.0, -1.0]]),
        Njf | Nmos | Pmos => vec![
            vec![[-2.0, 0.0], [-0.6, 0.0]],
            vec![[-0.6, -0.9], [-0.6, 0.9]],
            vec![[-0.2, -1.0], [-0.2, 1.0]],
            vec![[-0.2, -0.8], [1.0, -0.8], [1.0, -2.0]],
            vec![[-0.2, 0.8], [1.0, 0.8], [1.0, 2.0]],
        ],
        Triode(_) => {
            let ring = (0..=20).map(|i| Vec2::polar(i as f32 / 20.0 * TAU, 1.6)).map(|v| [v.x, v.y]);
            vec![
                ring.collect(),
                vec![[-2.0, 0.0], [0.4, 0.0]],
                vec![[0.0, -3.0], [0.0, -0.8]],
                vec![[-0.8, -0.8], [0.8, -0.8]],
                vec![[0.0, 3.0], [0.0, 0.9]],
                vec![[-0.7, 1.1], [-0.7, 0.8], [0.7, 0.8], [0.7, 1.1]],
            ]
        }
        OpAmp { .. } | Ota { .. } => {
            let mut v = vec![
                vec![[-2.0, -2.0], [-2.0, 2.0], [2.0, 0.0], [-2.0, -2.0]],
                vec![[-3.0, -1.0], [-2.0, -1.0]],
                vec![[-3.0, 1.0], [-2.0, 1.0]],
                vec![[2.0, 0.0], [3.0, 0.0]],
            ];
            if matches!(kind, Ota { .. }) {
                v.push(vec![[0.0, 1.0], [0.0, 3.0]]);
            }
            v
        }
        Transformer { .. } => {
            let coil = |x: f32, s: f32| {
                let mut v = vec![[2.0 * x.signum(), -2.0], [x, -2.0]];
                for i in 0..4 {
                    let y = -1.6 + i as f32 * 0.8;
                    v.extend([[x, y], [x - s, y + 0.2], [x - s, y + 0.6], [x, y + 0.8]]);
                }
                v.extend([[x, 2.0], [2.0 * x.signum(), 2.0]]);
                v
            };
            vec![coil(-1.0, -0.5), coil(1.0, 0.5), vec![[0.0, -1.6], [0.0, 1.6]]]
        }
        Opto { .. } => vec![
            vec![[-1.6, -1.6], [1.6, -1.6], [1.6, 1.6], [-1.6, 1.6], [-1.6, -1.6]],
            vec![[-2.0, -2.0], [-0.8, -2.0], [-0.8, 2.0], [-2.0, 2.0]],
            vec![[-1.3, -0.4], [-0.3, -0.4], [-0.8, 0.4], [-1.3, -0.4]],
            vec![[-1.3, 0.4], [-0.3, 0.4]],
            vec![
                [2.0, -2.0], [0.9, -2.0], [0.9, -1.0], [0.6, -0.8], [1.2, -0.4], [0.6, 0.0], [1.2, 0.4], [0.6, 0.8], [0.9, 1.0],
                [0.9, 2.0], [2.0, 2.0],
            ],
        ],
        Battery(_) => vec![
            vec![[0.0, -2.0], [0.0, -0.2]],
            vec![[-0.8, -0.2], [0.8, -0.2]],
            vec![[-0.4, 0.2], [0.4, 0.2]],
            vec![[0.0, 0.2], [0.0, 2.0]],
        ],
        Rail(_) => vec![vec![[0.0, 1.0], [0.0, 0.0]], vec![[-0.6, 0.0], [0.6, 0.0]]],
        Ground => vec![vec![[0.0, -1.0], [0.0, 0.0]], vec![[-0.7, 0.0], [0.7, 0.0]], vec![[-0.35, 0.35], [0.35, 0.35]]],
        Input { .. } => vec![vec![[-1.5, -0.7], [1.0, -0.7], [2.0, 0.0], [1.0, 0.7], [-1.5, 0.7], [-1.5, -0.7]]],
        Output { .. } => vec![vec![[-2.0, 0.0], [-2.0, -0.7], [0.5, -0.7], [1.5, 0.0], [0.5, 0.7], [-2.0, 0.7], [-2.0, 0.0]]],
    }
}
