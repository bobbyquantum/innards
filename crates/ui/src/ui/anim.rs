/// A critically damped spring: the way values move in this interface.
///
/// Solved exactly, so the motion is the same at any frame rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
}

impl Spring {
    /// Stiffness that settles in about 120 ms.
    pub const NORMAL: f32 = 42.0;
    /// About 250 ms, for larger movements.
    pub const SLOW: f32 = 20.0;

    pub fn at(x: f32) -> Self {
        Self { x, v: 0.0 }
    }

    /// Move towards `target` for `dt` seconds with stiffness `omega`.
    pub fn step(&mut self, target: f32, omega: f32, dt: f32) {
        let d = self.x - target;
        let j = (self.v + omega * d) * dt;
        let e = (-omega * dt).exp();
        self.x = target + (d + j) * e;
        self.v = (self.v - omega * j) * e;
        let small = 1e-3 * target.abs().max(1.0);
        if (self.x - target).abs() < small && self.v.abs() < small * omega {
            *self = Self::at(target);
        }
    }

    pub fn settled(&self, target: f32) -> bool {
        self.x == target && self.v == 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_of_frame_rate_and_no_overshoot() {
        let run = |steps: usize| {
            let mut s = Spring::at(0.0);
            for _ in 0..steps {
                s.step(100.0, Spring::NORMAL, 0.05 / steps as f32);
                assert!(s.x <= 100.0);
            }
            s.x
        };
        assert!((run(1) - run(50)).abs() < 0.02, "{} {}", run(1), run(50));
        let mut s = Spring::at(0.0);
        s.step(1.0, Spring::NORMAL, 0.12);
        assert!(s.x > 0.94);
        for _ in 0..30 {
            s.step(1.0, Spring::NORMAL, 0.016);
        }
        assert!(s.settled(1.0));
    }
}
