//! Large hall.

use super::parts::*;
use super::tank::{Shape, Tank, Tuning};
use crate::kernel::{Config, MakeCtx};

effect! { Hall, "hall", "Hall", "space",
    "Big, lush concert hall. `decay` is the real reverb time in seconds; `bass` and `damping` stretch or shorten it for lows and highs. `freeze` holds the sound for ever.",
    "decay time (s) at lows, mids and highs, tank level";
    PREDELAY = "predelay", 0.022, 0.0, 0.5, "seconds before the hall answers";
    SIZE = "size", 0.6, 0.0, 1.0, "from a chapel to an arena; gliding it bends the pitch";
    DECAY = "decay", 2.8, 0.2, 60.0, "seconds to fall by 60 dB";
    BASS = "bass", 1.2, 0.25, 3.0, "decay of the lows, relative to `decay`";
    DAMPING = "damping", 0.55, 0.0, 1.0, "how much faster the highs die";
    DAMP_HZ = "damp freq", 4500.0, 1000.0, 12_000.0, "where damping sets in, Hz";
    DIFFUSION = "diffusion", 0.8, 0.0, 1.0, "low: separate echoes at first, high: instantly smooth";
    MOTION = "motion", 0.45, 0.0, 1.0, "slow drift inside the tail; high turns into chorus";
    EARLY = "early", 0.4, 0.0, 1.0, "level of the first reflections";
    WIDTH = "width", 1.0, 0.0, 1.5, "0 mono, 1 natural, more is wider";
    LOW_CUT = "low cut", 60.0, 20.0, 1000.0, "Hz, on the reverb only";
    HIGH_CUT = "high cut", 12_000.0, 1000.0, 20_000.0, "Hz, on the reverb only";
    FREEZE = "freeze", 0.0, 0.0, 1.0, "1 holds the tail and shuts the door";
    MIX = "mix", 0.3, 0.0, 1.0, "dry to wet";
}

const SHAPE: Shape = Shape {
    shortest: 0.034,
    longest: 0.108,
    ap_shortest: 0.0052,
    ap_longest: 0.0147,
    ap_gain: 0.55,
    max_size: 1.7,
};

/// First reflections of a shoebox hall seen from the stalls: (seconds, level,
/// pan). Side walls arrive first and far apart, which is what makes a hall
/// feel wide.
const EARLY_TAPS: [(f32, f32, f32); 18] = [
    (0.0083, 0.84, -0.8), (0.0109, 0.81, 0.9), (0.0154, 0.70, 0.3), (0.0191, 0.68, -0.5),
    (0.0237, 0.62, 0.8), (0.0262, 0.60, -1.0), (0.0318, 0.55, -0.2), (0.0351, 0.52, 0.6),
    (0.0399, 0.48, 1.0), (0.0432, 0.46, -0.7), (0.0487, 0.41, 0.1), (0.0523, 0.39, -0.9),
    (0.0581, 0.35, 0.7), (0.0637, 0.32, -0.4), (0.0689, 0.29, 0.9), (0.0742, 0.26, -0.8),
    (0.0817, 0.23, 0.4), (0.0893, 0.20, -0.3),
];

/// 0..1 to a length factor, 0.3× to 1.7×.
fn scale(size: f32) -> f32 {
    0.3 * (1.7f32 / 0.3).powf(size)
}

struct Hall {
    sr: f32,
    before: [Ring; 2],
    door: TapBank<1>,
    early: TapBank<18>,
    layout: [f32; 2],
    diffuser: Diffuser,
    tank: Tank,
    cuts: Cuts,
    shown: [f32; 3],
}

impl Fx<N> for Hall {
    const MIX: Option<usize> = Some(MIX);
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let ring = || Ring::seconds(0.5 + 0.09 * 1.7, sr);
        Self {
            sr,
            before: [ring(), ring()],
            door: TapBank::new(0.04, sr),
            early: TapBank::new(0.04, sr),
            layout: [f32::NAN; 2],
            diffuser: Diffuser::new([0.0047, 0.0036, 0.0127, 0.0093], sr),
            tank: Tank::new(&SHAPE, sr),
            cuts: Cuts::default(),
            shown: [0.0; 3],
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        let layout = [c.target(PREDELAY), c.target(SIZE)];
        if self.early.idle() && layout != self.layout {
            self.layout = layout;
            let pre = layout[0] * self.sr;
            let size = scale(layout[1]) * self.sr;
            self.door.change(|t| t.push(pre, [1.0; 2]));
            self.early.change(|t| {
                for (at, level, pan) in EARLY_TAPS {
                    t.push(pre + at * size, seat(pan).map(|g| g * level));
                }
            });
        }
        let treble = damping(c.v[DAMPING]);
        self.shown = [c.v[DECAY] * c.v[BASS], c.v[DECAY], c.v[DECAY] * treble];
        self.tank.tune(&Tuning {
            size: scale(c.target(SIZE)),
            decay: c.v[DECAY],
            bass: c.v[BASS],
            treble,
            low_hz: 220.0,
            high_hz: c.v[DAMP_HZ],
            drift: 0.0007 * c.v[MOTION],
            rate: 0.35 + 0.5 * c.v[MOTION],
            freeze: c.v[FREEZE],
        });
        self.cuts.set(c.v[LOW_CUT], c.v[HIGH_CUT], self.sr);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for x in x {
            self.before[0].push(x[0]);
            self.before[1].push(x[1]);
        }
        let m = x.len();
        let mut late = [[0.0; 2]; PERIOD];
        let mut early = [[0.0; 2]; PERIOD];
        self.door.run(&self.before, &mut late[..m]);
        self.early.run(&self.before, &mut early[..m]);
        let [diffusion, level, freeze, width, mix] = c.rows(m, [DIFFUSION, EARLY, FREEZE, WIDTH, MIX]);
        self.diffuser.run(&mut late[..m], |k| 0.72 * diffusion[k]);
        let mut wet = [[0.0; 2]; PERIOD];
        self.tank.run(&late[..m], &mut wet[..m]);
        for k in 0..m {
            let e = 0.45 * level[k] * (1.0 - freeze[k]);
            wet[k] = [1.1 * wet[k][0] + e * early[k][0], 1.1 * wet[k][1] + e * early[k][1]];
        }
        self.cuts.run(&mut wet[..m]);
        finish(x, &wet[..m], &width, &mix, y);
    }

    fn reset(&mut self) {
        self.before.iter_mut().for_each(Ring::clear);
        self.door.reset();
        self.early.reset();
        self.layout = [f32::NAN; 2];
        self.diffuser.clear();
        self.tank.clear();
        self.cuts.clear();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &[self.shown[0], self.shown[1], self.shown[2], self.tank.level()])
    }
}
