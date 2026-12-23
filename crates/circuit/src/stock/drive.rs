//! Boosts, overdrives and fuzzes.

use super::Entry;
use super::draw::{Draw, RIGHT};
use crate::model::{Circuit, DiodeKind, PartKind, Taper};

pub const LIST: &[Entry] = &[("diode-clipper", "Diode Clipper", diode_clipper)];

fn diode_clipper() -> Circuit {
    let mut d = Draw::new(
        "Two diodes back to back hold the signal between ±0.6 volts. Nothing else in audio \
         does so much with so little.",
    );
    d.input("In", 10.0, 100.0, [4, 0]);
    d.wire(&[[4, 0], [8, 0]]);
    d.pot("Drive", 10e3, Taper::Log, 0.5, [8, 0], [8, 8], RIGHT);
    d.ground([8, 8]);
    d.wire(&[[10, 4], [12, 4]]);
    d.r("R1", 1e3, [12, 4], [18, 4]);
    d.between("D1", PartKind::Diode(DiodeKind::Silicon), [20, 4], [20, 12]);
    d.between("D2", PartKind::Diode(DiodeKind::Silicon), [25, 12], [25, 4]);
    d.c("C1", 10e-9, [30, 4], [30, 12]);
    d.wire(&[[18, 4], [36, 4]]);
    d.wire(&[[20, 12], [30, 12]]);
    d.ground([25, 12]);
    d.pot("Level", 100e3, Taper::Log, 0.8, [36, 4], [36, 12], RIGHT);
    d.ground([36, 12]);
    d.wire(&[[38, 8], [42, 8]]);
    d.output("Out", 2.2, [42, 8]);
    d.done()
}
