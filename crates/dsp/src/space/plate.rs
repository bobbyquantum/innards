//! Steel plate.

use super::parts::*;
use super::tank::{Shape, Tank, Tuning};
use crate::kernel::{Config, MakeCtx};

effect! { Plate, "plate", "Plate", "space",
    "Dense, bright steel plate: no audible reflections, just an instant smooth wash. The classic choice for vocals and snares.",
    "decay time (s) at lows, mids and highs, tank level";
    PREDELAY = "predelay", 0.0, 0.0, 0.25, "seconds before the plate starts to ring";
    SIZE = "size", 0.5, 0.0, 1.0, "small and tight to huge and slow";
    DECAY = "decay", 1.9, 0.1, 30.0, "seconds to fall by 60 dB";
    BASS = "bass", 0.85, 0.25, 3.0, "decay of the lows, relative to `decay`";
    DAMPING = "damping", 0.32, 0.0, 1.0, "how much faster the highs die";
    DAMP_HZ = "damp freq", 6500.0, 1000.0, 12_000.0, "where damping sets in, Hz";
    ZING = "zing", 0.5, 0.0, 1.0, "highs run ahead of the lows, as in real steel";
    MOTION = "motion", 0.4, 0.0, 1.0, "slow drift inside the tail";
    WIDTH = "width", 1.0, 0.0, 1.5, "0 mono, 1 natural, more is wider";
    LOW_CUT = "low cut", 110.0, 20.0, 1000.0, "Hz, on the reverb only";
    HIGH_CUT = "high cut", 15_000.0, 1000.0, 20_000.0, "Hz, on the reverb only";
    FREEZE = "freeze", 0.0, 0.0, 1.0, "1 holds the tail and lets nothing in";
    MIX = "mix", 0.3, 0.0, 1.0, "dry to wet";
}

const SHAPE: Shape = Shape {
    shortest: 0.0106,
    longest: 0.0452,
    ap_shortest: 0.0031,
    ap_longest: 0.0113,
    ap_gain: 0.6,
    max_size: 1.8,
};

struct Plate {
    sr: f32,
    before: [Ring; 2],
    door: TapBank<1>,
    predelay: f32,
    chirp: Chirp<2>,
    diffuser: Diffuser,
    tank: Tank,
    cuts: Cuts,
    shown: [f32; 3],
}

impl Fx<N> for Plate {
    const MIX: Option<usize> = Some(MIX);
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        Self {
            sr,
            before: [Ring::seconds(0.25, sr), Ring::seconds(0.25, sr)],
            door: TapBank::new(0.03, sr),
            predelay: f32::NAN,
            chirp: Chirp::new((24.0 * sr / 48_000.0) as usize),
            diffuser: Diffuser::new([0.0021, 0.0033, 0.0049, 0.0074], sr),
            tank: Tank::new(&SHAPE, sr),
            cuts: Cuts::default(),
            shown: [0.0; 3],
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        let predelay = c.target(PREDELAY);
        if self.door.idle() && predelay != self.predelay {
            self.predelay = predelay;
            self.door.change(|t| t.push(predelay * self.sr, [1.0; 2]));
        }
        let treble = damping(c.v[DAMPING]);
        self.shown = [c.v[DECAY] * c.v[BASS], c.v[DECAY], c.v[DECAY] * treble];
        self.tank.tune(&Tuning {
            size: 0.55 * (1.8f32 / 0.55).powf(c.target(SIZE)),
            decay: c.v[DECAY],
            bass: c.v[BASS],
            treble,
            low_hz: 250.0,
            high_hz: c.v[DAMP_HZ],
            drift: 0.0004 * c.v[MOTION],
            rate: 0.5 + 0.8 * c.v[MOTION],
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
        let mut into = [[0.0; 2]; PERIOD];
        self.door.run(&self.before, &mut into[..m]);
        let [zing, width, mix] = c.rows(m, [ZING, WIDTH, MIX]);
        for (v, zing) in into[..m].iter_mut().zip(zing) {
            *v = self.chirp.tick(*v, -0.62 * zing);
        }
        self.diffuser.run(&mut into[..m], |_| 0.7);
        let mut wet = [[0.0; 2]; PERIOD];
        self.tank.run(&into[..m], &mut wet[..m]);
        for w in &mut wet[..m] {
            *w = [1.15 * w[0], 1.15 * w[1]];
        }
        self.cuts.run(&mut wet[..m]);
        finish(x, &wet[..m], &width, &mix, y);
    }

    fn reset(&mut self) {
        self.before.iter_mut().for_each(Ring::clear);
        self.door.reset();
        self.predelay = f32::NAN;
        self.chirp.clear();
        self.diffuser.clear();
        self.tank.clear();
        self.cuts.clear();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        fill(out, &[self.shown[0], self.shown[1], self.shown[2], self.tank.level()])
    }
}
