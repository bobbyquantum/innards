//! Render the factory schematics to SVG files, to look at them without the
//! studio: `cargo run -p innards-circuit --example draw -- DIR [KEY…]`.

use std::fmt::Write;

use innards_circuit::{Circuit, Part, PartKind, nets, stock};

const G: i32 = 12;

fn value(kind: &PartKind) -> String {
    let si = |v: f64, unit: &str| {
        let scales = [(1e6, "M"), (1e3, "k"), (1.0, ""), (1e-3, "m"), (1e-6, "µ"), (1e-9, "n")];
        let (s, p) = scales.into_iter().find(|(s, _)| v >= *s * 0.9999).unwrap_or((1e-12, "p"));
        format!("{}{p}{unit}", (v / s * 100.0).round() / 100.0)
    };
    match kind {
        PartKind::Resistor(v) => si(*v, ""),
        PartKind::Capacitor(v) => si(*v, "F"),
        PartKind::Inductor(v) => si(*v, "H"),
        PartKind::Pot { ohms, taper, .. } | PartKind::Rheostat { ohms, taper, .. } => {
            let t = match taper {
                innards_circuit::model::Taper::Linear => "lin",
                innards_circuit::model::Taper::Log => "log",
                innards_circuit::model::Taper::ReverseLog => "rev",
            };
            format!("{} {t}", si(*ohms, ""))
        }
        PartKind::Battery(v) => format!("{v} V"),
        PartKind::Transformer { ratio } => format!("{ratio}:1"),
        PartKind::Opto { dark, lit, .. } => format!("{} {}", si(*dark, ""), si(*lit, "")),
        _ => String::new(),
    }
}

fn symbol(p: &Part) -> Vec<Vec<[f64; 2]>> {
    use PartKind::*;
    let zig = vec![
        [-2.0, 0.0], [-1.2, 0.0], [-1.0, -0.4], [-0.6, 0.4], [-0.2, -0.4], [0.2, 0.4],
        [0.6, -0.4], [1.0, 0.4], [1.2, 0.0], [2.0, 0.0],
    ];
    match p.kind {
        Resistor(_) => vec![zig],
        Rheostat { .. } => vec![zig, vec![[-1.0, 1.0], [1.0, -1.0]]],
        Pot { .. } => vec![zig, vec![[0.0, 2.0], [0.0, 0.5]], vec![[-0.3, 0.9], [0.0, 0.5], [0.3, 0.9]]],
        Capacitor(_) => vec![
            vec![[-2.0, 0.0], [-0.25, 0.0]], vec![[-0.25, -0.8], [-0.25, 0.8]],
            vec![[0.25, -0.8], [0.25, 0.8]], vec![[0.25, 0.0], [2.0, 0.0]],
        ],
        Inductor(_) => vec![vec![
            [-2.0, 0.0], [-1.2, 0.0], [-1.0, -0.6], [-0.6, -0.6], [-0.4, 0.0], [-0.2, -0.6],
            [0.2, -0.6], [0.4, 0.0], [0.6, -0.6], [1.0, -0.6], [1.2, 0.0], [2.0, 0.0],
        ]],
        Diode(_) => vec![
            vec![[-2.0, 0.0], [2.0, 0.0]], vec![[-0.6, -0.7], [-0.6, 0.7], [0.6, 0.0], [-0.6, -0.7]],
            vec![[0.6, -0.7], [0.6, 0.7]],
        ],
        Npn(_) => vec![
            vec![[-2.0, 0.0], [-0.4, 0.0]], vec![[-0.4, -1.0], [-0.4, 1.0]],
            vec![[-0.4, -0.4], [1.0, -1.2], [1.0, -2.0]], vec![[-0.4, 0.4], [1.0, 1.2], [1.0, 2.0]],
            vec![[0.4, 1.2], [1.0, 1.2], [0.7, 0.7]],
        ],
        Pnp(_) => vec![
            vec![[-2.0, 0.0], [-0.4, 0.0]], vec![[-0.4, -1.0], [-0.4, 1.0]],
            vec![[-0.4, -0.4], [1.0, -1.2], [1.0, -2.0]], vec![[-0.4, 0.4], [1.0, 1.2], [1.0, 2.0]],
            vec![[0.2, -0.3], [-0.2, -0.5], [0.0, -1.0]],
        ],
        Njf | Nmos | Pmos => vec![
            vec![[-2.0, 0.0], [-0.6, 0.0]], vec![[-0.6, -0.9], [-0.6, 0.9]],
            vec![[-0.2, -1.0], [-0.2, 1.0]], vec![[-0.2, -0.8], [1.0, -0.8], [1.0, -2.0]],
            vec![[-0.2, 0.8], [1.0, 0.8], [1.0, 2.0]],
        ],
        Triode(_) => {
            let ring = (0..=24).map(|i| {
                let a = i as f64 / 24.0 * std::f64::consts::TAU;
                [1.6 * a.cos(), 1.6 * a.sin()]
            });
            vec![
                ring.collect(), vec![[-2.0, 0.0], [-1.0, 0.0]], vec![[-0.8, 0.0], [-0.3, 0.0]],
                vec![[0.0, 0.0], [0.4, 0.0]], vec![[0.7, 0.0], [1.1, 0.0]],
                vec![[0.0, -3.0], [0.0, -0.8]], vec![[-0.8, -0.8], [0.8, -0.8]],
                vec![[0.0, 3.0], [0.0, 0.9]], vec![[-0.7, 1.1], [-0.7, 0.8], [0.7, 0.8], [0.7, 1.1]],
            ]
        }
        OpAmp { .. } | Ota { .. } => {
            let mut v = vec![
                vec![[-2.0, -2.0], [-2.0, 2.0], [2.0, 0.0], [-2.0, -2.0]],
                vec![[-3.0, -1.0], [-2.0, -1.0]], vec![[-3.0, 1.0], [-2.0, 1.0]],
                vec![[2.0, 0.0], [3.0, 0.0]], vec![[-1.7, -1.0], [-1.1, -1.0]],
                vec![[-1.7, 1.0], [-1.1, 1.0]], vec![[-1.4, 0.7], [-1.4, 1.3]],
            ];
            if matches!(p.kind, Ota { .. }) {
                v.push(vec![[0.0, 1.0], [0.0, 3.0]]);
            }
            v
        }
        Transformer { .. } => {
            let coil = |x: f64, s: f64| {
                let mut v = vec![[2.0 * x.signum(), -2.0], [x, -2.0]];
                for i in 0..4 {
                    let y = -1.6 + i as f64 * 0.8;
                    v.extend([[x, y], [x - s, y + 0.2], [x - s, y + 0.6], [x, y + 0.8]]);
                }
                v.extend([[x, 2.0], [2.0 * x.signum(), 2.0]]);
                v
            };
            vec![coil(-1.0, -0.5), coil(1.0, 0.5), vec![[-0.1, -1.6], [-0.1, 1.6]], vec![[0.1, -1.6], [0.1, 1.6]]]
        }
        Opto { .. } => vec![
            vec![[-1.7, -1.7], [1.7, -1.7], [1.7, 1.7], [-1.7, 1.7], [-1.7, -1.7]],
            vec![[-2.0, -2.0], [-1.0, -2.0], [-1.0, 2.0], [-2.0, 2.0]],
            vec![[-1.5, -0.4], [-0.5, -0.4], [-1.0, 0.4], [-1.5, -0.4]], vec![[-1.5, 0.4], [-0.5, 0.4]],
            vec![[-0.4, -0.4], [0.3, -0.7]], vec![[-0.4, 0.2], [0.3, -0.1]],
            vec![[2.0, -2.0], [1.0, -2.0], [1.0, -1.1], [0.7, -0.9], [1.3, -0.5], [0.7, -0.1], [1.3, 0.3], [0.7, 0.7], [1.0, 0.9], [1.0, 2.0], [2.0, 2.0]],
        ],
        Battery(_) => vec![
            vec![[0.0, -2.0], [0.0, -0.2]], vec![[-0.8, -0.2], [0.8, -0.2]],
            vec![[-0.4, 0.2], [0.4, 0.2]], vec![[0.0, 0.2], [0.0, 2.0]],
        ],
        Rail(_) => vec![vec![[0.0, 1.0], [0.0, 0.0]], vec![[-0.6, 0.0], [0.6, 0.0]]],
        Ground => vec![
            vec![[0.0, -1.0], [0.0, 0.0]], vec![[-0.7, 0.0], [0.7, 0.0]],
            vec![[-0.4, 0.3], [0.4, 0.3]], vec![[-0.15, 0.6], [0.15, 0.6]],
        ],
        Input { .. } => vec![vec![[-1.5, -0.7], [1.0, -0.7], [2.0, 0.0], [1.0, 0.7], [-1.5, 0.7], [-1.5, -0.7]]],
        Output { .. } => vec![vec![[-2.0, 0.0], [-2.0, -0.7], [0.5, -0.7], [1.5, 0.0], [0.5, 0.7], [-2.0, 0.7], [-2.0, 0.0]]],
    }
}

/// `Part::place` for fractional points.
fn place(p: &Part, [mut x, mut y]: [f64; 2]) -> [f64; 2] {
    if p.flip {
        x = -x;
    }
    for _ in 0..p.rot % 4 {
        (x, y) = (-y, x);
    }
    [p.at[0] as f64 + x, p.at[1] as f64 + y]
}

fn svg(c: &Circuit) -> String {
    let points = c.parts.iter().flat_map(|p| p.terminal_points()).chain(c.wires.iter().flat_map(|w| w.points.clone()));
    let (mut lo, mut hi) = ([i32::MAX; 2], [i32::MIN; 2]);
    for p in points {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k] - 5);
            hi[k] = hi[k].max(p[k] + 5);
        }
    }
    let (w, h) = ((hi[0] - lo[0]) * G, (hi[1] - lo[1]) * G);
    let xy = |p: [f64; 2]| {
        format!("{:.1},{:.1}", (p[0] - lo[0] as f64) * G as f64, (p[1] - lo[1] as f64) * G as f64)
    };
    let mut s = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' viewBox='0 0 {w} {h}'>\
         <rect width='{w}' height='{h}' fill='#fff'/><g fill='none' stroke='#000' stroke-width='1.3'>"
    );
    let mut line = |pts: Vec<[f64; 2]>, colour: &str| {
        let d: Vec<String> = pts.into_iter().map(xy).collect();
        let _ = write!(s, "<polyline points='{}' stroke='{colour}'/>", d.join(" "));
    };
    for w in &c.wires {
        line(w.points.iter().map(|p| p.map(f64::from)).collect(), "#06a");
    }
    for p in &c.parts {
        for stroke in symbol(p) {
            line(stroke.into_iter().map(|q| place(p, q)).collect(), "#000");
        }
    }
    s.push_str("</g>");
    // Junction dots: three or more things meeting.
    let mut ends: std::collections::HashMap<[i32; 2], usize> = Default::default();
    for p in c.parts.iter().flat_map(|p| p.terminal_points()) {
        *ends.entry(p).or_default() += 1;
    }
    for w in &c.wires {
        for (i, p) in w.points.iter().enumerate() {
            *ends.entry(*p).or_default() += if i == 0 || i + 1 == w.points.len() { 1 } else { 2 };
        }
    }
    let keys: Vec<[i32; 2]> = ends.keys().copied().collect();
    for p in keys {
        for w in &c.wires {
            for q in w.points.windows(2) {
                let inside = |k: usize| q[0][k] == q[1][k] && p[k] == q[0][k]
                    && p[1 - k] > q[0][1 - k].min(q[1][1 - k]) && p[1 - k] < q[0][1 - k].max(q[1][1 - k]);
                if inside(0) || inside(1) {
                    *ends.entry(p).or_default() += 2;
                }
            }
        }
    }
    for (p, n) in ends {
        if n > 2 {
            let q = xy(p.map(f64::from));
            let (x, y) = q.split_once(',').unwrap();
            let _ = write!(s, "<circle cx='{x}' cy='{y}' r='2.6' fill='#06a'/>");
        }
    }
    for p in &c.parts {
        let [hw, hh] = p.kind.half_size();
        let upright = p.rot % 2 == 1 && p.kind.terminals().len() < 4 && hh <= 2 && hw == 2;
        let (dx, dy, anchor) = match p.kind {
            PartKind::Rail(_) => (0.0, if p.rot == 2 { 1.2 } else { -0.5 }, "middle"),
            PartKind::Input { .. } | PartKind::Output { .. } => (0.0, -1.1, "middle"),
            // Next to the resistor, on the side away from the wiper.
            PartKind::Pot { .. } if upright && p.terminal_points()[1][0] > p.at[0] => (-1.0, 0.1, "end"),
            PartKind::Pot { .. } if !upright && p.terminal_points()[1][1] < p.at[1] => (0.0, 1.8, "middle"),
            _ if upright => (1.0, 0.1, "start"),
            PartKind::Npn(_) | PartKind::Pnp(_) | PartKind::Njf | PartKind::Nmos | PartKind::Pmos => {
                (if p.flip { -1.4 } else { 1.4 }, 0.3, if p.flip { "end" } else { "start" })
            }
            PartKind::Triode(_) => (1.9, 0.3, "start"),
            PartKind::OpAmp { .. } | PartKind::Ota { .. } => (0.3, -1.8, "middle"),
            _ => (0.0, -1.1, "middle"),
        };
        let at = xy([p.at[0] as f64 + dx, p.at[1] as f64 + dy]);
        let (x, y) = at.split_once(',').unwrap();
        let _ = write!(
            s,
            "<text x='{x}' y='{y}' text-anchor='{anchor}' font-family='Helvetica' font-size='9'>{} {}</text>",
            p.label,
            value(&p.kind)
        );
    }
    s.push_str("</svg>");
    s
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.first().expect("usage: draw DIR [KEY…]");
    for s in stock::all() {
        if args.len() > 1 && !args[1..].iter().any(|a| a == s.key) {
            continue;
        }
        for w in nets(&s.circuit).warnings {
            println!("{}: {}", s.key, w.message);
        }
        std::fs::write(format!("{dir}/{}.svg", s.key), svg(&s.circuit)).expect("write");
    }
}
