//! A tape machine for one sample.

use std::sync::Arc;

use super::read::{Loop, Reader};
use crate::kernel::{Config, Kernel, KernelDef, MakeCtx, port};
use crate::math::log2;
use crate::osc::util::{Edge, bi, fin, hash, lane_seed};
use crate::sample::Sample;

pub const DEF: KernelDef = KernelDef {
    kind: "tapedeck",
    title: "Tape deck",
    group: "sampler",
    doc: "Loops the sample in its config at any speed, forwards and back, with a motor that takes time to follow. Hold `scrub` and move `place` to drag the tape by hand.",
    inputs: &[
        port(
            "speed",
            1.0,
            -2.0,
            2.0,
            "1 normal, 0 stopped, negative backwards",
        ),
        port(
            "inertia",
            0.15,
            0.0,
            3.0,
            "seconds the motor takes to change speed",
        ),
        port(
            "scrub",
            0.0,
            0.0,
            1.0,
            "above ½ the tape follows `place` instead of the motor",
        ),
        port(
            "place",
            0.0,
            0.0,
            1.0,
            "where to drag the tape, as part of the whole",
        ),
        port(
            "trig",
            0.0,
            0.0,
            1.0,
            "jumps to the start (or the end, if running backwards)",
        ),
        port("start", 0.0, 0.0, 1.0, "start of the loop"),
        port("end", 1.0, 0.0, 1.0, "end of the loop"),
        port(
            "loop fade",
            0.01,
            0.0,
            0.5,
            "seconds of crossfade at the splice",
        ),
        port("wow", 0.0, 0.0, 1.0, "wobble of a worn machine"),
    ],
    outputs: &["left", "right", "position"],
    telemetry: "position (0..1), current speed",
    make: |c, cfg| Box::new(Tape::new(c, cfg)),
};

struct Tape {
    sr: f32,
    seed: u64,
    s: Option<Arc<Sample>>,
    reader: Reader,
    pos: f64,
    speed: f32,
    /// Old playhead that a jump is fading out from, and the loop it was in.
    old: f64,
    old_lp: Option<Loop>,
    fade: f32,
    /// The loop, unless a hand holds the tape, and what it was laid for:
    /// start, end and splice.
    lp: Option<Loop>,
    of: [f64; 3],
    trig: Edge,
    clock: f64,
    level: f32,
}

/// How much of what is heard at `pos` is the beginning of the loop again.
fn over(lp: Option<Loop>, pos: f64) -> f64 {
    match lp {
        None => 0.0,
        Some(l) if pos < l.from || pos >= l.to => 1.0,
        Some(l) if l.fade < 1.0 => 0.0,
        Some(l) => ((pos - l.to + l.fade) / l.fade).max(0.0),
    }
}

impl Tape {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let s = cfg.sample.as_ref().and_then(|n| c.samples.get(n)).cloned();
        Self {
            sr: c.sample_rate,
            seed: lane_seed(c),
            s: s.filter(|s| s.len() > 32 && s.sample_rate > 0.0),
            reader: Reader::new(),
            pos: 0.0,
            speed: 0.0,
            old: 0.0,
            old_lp: None,
            fade: 0.0,
            lp: None,
            of: [0.0; 3],
            trig: Edge::default(),
            clock: 0.0,
            level: 0.0,
        }
    }

    /// Slow wow and fast flutter as a speed factor.
    fn wobble(&mut self, amount: f32) -> f32 {
        self.clock += 1.0 / self.sr as f64;
        if amount <= 0.0 {
            return 1.0;
        }
        let noise = |t: f64, salt: u64| {
            let k = t.floor();
            let x = (t - k) as f32;
            let (a, b) = (
                hash(self.seed ^ salt, k as i64),
                hash(self.seed ^ salt, k as i64 + 1),
            );
            a + (b - a) * x * x * (3.0 - 2.0 * x)
        };
        1.0 + amount * (0.016 * noise(self.clock * 1.7, 1) + 0.004 * noise(self.clock * 17.0, 2))
    }

    /// Lay the loop anew if it is another one, and bring the head into it.
    fn lay(&mut self, of: [f64; 3], s: &Sample) {
        let was = self.lp;
        if of == self.of && was.is_some() {
            return;
        }
        let [from, to, wanted] = of;
        let new = Loop { wrapped: was.is_some_and(|l| l.wrapped), ..Loop::new(s, false, (from, to), from, wanted) };
        (self.lp, self.of) = (Some(new), of);
        // Moved off the head, or a good part of the splice at once: what was
        // heard fades out.
        let now = over(self.lp, self.pos);
        let far = |was: Loop| was.mirror != new.mirror || (was.from - from).abs().max((was.to - to).abs()) > 8.0;
        let jumps = (now - over(was, self.pos)).abs() > 0.05 || now > 0.05 && was.is_none_or(far);
        if jumps && self.fade <= 0.0 {
            (self.old, self.old_lp, self.fade) = (self.pos, was, 1.0);
        }
        self.go_round();
    }

    fn go_round(&mut self) {
        if let Some(l) = self.lp.as_mut().filter(|l| self.pos >= l.to || self.pos < l.from) {
            self.pos = l.from + (self.pos - l.from).rem_euclid(l.to - l.from);
            l.wrapped = true;
        }
    }
}

impl Kernel for Tape {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let Some(s) = self.s.clone() else {
            out.iter_mut().for_each(|o| o.fill(0.0));
            return;
        };
        let len = s.len() as f64;
        let rate = s.sample_rate / self.sr;
        for i in 0..out[0].len() {
            let v = |k: usize, lo: f32, hi: f32| fin(inp[k][i], lo, hi);
            let (a, b) = (v(5, 0.0, 1.0) as f64 * len, v(6, 0.0, 1.0) as f64 * len);
            let (from, to) = (a.min(b), a.max(b).max(a.min(b) + 32.0).min(len));
            let from = from.min(to - 32.0);
            let hand = inp[2][i] > 0.5;
            let wobble = self.wobble(v(8, 0.0, 1.0));
            let (goal, lag) = if hand {
                // Catch up with the hand within some 60 ms.
                let miss = v(3, 0.0, 1.0) as f64 * len - self.pos;
                ((miss as f32 / s.sample_rate * 16.0).clamp(-8.0, 8.0), 0.015)
            } else {
                (bi(inp[0][i], 8.0), v(1, 0.0, 60.0) * 0.33)
            };
            self.speed += (goal - self.speed) / (lag * self.sr).max(1.0);
            let step = self.speed * wobble * rate;

            if self.trig.rise(inp[4][i]) {
                (self.old, self.old_lp, self.fade) = (self.pos, self.lp, 1.0);
                self.pos = if self.speed < 0.0 { to - 1.0 } else { from };
                self.lp = self.lp.map(|l| Loop { wrapped: false, ..l });
            }
            let octaves = log2(step.abs().max(1e-3));
            if hand {
                self.lp = None;
            } else {
                self.lay([from, to, v(7, 0.0, 10.0) as f64 * s.sample_rate as f64], &s);
            }
            let (mut l, mut r) = self.reader.read(&s, false, self.pos, octaves, self.lp);
            if self.fade > 0.0 {
                let (x, y) = self.reader.read(&s, false, self.old, octaves, self.old_lp);
                l += (x - l) * self.fade;
                r += (y - r) * self.fade;
                self.old += step as f64;
                self.fade -= 1.0 / (0.005 * self.sr);
            }
            // A head only hears tape that moves.
            let moving = (step.abs() * 8.0).min(1.0);
            self.level += (moving - self.level) * (1.0 / (0.002 * self.sr)).min(1.0);
            out[0][i] = l * self.level;
            out[1][i] = r * self.level;
            out[2][i] = (self.pos / len) as f32;

            self.pos += step as f64;
            if hand {
                self.pos = self.pos.clamp(0.0, len - 1.0);
            } else {
                self.go_round();
            }
        }
    }
    fn reset(&mut self) {
        self.pos = 0.0;
        self.speed = 0.0;
        self.fade = 0.0;
        self.trig = Edge::default();
        self.clock = 0.0;
        self.level = 0.0;
        (self.lp, self.old_lp) = (None, None);
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let len = self.s.as_ref().map_or(1.0, |s| s.len() as f64);
        let v = [(self.pos / len) as f32, self.speed];
        let n = out.len().min(2);
        out[..n].copy_from_slice(&v[..n]);
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SamplePool;
    use crate::osc::measure::*;
    use crate::testkit::*;
    const SR: f32 = 48_000.0;

    fn tape(ins: &[(&str, &[f32])], n: usize) -> Vec<Vec<f32>> {
        let mut p = SamplePool::default();
        p.insert(
            "s",
            Arc::new(Sample::mono(
                "s",
                44_100.0,
                sine(441.0, 0.5, 44_100.0, 44_100),
            )),
        );
        let cfg = Config {
            sample: Some("s".into()),
            ..Default::default()
        };
        run("tapedeck", make("tapedeck", &cfg, SR, &p).as_mut(), ins, n)
    }

    #[test]
    fn speeds_loops_and_stops() {
        for speed in [1.0f32, 0.5, 2.0, -1.0] {
            let o = tape(&[("speed", &[speed]), ("inertia", &[0.0])], 192_000);
            let c = cents_off(&o[0][10_000..], 441.0 * speed.abs(), SR);
            println!("speed {speed}: {c:.2} cents, step {:.3}", max_step(&o[0]));
            assert!(c.abs() < 0.5);
            assert!(max_step(&o[0]) < 0.035 * speed.abs().max(1.0) + 0.01);
        }
        let speed: Vec<f32> = (0..96_000).map(|i| (i < 48_000) as u8 as f32).collect();
        let o = tape(&[("speed", &speed), ("inertia", &[0.3])], 96_000);
        assert!(rms(&o[0][80_000..]) < 1e-3 && mean(&o[0][80_000..]).abs() < 1e-3);
    }

    fn play(s: Sample, ins: &[(&str, &[f32])], n: usize) -> Vec<Vec<f32>> {
        let mut p = SamplePool::default();
        p.insert("s", Arc::new(s));
        let cfg = Config { sample: Some("s".into()), ..Default::default() };
        run("tapedeck", make("tapedeck", &cfg, SR, &p).as_mut(), ins, n)
    }

    #[test]
    fn a_recording_goes_round_from_its_first_frame_without_a_click() {
        // Ends at the top of the wave, and starts at zero.
        let wave = || Sample::mono("s", SR, sine(480.0, 0.5, SR, 24_026));
        for speed in [1.0f32, -1.0] {
            let step = |fade: f32| {
                let o = play(wave(), &[("speed", &[speed]), ("inertia", &[0.0]), ("loop fade", &[fade])], 100_000);
                // It keeps its length, or it would drift against the song.
                let again = (30_000..50_000).map(|i| (o[0][i] - o[0][i + 24_026]).abs()).fold(0.0, f32::max);
                assert!(again < 1e-3, "{again}");
                max_step(&o[0][5000..])
            };
            let (hard, soft) = (step(0.0), step(0.02));
            println!("speed {speed}: largest step spliced {hard:.3}, crossfaded {soft:.3}");
            assert!(hard > 0.4 && soft < 0.05);
        }
        // A loop that was made to go round isn't touched.
        let mut made = Sample::mono("s", SR, sine(480.0, 0.5, SR, 24_000));
        made.bpm = Some(120.0);
        let o = play(made, &[("inertia", &[0.0]), ("loop fade", &[0.02])], 100_000);
        let off = (5000..60_000).map(|i| (o[0][i] - o[0][i + 100]).abs()).fold(0.0, f32::max);
        assert!(off < 1e-3, "{off}");
    }

    #[test]
    fn moving_the_loop_off_the_head_does_not_click() {
        let wave = || Sample::mono("s", SR, sine(110.0, 0.5, SR, 192_000));
        // The head is at 0.7 of the tape when the end comes to 0.5, at once
        // or the way a knob glides; or the start passes it.
        let glide = |from: f32, to: f32, seconds: f32| -> Vec<f32> {
            let k = |i: usize| (i as f32 - 134_400.0).max(0.0) / (seconds * SR);
            (0..150_000).map(|i| to + (from - to) * (-k(i)).exp()).collect()
        };
        for (port, to) in [("end", 0.5), ("end", 0.3), ("start", 0.8)] {
            for seconds in [1e-6, 0.006] {
                for start in [0.0f32, 0.1] {
                    let still = [start];
                    let way = glide(if port == "end" { 1.0 } else { start }, to, seconds);
                    let ins: [(&str, &[f32]); 4] = [("inertia", &[0.0]), ("start", &still), ("loop fade", &[0.02]), (port, &way)];
                    let o = play(wave(), &ins, 150_000);
                    let step = max_step(&o[0][100_000..]);
                    println!("{port} to {to} in {seconds}, from {start}: step {step:.3}");
                    assert!(step < 0.06, "{port} {to} {seconds} {start}: {step}");
                }
            }
        }
    }

    #[test]
    fn scrubbing_follows_the_hand() {
        let place: Vec<f32> = (0..96_000)
            .map(|i| 0.5 + 0.3 * (i as f32 * 1e-4).sin())
            .collect();
        let o = tape(&[("scrub", &[1.0]), ("place", &place)], 96_000);
        for i in (20_000..96_000).step_by(7000) {
            assert!(
                (o[2][i] - place[i]).abs() < 0.12,
                "{i}: {} vs {}",
                o[2][i],
                place[i]
            );
        }
        println!(
            "scrub: rms {:.2}, step {:.3}",
            rms(&o[0]),
            max_step(&o[0][10_000..])
        );
        assert!(rms(&o[0]) > 0.1 && max_step(&o[0][10_000..]) < 0.1);
        let mut t = vec![0.0; 48_000];
        t[20_017] = 1.0;
        let o = tape(
            &[("trig", &t), ("inertia", &[0.0]), ("start", &[0.25])],
            48_000,
        );
        assert!((o[2][20_100] - 0.25).abs() < 0.01 && max_step(&o[0]) < 0.05);
    }
}
