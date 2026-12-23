//! Pitch-synchronous overlap-add in real time.
//!
//! The sound is cut into two-period grains centred on the glottal pulses and
//! the grains are laid out again at the wanted period. Because a grain is
//! one vocal-tract response, the formants stay where they were while the
//! pitch moves; reading a grain faster or slower moves the formants alone.
//! Unvoiced sound is passed through in place.
//!
//! Three parts: [`Source`] holds the input and tracks its pitch, [`Marker`]
//! finds the pulses, [`Layer`] schedules and renders one output voice.

use super::tracker::Tracker;
use super::util::{History, Sinc, TAPS, dot, rise};

/// Grain spacing where there is no pitch, seconds.
const PLAIN: f64 = 0.005;
const MARKS: usize = 64;
const GRAINS: usize = 24;

/// Pitch range and delay of a pitch-synchronous kernel.
#[derive(Clone, Copy)]
pub(crate) struct Range {
    pub lo: f32,
    pub hi: f32,
    /// Seconds between input and output.
    pub delay: f32,
}

/// Any singer, C2 up to C6.
pub(crate) const FULL: Range = Range {
    lo: 65.0,
    hi: 1100.0,
    delay: 0.023,
};
/// Half the delay for voices that stay above C3.
pub(crate) const HIGH: Range = Range {
    lo: 128.0,
    hi: 1500.0,
    delay: 0.0125,
};

impl Range {
    /// From `Config::mode`: 0 = any voice, 1 = high voices, low delay.
    pub fn from_mode(mode: u32) -> Self {
        if mode == 1 { HIGH } else { FULL }
    }
}

/// Input history with its pitch.
pub(crate) struct Source {
    pub left: History,
    pub right: History,
    pub tracker: Tracker,
    /// Index of the newest sample; −1 before the first.
    pub now: i64,
    pub delay: i64,
    pub sr: f32,
    marker: Marker,
    sinc: Sinc,
}

impl Source {
    /// `reach`: how much older than the main delay a layer may read, seconds.
    pub fn new(sr: f32, range: Range, reach: f32) -> Self {
        let tracker = Tracker::new(sr, range.lo, range.hi);
        let len = ((range.delay + reach) * sr + 3.0 * tracker.longest()) as usize + 64;
        Self {
            left: History::new(len),
            right: History::new(len),
            tracker,
            now: -1,
            delay: (range.delay * sr).round() as i64,
            sr,
            marker: Marker::new(sr),
            sinc: Sinc::new(),
        }
    }

    /// Feed one stereo sample. True when the tracker has a new frame.
    pub fn push(&mut self, l: f32, r: f32) -> bool {
        self.left.push(l);
        self.right.push(r);
        self.now += 1;
        self.tracker.push(0.5 * (l + r))
    }

    /// The input as it comes out of the plain delay.
    pub fn dry(&self) -> (f32, f32) {
        let i = self.now - self.delay;
        (self.left.get(i), self.right.get(i))
    }

    pub fn reset(&mut self) {
        self.left.reset();
        self.right.reset();
        self.tracker.reset();
        self.marker.reset();
        self.now = -1;
    }
}

/// A glottal pulse in the input.
#[derive(Clone, Copy, Default)]
struct Mark {
    at: f64,
    period: f64,
}

/// Follows the pulses from one to the next by waveform similarity, so every
/// grain sits at the same phase of its period.
struct Marker {
    marks: [Mark; MARKS],
    count: usize,
    /// Marks since the chain was started.
    age: u32,
    /// Shortest stretch of signal worth comparing.
    min_len: usize,
}

impl Marker {
    fn new(sr: f32) -> Self {
        Self {
            marks: [Mark::default(); MARKS],
            count: 0,
            age: 0,
            min_len: (0.005 * sr) as usize,
        }
    }

    fn reset(&mut self) {
        self.count = 0;
        self.age = 0;
    }

    fn last(&self) -> Mark {
        self.marks[(self.count + MARKS - 1) % MARKS]
    }

    fn add(&mut self, m: Mark) {
        self.marks[self.count % MARKS] = m;
        self.count += 1;
    }

    /// The pulse closest to input time `t`, extending the chain as needed.
    fn nearest(&mut self, t: f64, tracker: &Tracker) -> Mark {
        let period = tracker.period(t);
        if self.count == 0 || t - self.last().at > 1.6 * period {
            let at = pulse_near(tracker, t, period).map_or(t, |(at, _)| at);
            self.age = 0;
            self.add(Mark { at, period });
        }
        while self.last().at + 0.5 * self.last().period < t {
            self.extend(tracker);
        }
        let known = self.count.min(MARKS);
        let best = (0..known)
            .map(|k| self.marks[(self.count - 1 - k) % MARKS])
            .min_by(|a, b| (a.at - t).abs().total_cmp(&(b.at - t).abs()))
            .unwrap_or_default();
        // A layer reading further back than the chain goes.
        if (best.at - t).abs() > 0.9 * period {
            Mark { at: t, period }
        } else {
            best
        }
    }

    fn extend(&mut self, tracker: &Tracker) {
        let last = self.last();
        let guess = tracker.period(last.at);
        let period = tracker.period(last.at + 0.5 * guess);
        let step = self.match_step(tracker, last.at, period).unwrap_or(period);
        let mut at = last.at + step;
        // Creep towards the energy centre of the period. Nearly nothing per
        // step, so it can't be heard as detuning; more just after an onset.
        if let Some((pulse, trust)) = pulse_near(tracker, at, period) {
            let most = (0.04 * 0.6f64.powi(self.age.min(30) as i32)).max(0.0012) * period;
            at += (0.5 * trust * (pulse - at)).clamp(-most, most);
        }
        self.age += 1;
        self.add(Mark { at, period });
    }

    /// Distance from the pulse at `from` to the next, by normalised
    /// cross-correlation around the tracked period.
    fn match_step(&self, tracker: &Tracker, from: f64, period: f64) -> Option<f64> {
        let low = tracker.low();
        let centre = from.round() as i64 + tracker.low_delay();
        let guess = period.round() as i64;
        let reach = (0.07 * period) as i64 + 3;
        let len = (period as usize).max(self.min_len);
        // The newest usable sample bounds how far right we can look.
        let room = low.end() - 1 - (centre + guess + reach + 2);
        let ahead = (len as i64 / 2).min(room);
        let start = centre + ahead - len as i64;
        let reference = low.slice(start, len);
        let own = dot(reference, reference);
        if own < 1e-9 {
            return None;
        }
        let score = |k: i64| {
            let c = low.slice(start + k, len);
            dot(reference, c) / (own * dot(c, c) + 1e-18).sqrt()
        };
        let coarse = (tracker.hop() as i64 / 32).max(1);
        let mut best = (guess, score(guess));
        let mut k = guess - reach;
        while k <= guess + reach {
            let s = score(k);
            if s > best.1 {
                best = (k, s);
            }
            k += coarse;
        }
        let around = best.0;
        for k in around - coarse + 1..around + coarse {
            let s = score(k);
            if s > best.1 {
                best = (k, s);
            }
        }
        if best.1 < 0.35 {
            return None;
        }
        let (a, c) = (score(best.0 - 1), score(best.0 + 1));
        let bend = a - 2.0 * best.1 + c;
        let off = if bend < -1e-9 {
            (0.5 * (a - c) / bend).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        Some(best.0 as f64 + off as f64)
    }
}

/// Where in the period around `t` the excitation energy is concentrated,
/// and how concentrated it is (0..1): the first circular moment of the
/// differentiated signal's power. A plain sine has no centre and gives ~0.
fn pulse_near(tracker: &Tracker, t: f64, period: f64) -> Option<(f64, f64)> {
    let low = tracker.low();
    let shift = tracker.low_delay();
    let len = period.round().max(4.0) as i64;
    let newest = low.end() - 1 - shift;
    let from = (t.round() as i64 - len / 2).min(newest - len);
    let x = low.slice(from + shift - 1, len as usize + 1);
    let stride = (len as usize / 96).max(1);
    let (mut c, mut s, mut e) = (0.0f32, 0.0f32, 1e-12f32);
    for i in (0..len as usize).step_by(stride) {
        let d = x[i + 1] - x[i];
        let p = d * d;
        let a = i as f32 / len as f32;
        c += p * crate::math::sin2pi(a + 0.25);
        s += p * crate::math::sin2pi(a);
        e += p;
    }
    if e < 1e-11 {
        return None;
    }
    let phase = s.atan2(c) as f64 / std::f64::consts::TAU;
    let at = from as f64 + phase * period;
    let at = at + ((t - at) / period).round() * period;
    Some((at, ((c * c + s * s).sqrt() / e) as f64))
}

/// What a layer should do with the pitch at some input time.
#[derive(Clone, Copy)]
pub(crate) struct Order {
    pub voiced: bool,
    /// Semitones from the sung pitch to the wanted one.
    pub shift: f32,
    /// Exact output pitch in Hz, used when `shift` is audible.
    pub hz: f32,
    /// Formant frequency ratio.
    pub formant: f32,
}

#[derive(Clone, Copy, Default)]
struct Grain {
    on: bool,
    /// Output time of the centre.
    centre: f64,
    /// Input time that lands on the centre.
    source: f64,
    /// Window half-lengths in output samples.
    rise: f64,
    fall: f64,
    /// Input samples per output sample.
    rate: f64,
    gain: f32,
    /// For `rate == 1` the fractional position never changes.
    weights: [f32; TAPS],
    whole: i64,
}

/// One output voice.
pub(crate) struct Layer {
    grains: [Grain; GRAINS],
    /// Slot of the newest grain.
    head: usize,
    /// Planned centre of the next grain and when to decide on it.
    next: f64,
    decide: f64,
    voiced: bool,
    /// Distance planned from the newest grain to the next.
    spacing: f64,
}

impl Layer {
    pub fn new() -> Self {
        Self {
            grains: [Grain::default(); GRAINS],
            head: 0,
            next: 0.0,
            decide: 0.0,
            voiced: false,
            spacing: 1.0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Render the output sample at `src.now`. `behind` is extra delay in
    /// samples (humanised harmonies); `order` maps an input time to what is
    /// wanted there.
    #[inline]
    pub fn run(
        &mut self,
        src: &mut Source,
        behind: f64,
        order: impl Fn(&Tracker, f64) -> Order,
    ) -> (f32, f32) {
        let now = src.now as f64;
        // Bounded: every launch moves `decide` forward by at least a sample.
        for _ in 0..4 {
            if now < self.decide {
                break;
            }
            self.launch(src, behind, &order);
        }
        self.render(src)
    }

    fn launch(&mut self, src: &mut Source, behind: f64, order: &impl Fn(&Tracker, f64) -> Order) {
        let now = src.now as f64;
        let delay = src.delay as f64 + behind;
        let plain = PLAIN * src.sr as f64;
        let before = self.grains[self.head].centre;
        let o = order(&src.tracker, self.next - delay);
        let rate = o.formant as f64;
        let mut g = Grain {
            on: true,
            centre: self.next,
            source: self.next - delay,
            rate,
            gain: 1.0,
            ..Grain::default()
        };
        let mut natural = plain;
        if o.voiced {
            let mark = src.marker.nearest(g.source, &src.tracker);
            if self.voiced {
                g.source = mark.at;
                if transparent(&o) {
                    // Slide back into place and stay there: untouched notes
                    // come out exactly as they went in.
                    let most = 0.02 * mark.period;
                    g.centre += (mark.at + delay - g.centre).clamp(-most, most);
                }
            } else {
                // Come in exactly in place, on a pulse.
                let mut at = mark.at;
                while at + delay < before + 0.4 * plain {
                    at += mark.period;
                }
                (g.source, g.centre) = (at, at + delay);
            }
            natural = mark.period / rate;
            let out = wanted_period(&o, mark.period, src.sr as f64);
            g.gain = (out / mark.period * rate).clamp(0.05, 8.0).sqrt() as f32;
            self.spacing = out;
        } else {
            self.spacing = plain;
        }
        let gap = (g.centre - before).max(1.0);
        // Neighbours whose windows must add up to one, rather than each
        // spanning its own two periods.
        let steady = o.voiced && self.voiced && !transparent(&o);
        // The window may not start in the past, or it would click.
        g.rise = if steady { natural } else { gap }
            .min(g.centre - now)
            .max(1.0);
        g.fall = if o.voiced { natural } else { plain };
        if !steady && now <= before {
            self.grains[self.head].fall = gap;
        }
        if rate == 1.0 {
            let offset = g.source - g.centre;
            g.whole = offset.floor() as i64;
            g.weights = src.sinc.weights((offset - offset.floor()) as f32);
        }
        self.head = (self.head + 1) % GRAINS;
        self.grains[self.head] = g;
        self.voiced = o.voiced;
        self.next = g.centre + self.spacing;
        // A little early where the newest grain's tail may need adjusting.
        let lead = if o.voiced {
            natural * 1.04 + 1.0
        } else {
            self.spacing
        };
        self.decide = (self.next - lead).max(now + 1.0);
    }

    #[inline]
    fn render(&mut self, src: &Source) -> (f32, f32) {
        let now = src.now as f64;
        let (mut l, mut r) = (0.0, 0.0);
        for g in self.grains.iter_mut().filter(|g| g.on) {
            let x = now - g.centre;
            if x >= g.fall {
                g.on = false;
                continue;
            }
            let half = if x < 0.0 { g.rise } else { g.fall };
            let w = rise(1.0 - (x.abs() / half) as f32) * g.gain;
            if w <= 0.0 {
                continue;
            }
            let newest = src.now - TAPS as i64 / 2;
            if g.rate == 1.0 {
                let i = (src.now + g.whole).min(newest);
                l += w * Sinc::read(&src.left, i, &g.weights);
                r += w * Sinc::read(&src.right, i, &g.weights);
            } else {
                let p = g.source + x * g.rate;
                let i = p.floor();
                let weights = src.sinc.weights((p - i) as f32);
                let i = (i as i64).min(newest);
                l += w * Sinc::read(&src.left, i, &weights);
                r += w * Sinc::read(&src.right, i, &weights);
            }
        }
        (l, r)
    }
}

fn transparent(o: &Order) -> bool {
    o.shift.abs() < 0.005 && o.formant == 1.0
}

/// Output period in samples. With no audible correction it follows the
/// waveform itself, which makes the kernel transparent; otherwise it is the
/// exact wanted pitch.
fn wanted_period(o: &Order, natural: f64, sr: f64) -> f64 {
    let exact = sr / o.hz.clamp(8.0, 12_000.0) as f64;
    let own = natural * crate::math::exp2(-o.shift / 12.0) as f64;
    let t = ((o.shift.abs() - 0.005) / 0.03).clamp(0.0, 1.0) as f64;
    (own + (exact - own) * t).clamp(natural / 8.0, natural * 8.0)
}
