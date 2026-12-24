//! Device laws: the current through each nonlinear junction and its slope.
//!
//! Every device is broken into *ports*: a controlling voltage and one current
//! that depends on it. An Ebers-Moll transistor is two exponential junctions
//! whose currents are mirrored to the third terminal by fixed ratios, a FET
//! is the difference of two square laws, and so on. The solver then deals
//! with scalar functions only, which keeps its Jacobian cheap; the valve's
//! plate is the one port that also looks at its neighbour (the grid).

use crate::model::{BjtKind, DiodeKind, TriodeKind};

/// Thermal voltage at 27 °C.
pub const VT: f64 = 0.025_85;

/// `a * b + c`, fused where the hardware does that for free.
#[inline(always)]
pub fn fma(a: f64, b: f64, c: f64) -> f64 {
    if cfg!(any(target_arch = "aarch64", target_feature = "fma")) {
        a.mul_add(b, c)
    } else {
        a * b + c
    }
}

/// `e^x`, relative error below 1e-13, for |x| < 700.
#[inline(always)]
pub fn exp(x: f64) -> f64 {
    const LN2_HI: f64 = 0.693_147_180_369_123_8;
    const LN2_LO: f64 = 1.908_214_929_270_587_7e-10;
    let k = (x * std::f64::consts::LOG2_E).round_ties_even();
    let r = fma(k, -LN2_LO, fma(k, -LN2_HI, x));
    // Taylor series to r^12 / 12!, |r| <= ln2 / 2, evaluated pairwise.
    let r2 = r * r;
    let r4 = r2 * r2;
    let a = fma(r, 1.0, 1.0);
    let b = fma(r, 1.0 / 6.0, 0.5);
    let c = fma(r, 1.0 / 120.0, 1.0 / 24.0);
    let d = fma(r, 1.0 / 5040.0, 1.0 / 720.0);
    let e = fma(r, 1.0 / 362_880.0, 1.0 / 40_320.0);
    let f = fma(r, 1.0 / 39_916_800.0, 1.0 / 3_628_800.0);
    let lo = fma(b, r2, a);
    let mid = fma(d, r2, c);
    let hi = fma(fma(r2, 1.0 / 479_001_600.0, f), r2, e);
    let y = fma(fma(hi, r4, mid), r4, lo);
    y * f64::from_bits(((k as i64 + 1023) as u64) << 52)
}

/// The natural logarithm, absolute and relative error below 1e-13, for
/// normal positive `x`.
#[inline(always)]
fn ln(x: f64) -> f64 {
    const LN2: f64 = std::f64::consts::LN_2;
    // x = m · 2^k with m between √½ and √2.
    let bits = x.to_bits() + ((1023 << 52) - std::f64::consts::FRAC_1_SQRT_2.to_bits());
    let k = (bits >> 52) as i64 - 1023;
    let m = f64::from_bits((bits & ((1 << 52) - 1)) + std::f64::consts::FRAC_1_SQRT_2.to_bits());
    // 2 atanh s, |s| < 0.172.
    let s = (m - 1.0) / (m + 1.0);
    let z = s * s;
    let z2 = z * z;
    let a = fma(z, 2.0 / 5.0, 2.0 / 3.0);
    let b = fma(z, 2.0 / 9.0, 2.0 / 7.0);
    let c = fma(z, 2.0 / 13.0, 2.0 / 11.0);
    let d = fma(z, 2.0 / 17.0, 2.0 / 15.0);
    let y = fma(fma(fma(d, z2, c), z2, b), z2, a);
    fma(k as f64, LN2, fma(s * z, y, 2.0 * s))
}

/// WebAssembly has no functions of its own for these, and what stands in for
/// them took a fifth of a song full of valves.
const OWN: bool = cfg!(target_family = "wasm");

/// `x^y` for `x` ≥ 0.
#[inline(always)]
fn pow(x: f64, y: f64) -> f64 {
    if !OWN {
        x.powf(y)
    } else if x < f64::MIN_POSITIVE {
        0.0
    } else {
        exp(y * ln(x))
    }
}

/// `ln(1 + x)` for `x` > 0.
#[inline(always)]
fn ln_1p(x: f64) -> f64 {
    if !OWN {
        x.ln_1p()
    } else if x < 1e-5 {
        x - x * x * (0.5 - x * (1.0 / 3.0))
    } else {
        ln(1.0 + x)
    }
}

/// Below this many e-folds under 1 A a junction is off: 3e-20 A.
const OFF: f64 = -45.0;
/// Above this many e-folds over 1 A (33 A) the exponential continues as a
/// straight line, so that no voltage can overflow it.
const LINEAR: f64 = 3.5;

/// One or two opposed exponential junctions:
/// `i = e^((v-vf)/nf) - e^((-v-vr)/nr) - i0`.
/// `vf` is the voltage at which the forward side would carry 1 A.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Junction {
    vf: f64,
    inv_nf: f64,
    vr: f64,
    inv_nr: f64,
    i0: f64,
}

/// Exponential side: (current, slope) at `x` e-folds.
#[inline(always)]
fn side(x: f64, inv_n: f64) -> (f64, f64) {
    if x < OFF {
        (0.0, 0.0)
    } else if x > LINEAR {
        let top = 33.115_451_958_692_31;
        (top * (1.0 + x - LINEAR), top * inv_n)
    } else {
        let e = exp(x);
        (e, e * inv_n)
    }
}

impl Junction {
    /// Saturation current `is`, emission voltage `n` (ideality × VT).
    pub fn diode(is: f64, n: f64) -> Self {
        Junction {
            vf: -n * is.ln(),
            inv_nf: 1.0 / n,
            vr: 1e9,
            inv_nr: 1.0,
            i0: is,
        }
    }
    /// A diode that breaks down softly at `vz` (5 mA there).
    fn zener(is: f64, n: f64, vz: f64, nz: f64) -> Self {
        Junction {
            vr: vz - nz * 0.005f64.ln(),
            inv_nr: 1.0 / nz,
            ..Self::diode(is, n)
        }
    }
    /// Two different diodes back to back in parallel.
    pub fn antiparallel(self, other: Self) -> Option<Self> {
        (self.vr > 1e8 && other.vr > 1e8).then_some(Junction {
            vr: other.vf,
            inv_nr: other.inv_nf,
            i0: self.i0 - other.i0,
            ..self
        })
    }
    /// Keeps a node within ±`rail`: one microamp at the rail, e-fold per `n`.
    fn clamp(rail: f64, n: f64) -> Self {
        let v = rail - n * 1e-6f64.ln();
        Junction {
            vf: v,
            inv_nf: 1.0 / n,
            vr: v,
            inv_nr: 1.0 / n,
            i0: 0.0,
        }
    }
    #[inline(always)]
    fn eval(&self, v: f64) -> (f64, f64) {
        let (f, gf) = side((v - self.vf) * self.inv_nf, self.inv_nf);
        let (r, gr) = side((-v - self.vr) * self.inv_nr, self.inv_nr);
        (f - r - self.i0, gf + gr)
    }
    /// Voltages beyond which each side's slope exceeds `crit`.
    fn corners(&self, crit: f64) -> [f64; 2] {
        let corner = |v1: f64, inv_n: f64| v1 + (crit / inv_n).ln().min(0.0) / inv_n;
        [corner(self.vf, self.inv_nf), corner(self.vr, self.inv_nr)]
    }
    /// SPICE-style junction limiting: a Newton step that lands far up an
    /// exponential is shortened to what the *current* step asked for.
    #[inline(always)]
    fn limit(&self, new: f64, old: f64, corners: &[f64; 2]) -> f64 {
        if new > corners[0] && (new - old) * self.inv_nf > 2.0 {
            shorten(new, old, corners[0], self.inv_nf)
        } else if -new > corners[1] && (old - new) * self.inv_nr > 2.0 {
            -shorten(-new, -old, corners[1], self.inv_nr)
        } else {
            new
        }
    }
}

#[cold]
fn shorten(new: f64, old: f64, corner: f64, inv_n: f64) -> f64 {
    let from = old.max(corner);
    (from + (1.0 + (new - from).max(0.0) * inv_n).ln() / inv_n).min(new)
}

/// `max(x, 0)` with a quadratic knee of half-width `d`: (value, slope).
#[inline(always)]
fn knee(x: f64, d: f64) -> (f64, f64) {
    if x <= -d {
        (0.0, 0.0)
    } else if x >= d {
        (x, 1.0)
    } else {
        let t = x + d;
        (t * t / (4.0 * d), t / (2.0 * d))
    }
}

/// Half-width of the subthreshold knee of FETs, volts.
const FET_KNEE: f64 = 0.12;

/// Koren's plate-current fit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Koren {
    mu_inv: f64,
    ex: f64,
    k: f64,
    kp: f64,
    kvb: f64,
}

impl Koren {
    /// (current, d/dvpk, d/dvgk)
    fn eval(&self, vpk: f64, vgk: f64) -> (f64, f64, f64) {
        if vpk <= 0.0 {
            // No current flows backwards; a whisker of slope guides Newton.
            return (vpk * 1e-9, 1e-9, 0.0);
        }
        let root = (self.kvb + vpk * vpk).sqrt();
        let x = self.kp * (self.mu_inv + vgk / root);
        let (soft, dsoft) = if x > 40.0 {
            (x, 1.0)
        } else if x < -40.0 {
            return (vpk * 1e-9, 1e-9, 0.0);
        } else {
            let e = exp(x);
            (ln_1p(e), e / (1.0 + e))
        };
        let e1 = vpk / self.kp * soft;
        let i = self.k * pow(e1, self.ex);
        let di = if e1 > 0.0 { self.ex * i / e1 } else { 0.0 };
        let dx_dvpk = -self.kp * vgk * vpk / (root * root * root);
        let de_dvpk = soft / self.kp + vpk / self.kp * dsoft * dx_dvpk;
        let de_dvgk = vpk * dsoft / root;
        (i + vpk * 1e-9, di * de_dvpk + 1e-9, di * de_dvgk)
    }
}

/// The current of one port as a function of its voltage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Law {
    Junction(Junction),
    /// Half of a FET: `beta * max(v - vt, 0)²`.
    Fet { beta: f64, vt: f64 },
    /// `imax * tanh(gm / imax * v)`.
    Tanh { imax: f64, gain: f64 },
    /// Space-charge grid current, soft onset near 0 V.
    Grid { g: f64, c: f64, ex: f64 },
    /// Depends on its own voltage (plate) and the previous port's (grid).
    Plate(Koren),
}

impl Law {
    /// (current, slope, slope against the previous port's voltage)
    #[inline(always)]
    pub fn eval(&self, v: f64, prev: f64) -> (f64, f64, f64) {
        match self {
            Law::Junction(j) => {
                let (i, g) = j.eval(v);
                (i, g, 0.0)
            }
            Law::Fet { beta, vt } => {
                let (h, dh) = knee(v - vt, FET_KNEE);
                (beta * h * h, 2.0 * beta * h * dh, 0.0)
            }
            Law::Tanh { imax, gain } => {
                let t = (gain * v).clamp(-300.0, 300.0);
                let e = exp(-2.0 * t.abs());
                let y = (1.0 - e) / (1.0 + e);
                (imax * y.copysign(t), imax * gain * (1.0 - y * y), 0.0)
            }
            Law::Grid { g, c, ex } => {
                let x = c * v;
                if x < -40.0 {
                    return (0.0, 0.0, 0.0);
                }
                let (soft, d) = if x > 40.0 {
                    (x, 1.0)
                } else {
                    let e = exp(x);
                    (ln_1p(e), e / (1.0 + e))
                };
                let h = soft / c;
                let i = g * pow(h, *ex);
                (i, ex * i / h * d, 0.0)
            }
            Law::Plate(k) => k.eval(v, prev),
        }
    }

    /// Voltage over which the law bends noticeably.
    pub fn scale(&self) -> f64 {
        match self {
            Law::Junction(j) => {
                let two_sided = j.vr < 1e8;
                (1.0 / j.inv_nf).min(if two_sided { 1.0 / j.inv_nr } else { f64::INFINITY })
            }
            Law::Fet { .. } => FET_KNEE,
            Law::Tanh { gain, .. } => 1.0 / gain,
            Law::Grid { c, .. } => 1.0 / c,
            Law::Plate(_) => 3.0,
        }
    }

    /// The open interval of voltages in which the port's current stays below
    /// `amps` and its slope below `slope`; empty if there is none.
    pub fn quiet(&self, amps: f64, slope: f64) -> (f64, f64) {
        match self {
            Law::Junction(j) if j.i0.abs() < amps => {
                let edge = |v1: f64, inv_n: f64| {
                    v1 + (amps - j.i0.abs()).min(slope / inv_n).ln() / inv_n
                };
                (-edge(j.vr, j.inv_nr), edge(j.vf, j.inv_nf))
            }
            Law::Fet { vt, .. } => (f64::NEG_INFINITY, vt - FET_KNEE),
            _ => (0.0, 0.0),
        }
    }

    /// Where [`limit`](Law::limit) becomes careful: the voltages (forward,
    /// reverse) at which the port's slope reaches `crit`.
    pub fn corners(&self, crit: f64) -> [f64; 2] {
        match self {
            Law::Junction(j) => j.corners(crit),
            _ => [0.0; 2],
        }
    }

    /// Shorten a Newton step that the law can't be trusted over.
    #[inline(always)]
    pub fn limit(&self, new: f64, old: f64, corners: &[f64; 2]) -> f64 {
        match self {
            Law::Junction(j) => j.limit(new, old, corners),
            Law::Fet { vt, .. } => {
                // Entering conduction from far below: land just inside.
                if old < vt - FET_KNEE && new > vt + 1.0 { vt + 1.0 } else { new }
            }
            Law::Tanh { gain, .. } => {
                // From deep saturation the slope says nothing; aim for the knee.
                let knee = 2.0 / gain;
                if old * gain > 3.0 && new < -knee {
                    -knee
                } else if old * gain < -3.0 && new > knee {
                    knee
                } else {
                    new
                }
            }
            Law::Grid { .. } => {
                if new > old + 2.0 && new > 0.0 { old.max(0.0) + 2.0 } else { new }
            }
            Law::Plate(_) => {
                if new < 0.0 && old > 1.0 { 0.2 * old } else { new }
            }
        }
    }
}

/// (junction, series resistance)
pub fn diode(kind: DiodeKind) -> (Junction, f64) {
    match kind {
        DiodeKind::Silicon => (Junction::diode(2.52e-9, 1.752 * VT), 0.568),
        DiodeKind::Germanium => (Junction::diode(2.0e-7, 1.3 * VT), 7.0),
        DiodeKind::Schottky => (Junction::diode(1.2e-7, 1.04 * VT), 5.0),
        DiodeKind::RedLed => (Junction::diode(9.35e-20, 1.732 * VT), 2.0),
        DiodeKind::Zener5V1 => (Junction::zener(1.0e-14, 1.02 * VT, 5.1, 2.6 * VT), 8.0),
    }
}

/// Transport-form Ebers-Moll.
pub struct Bjt {
    pub junction: Junction,
    pub beta_f: f64,
    pub beta_r: f64,
}

pub fn bjt(kind: BjtKind) -> Bjt {
    let (is, n, beta_f, beta_r) = match kind {
        BjtKind::Silicon => (2.0e-14, 1.0, 200.0, 4.0),
        BjtKind::HighGain => (1.0e-14, 1.0, 520.0, 5.0),
        BjtKind::Germanium => (3.0e-7, 1.05, 80.0, 8.0),
    };
    Bjt {
        junction: Junction::diode(is, n * VT),
        beta_f,
        beta_r,
    }
}

/// Square-law FET halves: gate-source and gate-drain see the same law.
pub fn jfet() -> Law {
    // 4 mA at zero bias, pinched off at -2 V.
    Law::Fet {
        beta: 1.0e-3,
        vt: -2.0,
    }
}

pub fn jfet_gate() -> Junction {
    Junction::diode(1.0e-14, VT)
}

pub fn mosfet() -> Law {
    Law::Fet {
        beta: 0.04,
        vt: 1.9,
    }
}

pub fn body_diode() -> Junction {
    Junction::diode(1.0e-13, 1.1 * VT)
}

/// (grid, plate)
pub fn triode(kind: TriodeKind) -> (Law, Law) {
    let grid = Law::Grid {
        g: 6.06e-4,
        c: 13.9,
        ex: 1.354,
    };
    let koren = match kind {
        TriodeKind::HighMu => Koren {
            mu_inv: 1.0 / 100.0,
            ex: 1.4,
            k: 2.0 / 1060.0,
            kp: 600.0,
            kvb: 300.0,
        },
        TriodeKind::MediumMu => Koren {
            mu_inv: 1.0 / 21.5,
            ex: 1.3,
            k: 2.0 / 1180.0,
            kp: 84.0,
            kvb: 300.0,
        },
    };
    (grid, Law::Plate(koren))
}

/// A photoresistor facing a light-emitting diode.
///
/// Its state is one number m between 0 (dark) and 1 (settled at 10 mA). The
/// conductance grows with m³. Light works against a loss that grows with the
/// square of what is there,
///
/// `dm/dt = (√x − m²) / T`, x being the current through the diode in units of
/// 10 mA,
///
/// which has all that makes the sound of such parts: settled, the conductance
/// follows the light by a power law with exponent ¾; more light works faster;
/// and in the dark m falls like 1 / (1 + t / T), so that the resistance climbs
/// at once and then takes ever longer, without a time constant of its own.
/// Carriers caught in traps make the way down far slower than the way up, so
/// T differs between the two.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Photocell {
    /// Siemens without light, and what 10 mA add to that.
    dark: f64,
    lit: f64,
    /// 1 / T on the way up and down.
    rise: f64,
    fall: f64,
}

impl Photocell {
    /// T on the way up: nine tenths of the way in 3 ms at 10 mA, in 5 ms at
    /// 1 mA.
    const RISE_SECONDS: f64 = 1.5e-3;
    /// The current that everything is measured by, amperes.
    const FULL: f64 = 0.01;
    /// More than this many times as much makes no more difference: a real
    /// light would have burnt out.
    const BLINDING: f64 = 10.0;

    pub fn new(dark: f64, lit: f64, fall: f64) -> Photocell {
        let sane = |v: f64, lo: f64, hi: f64, not: f64| if v.is_finite() { v.abs().clamp(lo, hi) } else { not };
        let lit = 1.0 / sane(lit, 1.0, 1e9, 1e3);
        let dark = (1.0 / sane(dark, 1.0, 1e12, 1e7)).min(lit);
        // A hundredth of the conductance is where m³ is a hundredth.
        let down = sane(fall, 1e-3, 100.0, 0.2) / (100f64.cbrt() - 1.0);
        Photocell { dark, lit: lit - dark, rise: 1.0 / down.min(Self::RISE_SECONDS), fall: 1.0 / down }
    }

    /// How bright `amps` through the diode are.
    #[inline(always)]
    pub fn light(amps: f64) -> f64 {
        if amps > 0.0 { (amps / Self::FULL).min(Self::BLINDING) } else { 0.0 }
    }

    /// The state after `h` seconds of that light. In the dark this is the
    /// exact solution; in the light it is near enough to it, and shortened
    /// where a long step would overshoot.
    #[inline(always)]
    pub fn step(&self, m: f64, light: f64, h: f64) -> f64 {
        let to = light.sqrt();
        let k = (h * if to > m * m { self.rise } else { self.fall }).min(0.5);
        (m + k * to) / (1.0 + k * m)
    }

    /// Where the state ends up in steady light.
    pub fn settled(light: f64) -> f64 {
        light.sqrt().sqrt()
    }

    #[inline(always)]
    pub fn conductance(&self, m: f64) -> f64 {
        self.dark + self.lit * m * m * m
    }
}

/// The op-amp macro model: a transconductance into a compensation capacitor,
/// whose voltage is held within the rails and buffered to the output.
pub mod opamp {
    use super::Junction;
    /// Compensation capacitor, farads.
    pub const CC: f64 = 30e-12;
    /// Gain-bandwidth product, hertz.
    const GBW: f64 = 3.0e6;
    pub const GM: f64 = 2.0 * std::f64::consts::PI * GBW * CC;
    /// Conductance across the capacitor: sets the DC gain (106 dB).
    pub const LEAK: f64 = GM / 2.0e5;
    pub const OUT_OHMS: f64 = 75.0;
    /// Input offset, volts. Also what gets oscillators going.
    pub const OFFSET: f64 = 0.2e-3;

    /// The knee is 3% of the rail wide, at most 60 mV per e-fold.
    pub fn clamp(rail: f64) -> Junction {
        Junction::clamp(rail, (0.01 * rail).clamp(1e-3, 0.06))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp_is_accurate() {
        let mut x = -699.0;
        while x < 699.0 {
            let (a, b) = (exp(x), x.exp());
            assert!((a / b - 1.0).abs() < 2e-13, "{x}: {a} {b}");
            x += 0.317;
        }
        assert_eq!(exp(0.0), 1.0);
    }

    #[test]
    fn ln_is_accurate() {
        let mut x = 1e-30;
        while x < 1e30 {
            let (a, b) = (ln(x), x.ln());
            assert!((a - b).abs() < 1e-13 * b.abs().max(1.0), "{x}: {a} {b}");
            x *= 1.0317;
        }
        assert_eq!(ln(1.0), 0.0);
        // What `ln_1p` leaves to it.
        for x in [1e-5f64, 3.3e-4, 0.02, 0.7] {
            assert!((ln(1.0 + x) / x.ln_1p() - 1.0).abs() < 1e-10, "{x}");
        }
    }

    /// The promises made where the part is described, whatever the step.
    #[test]
    fn a_photocell_keeps_its_times_at_every_rate() {
        let cell = Photocell::new(1e7, 1e3, 0.2);
        let ohms = |m: f64| 1.0 / cell.conductance(m);
        assert!((ohms(0.0) / 1e7 - 1.0).abs() < 1e-9 && (ohms(1.0) / 1e3 - 1.0).abs() < 1e-9);
        // Settled light follows the power law.
        for x in [0.01, 0.1, 1.0, 5.0f64] {
            let g = cell.conductance(Photocell::settled(x)) - 1e-7;
            assert!((g / (9.999e-4 * x.powf(0.75)) - 1.0).abs() < 1e-3, "{x}: {g}");
        }
        for rate in [22_050.0, 44_100.0, 48_000.0, 192_000.0] {
            let h = 1.0 / rate;
            let until = |mut m: f64, light: f64, there: &dyn Fn(f64) -> bool| {
                let mut steps = 0;
                while !there(m) {
                    m = cell.step(m, light, h);
                    steps += 1;
                    assert!(steps < 100_000_000);
                }
                (steps as f64 * h, m)
            };
            let fall = until(1.0, 0.0, &|m| cell.conductance(m) - 1e-7 <= 1e-5).0;
            assert!((fall - 0.2).abs() < 0.0005, "falls in {fall} s at {rate}");
            // Fast first, then ever slower: each tenfold takes longer.
            let to = |r: f64| until(1.0, 0.0, &|m| ohms(m) >= r).0;
            let (a, b, c) = (to(1e4), to(1e5), to(1e6));
            assert!(a > 0.05 && b - a > 1.8 * a && c - b > 1.8 * (b - a), "{a} {b} {c}");
            let rise = |x: f64| until(0.0, x, &|m| cell.conductance(m) >= 0.9 * cell.conductance(Photocell::settled(x))).0;
            assert!((rise(1.0) - 0.003).abs() < 0.0002, "rises in {} s at {rate}", rise(1.0));
            assert!((rise(0.1) - 0.0054).abs() < 0.0003, "rises in {} s at {rate}", rise(0.1));
            let (m, x) = (Photocell::settled(0.3), 0.3);
            assert!((cell.step(m, x, h) - m).abs() < 1e-12, "stays where it is settled");
        }
        // Absurd values and endless steps stay in range.
        for v in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::MIN_POSITIVE, f64::MAX] {
            for c in [Photocell::new(v, 1e3, 0.2), Photocell::new(1e7, v, 0.2), Photocell::new(1e7, 1e3, v), Photocell::new(v, v, v)] {
                let mut m = 0.0;
                for (amps, h) in [(1e9, 1.0), (f64::NAN, 1e9), (-5.0, 1e-9), (0.02, 1e-5), (f64::INFINITY, 1e6)] {
                    m = c.step(m, Photocell::light(amps), h);
                    let g = c.conductance(m);
                    assert!((0.0..2.0).contains(&m) && (1e-12..10.0).contains(&g), "{c:?}: {m} {g}");
                }
            }
        }
    }

    /// Slopes must match the currents, or Newton limps.
    #[test]
    fn slopes_are_derivatives() {
        let (grid, plate) = triode(TriodeKind::HighMu);
        let (_, plate2) = triode(TriodeKind::MediumMu);
        let laws = [
            (Law::Junction(diode(DiodeKind::Silicon).0), -1.0, 0.9),
            (Law::Junction(diode(DiodeKind::Zener5V1).0), -5.5, 0.8),
            (Law::Junction(opamp::clamp(9.0)), -9.4, 9.4),
            (jfet(), -3.0, 1.0),
            (mosfet(), 0.0, 5.0),
            (Law::Tanh { imax: 1e-3, gain: 20.0 }, -0.4, 0.4),
            (grid, -1.0, 2.0),
            (plate, 1.0, 300.0),
            (plate2, 1.0, 300.0),
        ];
        for (law, lo, hi) in laws {
            for k in 0..=200 {
                let v = lo + (hi - lo) * k as f64 / 200.0 + 1.234e-4;
                for prev in [-3.0, -0.7, 0.2] {
                    let h = 1e-6;
                    let (_, g, gx) = law.eval(v, prev);
                    let num = (law.eval(v + h, prev).0 - law.eval(v - h, prev).0) / (2.0 * h);
                    let numx = (law.eval(v, prev + h).0 - law.eval(v, prev - h).0) / (2.0 * h);
                    let tol = |a: f64| 1e-4 * a.abs() + 1e-8;
                    assert!((g - num).abs() < tol(num), "{law:?} at {v}: {g} vs {num}");
                    assert!((gx - numx).abs() < tol(numx), "{law:?} at {v},{prev}: {gx} vs {numx}");
                }
            }
        }
    }

    #[test]
    fn devices_have_sane_operating_points() {
        let at = |j: Junction, v: f64| j.eval(v).0;
        let (si, _) = diode(DiodeKind::Silicon);
        assert!((0.5e-3..2e-3).contains(&at(si, 0.6)));
        let (ge, _) = diode(DiodeKind::Germanium);
        assert!((0.3e-3..3e-3).contains(&at(ge, 0.28)));
        let (led, _) = diode(DiodeKind::RedLed);
        assert!((0.3e-3..3e-3).contains(&at(led, 1.65)));
        let (z, _) = diode(DiodeKind::Zener5V1);
        assert!((at(z, -5.1) + 0.005).abs() < 1e-4);
        assert!(at(z, -4.0).abs() < 1e-6);
        // A high-mu triode at 250 V plate, -2 V grid runs near 1.2 mA.
        let (_, plate) = triode(TriodeKind::HighMu);
        let i = plate.eval(250.0, -2.0).0;
        assert!((0.8e-3..1.6e-3).contains(&i), "{i}");
        // Nothing overflows.
        assert!(at(si, 1e6).is_finite() && at(si, -1e6).is_finite());
    }
}
