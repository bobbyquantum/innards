//! What the delay and reverb kernels are built from: the stereo effect
//! wrapper with smoothed controls, delay rings, filters, tap banks,
//! transport wobble and 2× oversampling.
//!
//! Everything slow (coefficients, LFOs, tap layouts) is worked out once per
//! [`PERIOD`] frames counted from the last reset, never per call. A render
//! therefore does not depend on how the host slices it into blocks.

use crate::kernel::{Config, Kernel, MakeCtx, PortDef, Rng};
use crate::math::{clean, hermite, sin2pi};

/// Frames per control period.
pub(crate) const PERIOD: usize = 16;

/// A stereo frame.
pub(crate) type Frame = [f32; 2];

/// Declares an effect's ports, their indices and its [`KernelDef`] in one
/// place, so that names and indices cannot drift apart. `left` and `right`
/// are always ports 0 and 1.
///
/// [`KernelDef`]: crate::kernel::KernelDef
macro_rules! effect {
    ($fx:ident, $kind:literal, $title:literal, $group:literal, $doc:literal, $telemetry:literal;
     $($id:ident = $name:literal, $def:expr, $min:expr, $max:expr, $pdoc:literal;)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms, dead_code)]
        enum Index { LEFT, RIGHT, $($id),* }
        $(const $id: usize = Index::$id as usize;)*
        const INPUTS: &[crate::kernel::PortDef] = &[
            crate::kernel::port("left", 0.0, -1.0, 1.0, "left signal"),
            crate::kernel::port("right", 0.0, -1.0, 1.0, "right signal (wire mono sources to both)"),
            $(crate::kernel::port($name, $def, $min, $max, $pdoc)),*
        ];
        const N: usize = INPUTS.len();
        pub const DEF: crate::kernel::KernelDef = crate::kernel::KernelDef {
            kind: $kind,
            title: $title,
            group: $group,
            doc: $doc,
            inputs: INPUTS,
            outputs: &["left", "right"],
            telemetry: $telemetry,
            make: |c, cfg| Box::new(crate::time::parts::Node::<$fx, N>::new(c, cfg, INPUTS)),
        };
    };
}
pub(crate) use effect;

/// The part of a stereo effect that differs from one to the next.
pub(crate) trait Fx<const N: usize>: Send + Sized {
    /// Ports delivered sample by sample instead of smoothed (gates, audio
    /// rate modulation). At most four.
    const RAW: &'static [usize] = &[];
    /// The port that at zero leaves nothing but the dry signal, without
    /// delay. An effect that has been turned down for long doesn't run.
    const MIX: Option<usize> = None;
    fn new(c: &MakeCtx, cfg: &Config) -> Self;
    /// Start of a control period: turn control values into coefficients.
    fn update(&mut self, c: &Ctl<N>);
    /// Process up to [`PERIOD`] frames. Call `c.tick()` once per frame.
    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]);
    fn reset(&mut self);
    /// Called instead of the two above once per period of sleep, so that
    /// slow movements are where they would have been when it ends.
    fn rest(&mut self, _c: &Ctl<N>) {}
    /// Fall asleep: let go of all sound.
    fn forget(&mut self) {
        self.reset();
    }
    fn latency(&self) -> usize {
        0
    }
    fn telemetry(&self, _out: &mut [f32]) -> usize {
        0
    }
}

/// Decides when an effect whose mix is at zero may stop working.
///
/// One that was never turned up never runs. After that it goes on by itself
/// for a while, because an automated mix that opens now and then has to find
/// the effect warm: a throw into a reverb brings the tail of what was played
/// before.
#[derive(Clone, Copy, Default)]
pub(crate) struct Linger {
    left: usize,
}

impl Linger {
    const SECONDS: f32 = 20.0;

    /// For the next `n` frames: is there nothing to do? `forget` clears the
    /// effect when it goes to sleep.
    pub fn asleep(&mut self, closed: bool, n: usize, sr: f32, forget: impl FnOnce()) -> bool {
        if !closed {
            self.left = (Self::SECONDS * sr) as usize;
        } else if self.left > 0 {
            self.left = self.left.saturating_sub(n);
            if self.left == 0 {
                forget();
            }
        }
        self.left == 0
    }
}

/// Runs an [`Fx`] as a [`Kernel`].
pub(crate) struct Node<F, const N: usize> {
    fx: F,
    ctl: Ctl<N>,
    sr: f32,
    linger: Linger,
    sleeping: bool,
}

impl<F: Fx<N>, const N: usize> Node<F, N> {
    pub fn new(c: &MakeCtx, cfg: &Config, ports: &'static [PortDef]) -> Self {
        Self {
            fx: F::new(c, cfg),
            ctl: Ctl::new(ports, F::RAW, c.sample_rate),
            sr: c.sample_rate,
            linger: Linger::default(),
            sleeping: false,
        }
    }

    /// Would this period only pass the dry signal, and has it been so for
    /// long enough to stop working on the wet one?
    fn asleep(&mut self) -> bool {
        let Some(mix) = F::MIX else { return false };
        let closed = self.ctl.rests_at(mix, 0.0);
        self.linger.asleep(closed, PERIOD, self.sr, || self.fx.forget())
    }
}

impl<F: Fx<N>, const N: usize> Kernel for Node<F, N> {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        let mut at = 0;
        while at < n {
            let m = (n - at).min(PERIOD - self.ctl.phase);
            let new_period = self.ctl.phase == 0;
            self.ctl.begin(i, at, m);
            if new_period {
                self.sleeping = self.asleep();
                if self.sleeping {
                    self.fx.rest(&self.ctl);
                } else {
                    self.fx.update(&self.ctl);
                }
            }
            if self.sleeping {
                let dry = sin2pi(0.25);
                for c in 0..2 {
                    for (o, x) in o[c][at..at + m].iter_mut().zip(&i[c][at..at + m]) {
                        *o = audio(*x) * dry;
                    }
                }
                self.ctl.phase = (self.ctl.phase + m) % PERIOD;
                at += m;
                continue;
            }
            let mut x = [[0.0; 2]; PERIOD];
            let mut y = [[0.0; 2]; PERIOD];
            for (k, f) in x[..m].iter_mut().enumerate() {
                *f = [audio(i[0][at + k]), audio(i[1][at + k])];
            }
            self.fx.run(&mut self.ctl, &x[..m], &mut y[..m]);
            for (k, f) in y[..m].iter().enumerate() {
                o[0][at + k] = f[0];
                o[1][at + k] = f[1];
            }
            self.ctl.phase = (self.ctl.phase + m) % PERIOD;
            at += m;
        }
    }
    fn reset(&mut self) {
        self.ctl.reset();
        self.fx.reset();
        self.linger = Linger::default();
        self.sleeping = false;
    }
    fn latency(&self) -> usize {
        self.fx.latency()
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        self.fx.telemetry(out)
    }
}

/// An audio sample that cannot hurt anything downstream: finite, not
/// denormal and at most +36 dBFS.
#[inline(always)]
pub(crate) fn audio(x: f32) -> f32 {
    clean(x).clamp(-64.0, 64.0)
}

/// Smoothed control inputs. Each value follows its port through a 15 ms
/// one-pole evaluated per period and is ramped linearly in between.
pub(crate) struct Ctl<const N: usize> {
    /// Current values, by port index.
    pub v: [f32; N],
    to: [f32; N],
    inc: [f32; N],
    /// Latest unsmoothed (but clamped) values.
    target: [f32; N],
    k: f32,
    ports: &'static [PortDef],
    raw: &'static [usize],
    rows: [[f32; PERIOD]; 4],
    row_at: usize,
    phase: usize,
    fresh: bool,
}

impl<const N: usize> Ctl<N> {
    fn new(ports: &'static [PortDef], raw: &'static [usize], sr: f32) -> Self {
        let mut c = Self {
            v: [0.0; N],
            to: [0.0; N],
            inc: [0.0; N],
            target: [0.0; N],
            k: period_coef(0.015, sr),
            ports,
            raw,
            rows: [[0.0; PERIOD]; 4],
            row_at: 0,
            phase: 0,
            fresh: true,
        };
        c.reset();
        c
    }

    fn reset(&mut self) {
        for (v, p) in self.v.iter_mut().zip(self.ports) {
            *v = p.default;
        }
        self.to = self.v;
        self.target = self.v;
        self.inc = [0.0; N];
        self.phase = 0;
        self.fresh = true;
    }

    fn begin(&mut self, inputs: &[&[f32]], at: usize, m: usize) {
        self.row_at = 0;
        for (row, &p) in self.rows.iter_mut().zip(self.raw) {
            for (r, x) in row.iter_mut().zip(&inputs[p][at..at + m]) {
                *r = sane(*x, &self.ports[p]);
            }
        }
        if self.phase != 0 {
            return;
        }
        for i in 2..N {
            let t = sane(inputs[i][at], &self.ports[i]);
            self.target[i] = t;
            let from = if self.fresh { t } else { self.to[i] };
            let near = (t - from).abs() <= 3e-6 * (self.ports[i].max - self.ports[i].min);
            let to = if near { t } else { from + (t - from) * self.k };
            self.v[i] = from;
            self.to[i] = to;
            self.inc[i] = (to - from) * (1.0 / PERIOD as f32);
        }
        self.fresh = false;
    }

    /// Advance one frame.
    #[inline(always)]
    pub fn tick(&mut self) {
        for (v, d) in self.v.iter_mut().zip(&self.inc) {
            *v += d;
        }
        for (row, &p) in self.rows.iter().zip(self.raw) {
            self.v[p] = row[self.row_at & (PERIOD - 1)];
        }
        self.row_at += 1;
    }

    /// Advance `m` frames and write down what some ports did meanwhile.
    pub fn rows<const K: usize>(&mut self, m: usize, ports: [usize; K]) -> [[f32; PERIOD]; K] {
        let mut out = [[0.0; PERIOD]; K];
        if self.raw.is_empty() && self.inc.iter().all(|i| *i == 0.0) {
            self.row_at += m;
            return ports.map(|p| [self.v[p]; PERIOD]);
        }
        for k in 0..m.min(PERIOD) {
            self.tick();
            for (row, p) in out.iter_mut().zip(ports) {
                row[k] = self.v[p];
            }
        }
        out
    }

    /// Where a port is heading, unsmoothed. For things with their own idea
    /// of a transition: delay times, tap layouts, switches.
    #[inline(always)]
    pub fn target(&self, port: usize) -> f32 {
        self.target[port]
    }

    /// Does a port stand still at this value for the whole period?
    pub fn rests_at(&self, port: usize, value: f32) -> bool {
        self.v[port] == value && self.to[port] == value
    }

    /// Advance `m` frames without looking.
    pub fn skip(&mut self, m: usize) {
        for (v, d) in self.v.iter_mut().zip(&self.inc) {
            *v += d * m as f32;
        }
        self.row_at += m;
    }

    /// Is a switch-like port on?
    #[inline(always)]
    pub fn on(&self, port: usize) -> bool {
        self.target[port] > 0.5
    }
}

#[inline(always)]
fn sane(x: f32, p: &PortDef) -> f32 {
    if x.is_finite() { x.clamp(p.min, p.max) } else { p.default }
}

/// One-pole coefficient for something updated once per period.
pub(crate) fn period_coef(seconds: f32, sr: f32) -> f32 {
    1.0 - (-(PERIOD as f32) / (seconds.max(1e-5) * sr)).exp()
}

/// Constant-power dry/wet blend.
#[inline(always)]
pub(crate) fn blend(dry: Frame, wet: Frame, mix: f32) -> Frame {
    let w = sin2pi(mix * 0.25);
    let d = sin2pi(0.25 - mix * 0.25);
    [dry[0] * d + wet[0] * w, dry[1] * d + wet[1] * w]
}

/// [`blend`] and [`widen`] for a period of frames: `wet` is widened and `dry`
/// mixed in.
pub(crate) fn finish(dry: &[Frame], wet: &[Frame], width: &[f32; PERIOD], mix: &[f32; PERIOD], y: &mut [Frame]) {
    let w = mix.map(|m| sin2pi(m * 0.25));
    let d = mix.map(|m| sin2pi(0.25 - m * 0.25));
    for (k, ((dry, wet), y)) in dry.iter().zip(wet).zip(y).enumerate().take(PERIOD) {
        let wet = widen(*wet, width[k]);
        *y = [dry[0] * d[k] + wet[0] * w[k], dry[1] * d[k] + wet[1] * w[k]];
    }
}

/// Straight blend, for wet signals that interfere with the dry one.
#[inline(always)]
pub(crate) fn lerp(dry: Frame, wet: Frame, mix: f32) -> Frame {
    [dry[0] + (wet[0] - dry[0]) * mix, dry[1] + (wet[1] - dry[1]) * mix]
}

/// Scale the side signal: 0 = mono, 1 = untouched.
#[inline(always)]
pub(crate) fn widen(x: Frame, width: f32) -> Frame {
    let m = 0.5 * (x[0] + x[1]);
    let s = 0.5 * (x[0] - x[1]) * width;
    [m + s, m - s]
}

/// Values recomputed once per period and ramped in between.
#[derive(Clone)]
pub(crate) struct Ramp<const K: usize> {
    pub v: [f32; K],
    inc: [f32; K],
    fresh: bool,
}

impl<const K: usize> Ramp<K> {
    pub fn new() -> Self {
        Self {
            v: [0.0; K],
            inc: [0.0; K],
            fresh: true,
        }
    }
    /// Reach `to` at the end of this period.
    #[inline(always)]
    pub fn aim(&mut self, to: &[f32; K]) {
        if self.fresh {
            self.v = *to;
            self.fresh = false;
        }
        for ((i, v), t) in self.inc.iter_mut().zip(&self.v).zip(to) {
            *i = (t - v) * (1.0 / PERIOD as f32);
        }
    }
    #[inline(always)]
    pub fn tick(&mut self) {
        for (v, i) in self.v.iter_mut().zip(&self.inc) {
            *v += i;
        }
    }
}

/// Power-of-two delay memory for one channel. Delay 0 is the newest sample.
pub(crate) struct Ring {
    buf: Vec<f32>,
    w: usize,
}

impl Ring {
    /// Room for delays up to `max` samples plus interpolation margin.
    pub fn new(max: usize) -> Self {
        Self {
            buf: vec![0.0; (max + 8 + PERIOD).next_power_of_two()],
            w: 0,
        }
    }
    pub fn seconds(max: f32, sr: f32) -> Self {
        Self::new((max * sr).ceil() as usize)
    }
    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }
    #[inline(always)]
    fn mask(&self) -> usize {
        self.buf.len() - 1
    }
    #[inline(always)]
    pub fn push(&mut self, x: f32) {
        self.w = (self.w + 1) & self.mask();
        let w = self.w;
        self.buf[w] = x;
    }
    #[inline(always)]
    pub fn at(&self, delay: usize) -> f32 {
        self.buf[self.w.wrapping_sub(delay) & self.mask()]
    }
    /// Fractional delay in samples, cubic. Below one sample it is linear.
    #[inline(always)]
    pub fn read(&self, delay: f64) -> f32 {
        let d = delay.max(0.0);
        let whole = d as usize;
        let t = (d - whole as f64) as f32;
        let (b, c) = (self.at(whole), self.at(whole + 1));
        if whole == 0 {
            b + (c - b) * t
        } else {
            hermite(self.at(whole - 1), b, c, self.at(whole + 2), t)
        }
    }
    /// `out[k] += gain[k] * x[newest − (m−1−k) − delay]` for the last `m`
    /// pushed samples.
    #[inline(always)]
    fn accumulate(&self, delay: usize, gain: f32, slope: f32, out: &mut [f32]) {
        let m = out.len();
        let start = self.w.wrapping_sub(delay + m - 1) & self.mask();
        if slope == 0.0
            && let Ok(out) = <&mut [f32; PERIOD]>::try_from(&mut *out)
            && let Some(src) = self.buf.get(start..start + PERIOD)
        {
            for (o, x) in out.iter_mut().zip(src) {
                *o += x * gain;
            }
            return;
        }
        if let Some(src) = self.buf.get(start..start + m) {
            for (k, (o, x)) in out.iter_mut().zip(src).enumerate() {
                *o += x * (gain + slope * k as f32);
            }
        } else {
            for (k, o) in out.iter_mut().enumerate() {
                *o += self.buf[(start + k) & self.mask()] * (gain + slope * k as f32);
            }
        }
    }
}

/// Schroeder allpass with an integer delay.
pub(crate) struct Allpass {
    ring: Ring,
    len: usize,
}

impl Allpass {
    pub fn new(seconds: f32, sr: f32) -> Self {
        let len = ((seconds * sr) as usize).max(1);
        Self {
            ring: Ring::new(len),
            len,
        }
    }
    #[inline(always)]
    pub fn tick(&mut self, x: f32, g: f32) -> f32 {
        let d = self.ring.at(self.len - 1);
        let v = x - g * d;
        self.ring.push(clean(v));
        d + g * v
    }
    /// [`Self::tick`] for up to a period of samples, in place.
    pub fn run(&mut self, x: &mut [f32], g: &[f32; PERIOD]) {
        let m = x.len();
        if self.len < PERIOD || m != PERIOD {
            x.iter_mut().zip(g).for_each(|(x, g)| *x = self.tick(*x, *g));
            return;
        }
        // The delay is longer than a period: nothing written now is read.
        let mask = self.ring.mask();
        let (w, buf) = (self.ring.w, &mut self.ring.buf);
        let (from, to) = ((w + 1).wrapping_sub(self.len) & mask, (w + 1) & mask);
        let mut d = [0.0f32; PERIOD];
        match buf.get(from..from + PERIOD) {
            Some(b) => d.copy_from_slice(b),
            None => (0..PERIOD).for_each(|k| d[k] = buf[(from + k) & mask]),
        }
        let mut v = [0.0f32; PERIOD];
        for k in 0..PERIOD {
            let y = x[k] - g[k] * d[k];
            v[k] = clean(y);
            x[k] = d[k] + g[k] * y;
        }
        match buf.get_mut(to..to + PERIOD) {
            Some(b) => b.copy_from_slice(&v),
            None => (0..PERIOD).for_each(|k| buf[(to + k) & mask] = v[k]),
        }
        self.ring.w = (w + PERIOD) & mask;
    }
    pub fn clear(&mut self) {
        self.ring.clear();
    }
}

/// Stereo two-pole state variable filter (trapezoidal, so coefficients may
/// move freely).
#[derive(Clone, Copy, Default)]
pub(crate) struct Svf {
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
    s1: Frame,
    s2: Frame,
}

/// All responses of an [`Svf`] at once.
pub(crate) struct Bands {
    pub low: Frame,
    pub band: Frame,
    pub high: Frame,
}

pub(crate) const BUTTERWORTH: f32 = 0.707_106_8;

impl Svf {
    pub fn set(&mut self, hz: f32, q: f32, sr: f32) {
        let g = (std::f32::consts::PI * (hz / sr).clamp(1e-5, 0.49)).tan();
        self.k = 1.0 / q.max(0.05);
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }
    #[inline(always)]
    pub fn tick(&mut self, x: Frame) -> Bands {
        let mut b = Bands {
            low: [0.0; 2],
            band: [0.0; 2],
            high: [0.0; 2],
        };
        for c in 0..2 {
            let v3 = x[c] - self.s2[c];
            let v1 = self.a1 * self.s1[c] + self.a2 * v3;
            let v2 = self.s2[c] + self.a2 * self.s1[c] + self.a3 * v3;
            self.s1[c] = clean(2.0 * v1 - self.s1[c]);
            self.s2[c] = clean(2.0 * v2 - self.s2[c]);
            b.low[c] = v2;
            b.band[c] = v1;
            b.high[c] = x[c] - self.k * v1 - v2;
        }
        b
    }
    #[inline(always)]
    pub fn low(&mut self, x: Frame) -> Frame {
        self.tick(x).low
    }
    #[inline(always)]
    pub fn high(&mut self, x: Frame) -> Frame {
        self.tick(x).high
    }
    /// Up to a period of frames in place. Unlike [`Self::tick`] it sweeps up
    /// denormals only once, at the end, which keeps the recursion short.
    pub fn run(&mut self, x: &mut [Frame], high: bool) {
        let Self { a1, a2, a3, k, mut s1, mut s2 } = *self;
        for x in x {
            for c in 0..2 {
                let v3 = x[c] - s2[c];
                let v1 = a1 * s1[c] + a2 * v3;
                let v2 = s2[c] + a2 * s1[c] + a3 * v3;
                s1[c] = v1 + v1 - s1[c];
                s2[c] = v2 + v2 - s2[c];
                x[c] = if high { x[c] - k * v1 - v2 } else { v2 };
            }
        }
        self.s1 = [clean(s1[0]), clean(s1[1])];
        self.s2 = [clean(s2[0]), clean(s2[1])];
    }
    /// Boost (or cut) around the centre by a linear amount.
    #[inline(always)]
    pub fn bell(&mut self, x: Frame, amount: f32) -> Frame {
        let k = self.k * amount;
        let b = self.tick(x).band;
        [x[0] + b[0] * k, x[1] + b[1] * k]
    }
    pub fn clear(&mut self) {
        self.s1 = [0.0; 2];
        self.s2 = [0.0; 2];
    }
}

/// Low cut followed by high cut, 12 dB/octave each.
#[derive(Default)]
pub(crate) struct Cuts {
    hp: Svf,
    lp: Svf,
}

impl Cuts {
    pub fn set(&mut self, low_cut: f32, high_cut: f32, sr: f32) {
        self.hp.set(low_cut, BUTTERWORTH, sr);
        self.lp.set(high_cut, BUTTERWORTH, sr);
    }
    #[inline(always)]
    pub fn tick(&mut self, x: Frame) -> Frame {
        let y = self.hp.high(x);
        self.lp.low(y)
    }
    /// Up to a period of frames in place.
    pub fn run(&mut self, x: &mut [Frame]) {
        self.hp.run(x, true);
        self.lp.run(x, false);
    }
    pub fn clear(&mut self) {
        self.hp.clear();
        self.lp.clear();
    }
}

/// A sparse FIR layout: integer delays with a gain per side.
#[derive(Clone)]
pub(crate) struct Taps<const K: usize> {
    pub n: usize,
    pub delay: [u32; K],
    pub gain: [Frame; K],
}

impl<const K: usize> Taps<K> {
    fn new() -> Self {
        Self {
            n: 0,
            delay: [0; K],
            gain: [[0.0; 2]; K],
        }
    }
    pub fn push(&mut self, delay: f32, gain: Frame) {
        if self.n < K {
            self.delay[self.n] = delay.max(0.0) as u32;
            self.gain[self.n] = gain;
            self.n += 1;
        }
    }
}

/// Reads many taps from a pair of rings. A new layout is faded in over the
/// old one, so any change of times or gains is free of clicks and pitch
/// glides; further changes wait for the running fade.
pub(crate) struct TapBank<const K: usize> {
    sets: Box<[Taps<K>; 2]>,
    current: usize,
    /// 0..1 progress of the fade into `current`.
    fade: f32,
    step: f32,
    fresh: bool,
}

impl<const K: usize> TapBank<K> {
    pub fn new(fade_seconds: f32, sr: f32) -> Self {
        Self {
            sets: Box::new([Taps::new(), Taps::new()]),
            current: 0,
            fade: 1.0,
            step: 1.0 / (fade_seconds * sr),
            fresh: true,
        }
    }
    pub fn idle(&self) -> bool {
        self.fade >= 1.0
    }
    /// Start fading to the layout `fill` writes. Only call when idle.
    pub fn change(&mut self, fill: impl FnOnce(&mut Taps<K>)) {
        self.current ^= 1;
        let t = &mut self.sets[self.current];
        t.n = 0;
        fill(t);
        self.fade = if self.fresh { 1.0 } else { 0.0 };
        self.fresh = false;
    }
    /// Fade progress `frames` after the current position.
    #[inline(always)]
    pub fn progress(&self, frames: usize) -> f32 {
        (self.fade + self.step * frames as f32).min(1.0)
    }
    pub fn layout(&self) -> &Taps<K> {
        &self.sets[self.current]
    }
    pub fn reset(&mut self) {
        self.fade = 1.0;
        self.fresh = true;
    }
    /// Sum all taps for the newest `out.len()` pushed frames.
    pub fn run(&mut self, rings: &[Ring; 2], out: &mut [Frame]) {
        let m = out.len();
        let mut sum = [[0.0f32; PERIOD]; 2];
        let end = (self.fade + self.step * m as f32).min(1.0);
        let slope = (end - self.fade) / m as f32;
        let ramps = [(self.current, self.fade, slope), (self.current ^ 1, 1.0 - self.fade, -slope)];
        let active = if self.idle() { 1 } else { 2 };
        for &(set, from, slope) in &ramps[..active] {
            let t = &self.sets[set];
            for (d, g) in t.delay[..t.n].iter().zip(&t.gain[..t.n]) {
                for c in 0..2 {
                    if g[c] != 0.0 {
                        rings[c].accumulate(*d as usize, g[c] * from, g[c] * slope, &mut sum[c][..m]);
                    }
                }
            }
        }
        self.fade = end;
        for (k, o) in out.iter_mut().enumerate() {
            *o = [sum[0][k], sum[1][k]];
        }
    }
}

/// Speed errors of a mechanical transport, as delay offsets in seconds.
/// Wow is slow and partly random; flutter is a cluster of faster wobbles.
pub(crate) struct Wobble {
    rng: Rng,
    phase: [f32; 5],
    drift: [f32; 2],
    noise: [f32; 2],
    dt: f32,
}

/// Largest offset [`Wobble::next`] can return, in seconds, at wow and
/// flutter of 1.
pub(crate) const MAX_WOBBLE: f32 = 0.0048;

impl Wobble {
    pub fn new(seed: u64, sr: f32) -> Self {
        let mut rng = Rng::new(seed);
        Self {
            phase: std::array::from_fn(|_| rng.unit()),
            rng,
            drift: [0.0; 2],
            noise: [0.0; 2],
            dt: PERIOD as f32 / sr,
        }
    }
    /// Offset at the end of this period. `rate` is the wow frequency in Hz.
    pub fn next(&mut self, wow: f32, flutter: f32, rate: f32) -> f32 {
        let hz = [rate, rate * 0.377, 6.1, 9.3, 13.7];
        for (p, f) in self.phase.iter_mut().zip(hz) {
            *p = (*p + f * self.dt).fract();
        }
        // Noise through two one-poles is smooth in speed as well as position.
        // The gains bring its rms to roughly 1/3 at any control rate.
        let smooth = |s: &mut [f32; 2], x: f32, hz: f32| {
            let k = (hz * std::f32::consts::TAU * self.dt).min(1.0);
            s[0] += k * (x / k.sqrt() - s[0]);
            s[1] += k * (s[0] - s[1]);
            s[1].clamp(-1.0, 1.0)
        };
        let drift = smooth(&mut self.drift, self.rng.bipolar(), 0.8);
        let noise = smooth(&mut self.noise, self.rng.bipolar(), 14.0);
        let s = |i: usize| sin2pi(self.phase[i]);
        let slow = 0.5 * s(0) + 0.25 * s(1) + 0.25 * drift;
        let fast = 0.4 * s(2) + 0.25 * s(3) + 0.1 * s(4) + 0.25 * noise;
        wow * slow * 0.0045 + flutter * fast * 0.0003
    }
}

/// 2× oversampling with polyphase half-band allpasses (≈ 70 dB rejection,
/// passband to 0.45 of the sample rate).
#[derive(Clone, Default)]
pub(crate) struct Over2 {
    up: HalfBand,
    down: HalfBand,
}

impl Over2 {
    #[inline(always)]
    pub fn run(&mut self, x: f32, mut f: impl FnMut(f32) -> f32) -> f32 {
        // Zero-stuffed upsampling: each branch sees every input once.
        let a = f(self.up.branch(0, x));
        let b = f(self.up.branch(1, x));
        // Decimation: the odd output sample leads the even branch by half a
        // low-rate sample.
        0.5 * (self.down.branch(1, a) + self.down.branch(0, b))
    }
}

#[derive(Clone, Default)]
struct HalfBand {
    x: [[f32; 4]; 2],
    y: [[f32; 4]; 2],
}

const HALF_BAND: [[f32; 4]; 2] = [
    [0.077_115_08, 0.482_070_63, 0.796_820_47, 0.941_251_43],
    [0.265_968_53, 0.665_104_15, 0.884_101_5, 0.982_005_4],
];

impl HalfBand {
    #[inline(always)]
    fn branch(&mut self, b: usize, mut v: f32) -> f32 {
        for i in 0..4 {
            let y = self.x[b][i] + (v - self.y[b][i]) * HALF_BAND[b][i];
            self.x[b][i] = v;
            self.y[b][i] = clean(y);
            v = y;
        }
        v
    }
}

/// Copy as many telemetry values as fit.
pub(crate) fn fill(out: &mut [f32], values: &[f32]) -> usize {
    let n = out.len().min(values.len());
    out[..n].copy_from_slice(&values[..n]);
    n
}

/// Peak follower with instant-ish attack, for ducking and meters.
#[derive(Clone, Copy)]
pub(crate) struct Follower {
    pub v: f32,
    up: f32,
    down: f32,
}

impl Follower {
    pub fn new(attack: f32, release: f32, sr: f32) -> Self {
        Self {
            v: 0.0,
            up: crate::math::smooth_coef(attack, sr),
            down: crate::math::smooth_coef(release, sr),
        }
    }
    #[inline(always)]
    pub fn tick(&mut self, x: Frame) -> f32 {
        let p = x[0].abs().max(x[1].abs());
        let k = if p > self.v { self.up } else { self.down };
        self.v = clean(self.v + (p - self.v) * k);
        self.v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn oversampler_is_clean_and_transparent() {
        let sr = 48_000.0;
        let through = |hz: f32, f: fn(f32) -> f32| -> Vec<f32> {
            let mut o = Over2::default();
            let x = sine(hz, 0.5, sr, 20_000);
            x.iter().map(|v| o.run(*v, f)).skip(3000).collect()
        };
        for hz in [100.0, 1000.0, 10_000.0, 19_000.0] {
            let a = tone(&through(hz, |x| x), hz, sr);
            assert!((a - 0.5).abs() < 0.01, "{hz}: {a}");
        }
        // x³ of 15 kHz makes 45 kHz, which must not fold back to 3 kHz.
        let y = through(15_000.0, |x| x * x * x);
        assert!(tone(&y, 3000.0, sr) < 2e-4, "alias {}", tone(&y, 3000.0, sr));
    }

    /// Effects never turned up cost nothing and pass the dry signal; turned
    /// up they work from the next period on; long after they were turned
    /// down they sleep and have forgotten everything.
    #[test]
    fn a_closed_mix_lets_effects_sleep() {
        for name in ["hall", "room", "plate", "nonlin", "shimmer", "cloud", "spring", "echo", "multitap", "chorus", "ensemble", "lofi", "phaser"] {
            let sr = 8000.0;
            let def = crate::find(name).expect(name);
            let ctx = MakeCtx { sample_rate: sr, lane: 0, seed: 1, samples: &Default::default() };
            let mut k = (def.make)(&ctx, &Config::default());
            let mut rng = Rng::new(7);
            // Largest difference to the dry signal over some blocks.
            let mut run = |mix: f32, loud: f32, blocks: usize| {
                let mut worst = 0.0f32;
                for _ in 0..blocks {
                    let x: [f32; 64] = std::array::from_fn(|_| rng.bipolar() * loud);
                    let ins: Vec<[f32; 64]> = def.inputs.iter().map(|p| match p.name {
                        "left" | "right" => x,
                        "mix" => [mix; 64],
                        _ => [p.default; 64],
                    }).collect();
                    let ins: Vec<&[f32]> = ins.iter().map(|x| &x[..]).collect();
                    let (mut l, mut r) = ([0.0; 64], [0.0; 64]);
                    k.process(&ins, &mut [&mut l, &mut r]);
                    worst = l.iter().chain(&r).zip(x.iter().chain(&x)).fold(worst, |w, (y, x)| w.max((y - x).abs()));
                }
                worst
            };
            assert!(run(0.0, 0.5, 50) < 1e-6, "{name} is dry");
            assert!(run(1.0, 0.5, 100) > 0.05, "{name} opens");
            run(0.0, 0.5, 60);
            assert!(run(0.0, 0.5, 21 * 8000 / 64) < 1e-6, "{name} is dry again");
            // Whatever it held is gone.
            assert!(run(1.0, 0.0, 100) < 0.02, "{name} has slept");
        }
    }

    #[test]
    fn wobble_stays_in_bounds() {
        let mut w = Wobble::new(3, 48_000.0);
        let v: Vec<f32> = (0..200_000).map(|_| w.next(1.0, 1.0, 0.6)).collect();
        assert!(peak(&v) <= MAX_WOBBLE && rms(&v) > 0.2 * MAX_WOBBLE);
    }

    #[test]
    fn ring_reads_fractions() {
        let mut r = Ring::new(100);
        (0..300).for_each(|i| r.push(i as f32));
        assert_eq!(r.at(0), 299.0);
        assert!((r.read(10.25) - 288.75).abs() < 1e-3);
        assert!((r.read(0.5) - 298.5).abs() < 1e-3);
    }
}
