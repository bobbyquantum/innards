//! A small drawing vocabulary for the factory schematics.
//!
//! Two-terminal parts are placed *between two points*: the symbol goes in the
//! middle and straight leads are added, so the drawing code reads like the
//! schematic. Grid: x to the right, y down.

use crate::model::{Circuit, DiodeKind, Part, PartKind, Pt, Taper, Wire};

pub struct Draw(Circuit);

/// All eight orientations.
fn orientations() -> impl Iterator<Item = (u8, bool)> {
    (0..8).map(|i| (i % 4, i >= 4))
}

impl Draw {
    pub fn new(blurb: &str) -> Draw {
        Draw(Circuit {
            blurb: blurb.into(),
            ..Default::default()
        })
    }

    pub fn done(self) -> Circuit {
        self.0
    }

    /// Any part by centre and orientation.
    pub fn put(&mut self, label: &str, kind: PartKind, at: Pt, rot: u8, flip: bool) {
        self.0.parts.push(Part {
            id: self.0.fresh_id(),
            label: label.into(),
            kind,
            at,
            rot,
            flip,
        });
    }

    /// Upright.
    pub fn part(&mut self, label: &str, kind: PartKind, at: Pt) {
        self.put(label, kind, at, 0, false);
    }

    /// Mirrored left to right.
    pub fn mirrored(&mut self, label: &str, kind: PartKind, at: Pt) {
        self.put(label, kind, at, 0, true);
    }

    /// Mirrored top to bottom (op-amps with `+` on top).
    pub fn upended(&mut self, label: &str, kind: PartKind, at: Pt) {
        self.put(label, kind, at, 2, true);
    }

    pub fn wire(&mut self, points: &[Pt]) {
        self.0.wires.push(Wire {
            points: points.to_vec(),
        });
    }

    /// A two-terminal part from `a` (its first terminal) to `b`.
    pub fn between(&mut self, label: &str, kind: PartKind, a: Pt, b: Pt) {
        self.along(label, kind, a, b, |_| true);
    }

    fn along(&mut self, label: &str, kind: PartKind, a: Pt, b: Pt, fits: impl Fn(&Part) -> bool) {
        debug_assert!(a[0] == b[0] || a[1] == b[1], "{label}: not in line");
        let part = |(rot, flip)| Part {
            id: self.0.fresh_id(),
            label: label.into(),
            kind: kind.clone(),
            at: [(a[0] + b[0]).div_euclid(2), (a[1] + b[1]).div_euclid(2)],
            rot,
            flip,
        };
        let dir = |p: Pt, q: Pt| [(q[0] - p[0]).signum(), (q[1] - p[1]).signum()];
        let last = kind.terminals().len() - 1;
        let Some(part) = orientations().map(part).find(|p| {
            let t = p.terminal_points();
            dir(t[0], t[last]) == dir(a, b) && fits(p)
        }) else {
            return;
        };
        let t = part.terminal_points();
        for lead in [[a, t[0]], [t[last], b]] {
            if lead[0] != lead[1] {
                self.wire(&lead);
            }
        }
        self.0.parts.push(part);
    }

    pub fn r(&mut self, label: &str, ohms: f64, a: Pt, b: Pt) {
        self.between(label, PartKind::Resistor(ohms), a, b);
    }
    pub fn c(&mut self, label: &str, farads: f64, a: Pt, b: Pt) {
        self.between(label, PartKind::Capacitor(farads), a, b);
    }

    /// A pot from `a` (position 1) to `b` (position 0), its wiper pointing in
    /// direction `side`.
    #[allow(clippy::too_many_arguments)]
    pub fn pot(&mut self, label: &str, ohms: f64, taper: Taper, set: f64, a: Pt, b: Pt, side: Pt) {
        let kind = PartKind::Pot { ohms, taper, set };
        self.along(label, kind, a, b, |p| {
            let w = p.terminal_points()[1];
            [(w[0] - p.at[0]).signum(), (w[1] - p.at[1]).signum()] == side
        });
    }

    /// A pot used as a variable resistor between `a` and `b` that gets
    /// *smaller* as it is turned up. The wiper points in direction `side` and
    /// is tied to `b`.
    #[allow(clippy::too_many_arguments)]
    pub fn falling_with(
        &mut self,
        label: &str,
        ohms: f64,
        taper: Taper,
        set: f64,
        a: Pt,
        b: Pt,
        side: Pt,
    ) {
        self.pot(label, ohms, taper, set, a, b, side);
        let mid = [(a[0] + b[0]).div_euclid(2), (a[1] + b[1]).div_euclid(2)];
        let along = [(b[0] - a[0]).signum() * 3, (b[1] - a[1]).signum() * 3];
        let wiper = [mid[0] + 2 * side[0], mid[1] + 2 * side[1]];
        self.wire(&[
            wiper,
            [wiper[0] + along[0], wiper[1] + along[1]],
            [mid[0] + along[0], mid[1] + along[1]],
        ]);
    }

    /// [`falling_with`](Draw::falling_with) the reverse-log taper, which is how
    /// real circuits make a cutoff control feel even.
    pub fn falling(&mut self, label: &str, ohms: f64, set: f64, a: Pt, b: Pt, side: Pt) {
        self.falling_with(label, ohms, Taper::ReverseLog, set, a, b, side);
    }

    pub fn diode(&mut self, label: &str, kind: DiodeKind, anode: Pt, cathode: Pt) {
        self.between(label, PartKind::Diode(kind), anode, cathode);
    }

    /// Ground symbol hanging from `p`.
    pub fn ground(&mut self, p: Pt) {
        self.part("", PartKind::Ground, [p[0], p[1] + 1]);
    }

    /// Supply symbol standing on `p`.
    pub fn rail(&mut self, volts: f64, p: Pt) {
        let label = if volts < 0.0 { format!("−{} V", -volts) } else { format!("+{volts} V") };
        self.part(&label, PartKind::Rail(volts), [p[0], p[1] - 1]);
    }

    /// Supply symbol hanging from `p` (negative rails at the bottom).
    pub fn rail_below(&mut self, volts: f64, p: Pt) {
        let label = if volts < 0.0 { format!("−{} V", -volts) } else { format!("+{volts} V") };
        self.put(&label, PartKind::Rail(volts), [p[0], p[1] + 1], 2, false);
    }

    /// Audio input whose terminal is at `p`, coming from the left.
    pub fn input(&mut self, label: &str, volts: f64, ohms: f64, p: Pt) {
        self.part(label, PartKind::Input { volts, ohms }, [p[0] - 2, p[1]]);
    }

    /// Output whose terminal is at `p`, leaving to the right.
    pub fn output(&mut self, label: &str, gain: f64, p: Pt) {
        self.part(label, PartKind::Output { gain, ac: true }, [p[0] + 2, p[1]]);
    }
}

/// Wiper directions.
pub const UP: Pt = [0, -1];
pub const DOWN: Pt = [0, 1];
pub const LEFT: Pt = [-1, 0];
pub const RIGHT: Pt = [1, 0];
