//! Level control.

use super::Entry;
use super::draw::{Draw, RIGHT};
use crate::model::{Circuit, DiodeKind, PartKind, Taper};

pub const LIST: &[Entry] = &[("fet-compressor", "FET Compressor", fet_compressor)];

fn fet_compressor() -> Circuit {
    let mut d = Draw::new(
        "Lots of gain behind a field-effect transistor that shorts the signal to ground as \
         soon as the output gets loud. Turn Input up to squash harder; the output hardly moves.",
    );
    d.input("In", 0.12, 600.0, [4, 0]);
    d.wire(&[[4, 0], [10, 0]]);
    d.pot("Input", 10e3, Taper::Log, 0.6, [10, 0], [10, 8], RIGHT);
    d.ground([10, 8]);
    d.wire(&[[12, 4], [14, 4]]);
    d.r("R1", 47e3, [14, 4], [20, 4]);
    d.wire(&[[20, 4], [29, 4]]);
    d.part("J1", PartKind::Njf, [23, 10]);
    d.wire(&[[24, 4], [24, 8]]);
    d.wire(&[[24, 12], [24, 14]]);
    d.ground([24, 14]);
    d.upended("U1", PartKind::OpAmp { rail: 9.0 }, [32, 5]);
    d.wire(&[[29, 6], [28, 6], [28, 12]]);
    d.r("R2", 1e3, [28, 12], [28, 18]);
    d.ground([28, 18]);
    d.r("R3", 100e3, [28, 12], [40, 12]);
    d.wire(&[[40, 12], [40, 5]]);
    d.wire(&[[35, 5], [58, 5]]);
    d.pot("Output", 10e3, Taper::Log, 0.8, [58, 5], [58, 13], RIGHT);
    d.ground([58, 13]);
    d.wire(&[[60, 9], [64, 9]]);
    d.output("Out", 2.5, [64, 9]);
    // Peak detector, resting just past the transistor's pinch-off.
    d.wire(&[[44, 5], [44, 28]]);
    d.c("C1", 1e-6, [44, 28], [52, 28]);
    d.wire(&[[52, 28], [56, 28]]);
    d.diode("D1", DiodeKind::Silicon, [54, 42], [54, 28]);
    d.diode("D2", DiodeKind::Silicon, [56, 28], [64, 28]);
    let attack = PartKind::Rheostat { ohms: 22e3, taper: Taper::Log, set: 0.5 };
    d.between("Attack", attack, [64, 28], [74, 28]);
    d.wire(&[[74, 28], [86, 28]]);
    d.c("C2", 1e-6, [78, 28], [78, 42]);
    d.r("R4", 47e3, [86, 28], [86, 34]);
    let release = PartKind::Rheostat { ohms: 1e6, taper: Taper::Log, set: 0.5 };
    d.between("Release", release, [86, 34], [86, 42]);
    d.wire(&[[54, 42], [86, 42]]);
    d.rail_below(-2.3, [66, 42]);
    d.wire(&[[76, 28], [76, 22], [18, 22], [18, 10], [21, 10]]);
    d.done()
}
