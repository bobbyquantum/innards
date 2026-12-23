//! Small rooms from traced reflections.

use super::parts::*;
use super::tank::{Shape, Tank, Tuning};
use crate::kernel::{Config, MakeCtx};

effect! { Room, "room", "Room", "space",
    "A real place: the first reflections are traced through a box-shaped room of the size you set, then melt into a short tail. From vocal booth to studio live room.",
    "12 reflections: time (s), level, pan";
    SIZE = "size", 6.0, 1.5, 20.0, "longest wall in metres";
    DECAY = "decay", 0.55, 0.08, 5.0, "seconds to fall by 60 dB";
    DISTANCE = "distance", 0.45, 0.0, 1.0, "close: clear reflections, far: mostly tail";
    BASS = "bass", 1.0, 0.25, 3.0, "decay of the lows, relative to `decay`";
    DAMPING = "damping", 0.45, 0.0, 1.0, "soft furniture: highs die faster";
    DAMP_HZ = "damp freq", 4000.0, 1000.0, 12_000.0, "where damping sets in, Hz";
    MOTION = "motion", 0.2, 0.0, 1.0, "slow drift inside the tail";
    WIDTH = "width", 1.0, 0.0, 1.5, "0 mono, 1 natural, more is wider";
    LOW_CUT = "low cut", 80.0, 20.0, 1000.0, "Hz, on the reverb only";
    HIGH_CUT = "high cut", 11_000.0, 1000.0, 20_000.0, "Hz, on the reverb only";
    MIX = "mix", 0.3, 0.0, 1.0, "dry to wet";
}

const SHAPE: Shape = Shape {
    shortest: 0.0072,
    longest: 0.0305,
    ap_shortest: 0.0017,
    ap_longest: 0.0069,
    ap_gain: 0.6,
    max_size: 3.4,
};
/// Room size at which `SHAPE` applies as it stands.
const NATURAL: f32 = 6.0;

/// Wall lengths relative to the longest, and where source and listener
/// stand, as fractions of the walls. Nothing is centred: symmetric rooms
/// flutter.
const WALLS: [f32; 3] = [1.0, 0.77, 0.46];
const SOURCE: [f32; 3] = [0.71, 0.39, 0.37];
const LISTENER: [f32; 3] = [0.27, 0.56, 0.45];

const TAPS: usize = 48;

/// One traced reflection for a room 1 m long.
#[derive(Clone, Copy)]
struct Image {
    /// Extra path compared to the direct sound, in metres.
    path: f32,
    /// Spreading loss.
    level: f32,
    bounces: i32,
    pan: f32,
}

/// Mirror images of the source in all walls, nearest first.
fn trace() -> Vec<Image> {
    let direct = (0..3).map(|a| ((SOURCE[a] - LISTENER[a]) * WALLS[a]).powi(2)).sum::<f32>().sqrt();
    let mut out = Vec::new();
    for i in 0..7i32.pow(3) {
        let n = [i % 7 - 3, i / 7 % 7 - 3, i / 49 - 3];
        // Image n along an axis sits in mirrored room n.
        let d: [f32; 3] = std::array::from_fn(|a| {
            let s = if n[a] % 2 == 0 { SOURCE[a] } else { 1.0 - SOURCE[a] };
            (n[a] as f32 + s - LISTENER[a]) * WALLS[a]
        });
        let dist = d.iter().map(|v| v * v).sum::<f32>().sqrt();
        let bounces = n.iter().map(|v| v.abs()).sum();
        if bounces > 0 {
            // The listener faces the source, along the longest wall.
            out.push(Image { path: dist - direct, level: direct / dist, bounces, pan: d[1] / dist });
        }
    }
    out.sort_by(|a, b| a.path.total_cmp(&b.path));
    out.truncate(TAPS);
    out
}

struct Room {
    sr: f32,
    images: Vec<Image>,
    before: [Ring; 2],
    walls: TapBank<TAPS>,
    door: TapBank<1>,
    layout: [f32; 2],
    soft: Svf,
    diffuser: Diffuser,
    tank: Tank,
    cuts: Cuts,
}

impl Fx<N> for Room {
    const MIX: Option<usize> = Some(MIX);
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let images = trace();
        let longest = images.last().map_or(0.0, |i| i.path) * 20.0 / 343.0;
        Self {
            sr,
            images,
            before: [Ring::seconds(longest, sr), Ring::seconds(longest, sr)],
            walls: TapBank::new(0.03, sr),
            door: TapBank::new(0.03, sr),
            layout: [f32::NAN; 2],
            soft: Svf::default(),
            diffuser: Diffuser::new([0.0011, 0.0019, 0.0031, 0.0053], sr),
            tank: Tank::new(&SHAPE, sr),
            cuts: Cuts::default(),
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        let layout = [c.target(SIZE), c.target(DECAY)];
        if self.walls.idle() && layout != self.layout {
            self.layout = layout;
            let [size, decay] = layout;
            // Sabine: the decay time fixes how much every bounce absorbs.
            let mean_path = 0.58 * WALLS[2] * size * 2.0;
            let keep = 10f32.powf(-3.0 * mean_path / (343.0 * decay)).clamp(0.05, 0.97);
            let images = &self.images;
            let sr = self.sr;
            self.walls.change(|t| {
                for i in images {
                    let g = i.level * keep.powi(i.bounces);
                    t.push(i.path * size / 343.0 * sr, seat(1.4 * i.pan).map(|p| p * g));
                }
            });
            // The tail starts once the first reflections have passed.
            self.door.change(|t| t.push(0.35 * size / 343.0 * sr, [1.0; 2]));
        }
        let treble = damping(c.v[DAMPING]);
        self.tank.tune(&Tuning {
            size: c.target(SIZE) / NATURAL,
            decay: c.v[DECAY],
            bass: c.v[BASS],
            treble,
            low_hz: 250.0,
            high_hz: c.v[DAMP_HZ],
            drift: 0.0003 * c.v[MOTION],
            rate: 0.6 + c.v[MOTION],
            freeze: 0.0,
        });
        self.soft.set((c.v[DAMP_HZ] * (0.8 + 2.5 * treble)).min(18_000.0), 0.55, self.sr);
        self.cuts.set(c.v[LOW_CUT], c.v[HIGH_CUT], self.sr);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        for x in x {
            self.before[0].push(x[0]);
            self.before[1].push(x[1]);
        }
        let m = x.len();
        let mut early = [[0.0; 2]; PERIOD];
        let mut late = [[0.0; 2]; PERIOD];
        self.walls.run(&self.before, &mut early[..m]);
        self.door.run(&self.before, &mut late[..m]);
        let [far, width, mix] = c.rows(m, [DISTANCE, WIDTH, MIX]);
        self.diffuser.run(&mut late[..m], |_| 0.65);
        let mut wet = [[0.0; 2]; PERIOD];
        self.tank.run(&late[..m], &mut wet[..m]);
        self.soft.run(&mut early[..m], false);
        for k in 0..m {
            let first = early[k];
            let (e, l) = (1.3 * (1.0 - 0.75 * far[k]), 0.24 + 0.75 * far[k]);
            wet[k] = [e * first[0] + l * wet[k][0], e * first[1] + l * wet[k][1]];
        }
        self.cuts.run(&mut wet[..m]);
        finish(x, &wet[..m], &width, &mix, y);
    }

    fn reset(&mut self) {
        self.before.iter_mut().for_each(Ring::clear);
        self.walls.reset();
        self.door.reset();
        self.layout = [f32::NAN; 2];
        self.soft.clear();
        self.diffuser.clear();
        self.tank.clear();
        self.cuts.clear();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let t = self.walls.layout();
        let n = t.n.min(12).min(out.len() / 3);
        for i in 0..n {
            let [l, r] = t.gain[i];
            out[3 * i] = t.delay[i] as f32 / self.sr;
            out[3 * i + 1] = l.hypot(r);
            out[3 * i + 2] = (r - l) / (r + l).max(1e-6);
        }
        3 * n
    }
}
