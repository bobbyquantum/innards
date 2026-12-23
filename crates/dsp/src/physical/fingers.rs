//! The left hand: what happens to a sounding string when the next note is
//! not plucked. A finger comes down (hammer-on), lets go with a little tug
//! (pull-off), runs along the frets, or a steel bar glides over all of them.

use crate::kernel::{Kernel, KernelDef, port};
use crate::osc::util::fin;

pub const DEF: KernelDef = KernelDef {
    kind: "fingers",
    title: "Left hand",
    group: "physical",
    doc: "Turns slide notes into what fingers do. Wire in the voice's note, slide, trigger and velocity. `how`: 0 passes everything on; 1 is fretted: up to two semitones are hammered on or pulled off, more than that runs along the frets; 2 glides over `time` like a bar or a bend. Slid notes are not plucked.",
    inputs: &[
        port("note", 60.0, 0.0, 127.0, "the voice's note"),
        port("slide", 0.0, -48.0, 48.0, "semitones the voice still has to slide"),
        port("trig", 0.0, 0.0, 1.0, "the voice's trigger"),
        port("velocity", 0.8, 0.0, 1.0, "how firmly the finger comes down"),
        port("how", 0.0, 0.0, 2.0, "0 as it comes, 1 frets, 2 bar"),
        port("time", 0.12, 0.01, 1.0, "seconds from note to note along the neck"),
    ],
    outputs: &["note", "pluck", "tap", "speed"],
    telemetry: "semitones still to go",
    make: |c, _| Box::new(Fingers { sr: c.sample_rate, ..Default::default() }),
};

/// Longest way a finger reaches without moving the hand, semitones.
const REACH: f32 = 2.5;

#[derive(Default)]
struct Fingers {
    sr: f32,
    /// Length of the way being travelled and how far along it we are, 0..1.
    way: f32,
    t: f32,
    /// Goal of the last frame.
    goal: f32,
    last_slide: f32,
    /// Where the string is stopped, relative to the goal.
    off: f32,
}

/// Starts gently, arrives gently: hands don't jump.
fn ease(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

impl Kernel for Fingers {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let [note, pluck, tap, speed] = out else { return };
        for i in 0..note.len() {
            let (x, slide, trig) = (fin(inp[0][i], -1000.0, 1000.0), fin(inp[1][i], -1000.0, 1000.0), fin(inp[2][i], -1000.0, 1000.0));
            let how = fin(inp[4][i], 0.0, 2.0).round();
            tap[i] = 0.0;
            speed[i] = 0.0;
            if how == 0.0 {
                (note[i], pluck[i]) = (x, trig);
                (self.t, self.off, self.goal, self.last_slide) = (1.0, 0.0, x + slide, slide);
                continue;
            }
            let goal = x + slide;
            let struck = trig > 0.5;
            // A slide shrinks bit by bit. If it grows, a new one has begun.
            let begins = slide.abs() > self.last_slide.abs() + 0.2 || (slide * self.last_slide < 0.0 && slide.abs() > 0.2);
            self.last_slide = slide;
            if struck && slide == 0.0 {
                self.t = 1.0;
                self.off = 0.0;
            } else if begins || (struck && slide != 0.0) {
                let from = if struck { slide } else { self.off + goal - self.goal };
                self.way = from;
                self.off = from;
                self.t = 0.0;
                if how == 1.0 && from.abs() < REACH {
                    self.t = 1.0;
                    self.off = 0.0;
                    // Letting go tugs less than coming down knocks.
                    tap[i] = fin(inp[3][i], 0.0, 1.0) * if from > 0.0 { 1.0 } else { 0.75 };
                }
            }
            self.goal = goal;
            pluck[i] = if slide == 0.0 { trig } else { 0.0 };
            if self.t < 1.0 {
                let before = self.off;
                self.t = (self.t + 1.0 / (fin(inp[5][i], 0.005, 2.0) * self.sr)).min(1.0);
                let left = self.way * (1.0 - ease(self.t));
                // 1 where the hand is fastest in the middle of an octave.
                speed[i] = (30.0 * (self.t * (1.0 - self.t)).powi(2) / 1.875 * self.way.abs() / 12.0).min(1.0);
                self.off = if how == 1.0 { left.round() } else { left };
                if how == 1.0 && self.off != before {
                    // Every fret on the way speaks a little.
                    tap[i] = 0.3 * fin(inp[3][i], 0.0, 1.0);
                }
            }
            note[i] = goal - self.off;
        }
    }

    fn reset(&mut self) {
        *self = Self { sr: self.sr, t: 1.0, ..Default::default() };
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        out[0] = self.off;
        1
    }
}

#[cfg(test)]
mod tests {
    use crate::osc::measure::max_step;
    use crate::testkit::*;
    use crate::{Config, SamplePool};

    /// Note, pluck, tap and speed of a string on 60 that slides to 60 + `by`
    /// at 0.1 s, the way the voice allocator tells it: over 60 ms.
    fn slide(by: f32, how: f32) -> Vec<Vec<f32>> {
        let n = 24_000;
        let left: Vec<f32> = (0..n).map(|i| if i < 4800 { 0.0 } else { by * (1.0 - (i - 4799) as f32 / 2880.0).max(0.0) }).collect();
        let note: Vec<f32> = left.iter().enumerate().map(|(i, l)| if i < 4800 { 60.0 } else { 60.0 + by - l }).collect();
        let mut trig = vec![0.0; n];
        trig[0] = 1.0;
        let mut k = make("fingers", &Config::default(), 48_000.0, &SamplePool::default());
        run("fingers", k.as_mut(), &[("note", &note), ("slide", &left), ("trig", &trig), ("how", &[how]), ("time", &[0.2])], n)
    }

    #[test]
    fn left_alone_nothing_changes() {
        let out = slide(5.0, 0.0);
        assert_eq!(out[0][4799], 60.0);
        assert!((out[0][4800 + 1440] - 62.5).abs() < 0.01);
        assert_eq!(out[1].iter().sum::<f32>(), 1.0);
        assert_eq!(out[2].iter().sum::<f32>(), 0.0);
    }

    #[test]
    fn a_whole_tone_is_hammered_on() {
        for by in [2.0, -2.0] {
            let out = slide(by, 1.0);
            assert_eq!(out[0][4799], 60.0);
            assert!((out[0][4801] - 60.0 - by).abs() < 1e-3, "{}", out[0][4801]);
            assert_eq!(out[2].iter().filter(|x| **x > 0.0).count(), 1);
        }
    }

    #[test]
    fn a_fourth_runs_along_the_frets() {
        let out = slide(5.0, 1.0);
        assert_eq!(out[2].iter().filter(|x| **x > 0.0).count(), 5);
        assert!(out[0].iter().all(|x| (x - x.round()).abs() < 1e-3), "between two frets");
        assert!((out[0][4800 + 9700] - 65.0).abs() < 1e-3);
    }

    #[test]
    fn a_bar_knows_no_frets() {
        let out = slide(5.0, 2.0);
        assert!((out[0][4800 + 4800] - 62.5).abs() < 0.05, "{}", out[0][9600]);
        assert!(max_step(&out[0]) < 0.003);
        assert!(peak(&out[3]) > 0.2 && out[3][23_000] == 0.0);
    }
}
