//! The way through a machine that is opened up: where the camera looks at
//! every moment. It only depends on the song and the playhead.

/// A place in the machine, however deep: everything has its position in the
/// units of the outermost wiring, and what lies deep inside is tiny there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The middle of the picture and how much fits across it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub x: f64,
    pub y: f64,
    pub w: f64,
}

/// Something worth a look.
#[derive(Clone, Debug)]
pub struct Stop {
    pub area: Area,
    /// Room around it, 1 is none.
    pub air: f64,
    /// A circuit: every visit shows one, if there are any.
    pub board: bool,
    /// The way there, from the outside in.
    pub names: Vec<String>,
}

/// Looks in a row at one instrument, the first one from afar.
pub const SHOTS: usize = 4;
/// How far the camera creeps in during a shot.
const CREEP: f64 = 0.07;

impl Look {
    /// All of `a`, on a picture `aspect` times as wide as high.
    pub fn at(a: &Area, air: f64, aspect: f64) -> Self {
        Self { x: a.x + a.w * 0.5, y: a.y + a.h * 0.5, w: a.w.max(a.h * aspect).max(1e-6) * air }
    }

    /// The way from one look to another as the eye likes it: out, across and
    /// in again, always equally fast (van Wijk and Nuij, 2003).
    pub fn between(self, to: Look, t: f64) -> Look {
        const RHO: f64 = 1.3;
        if t <= 0.0 {
            return self;
        }
        if t >= 1.0 {
            return to;
        }
        let (dx, dy) = (to.x - self.x, to.y - self.y);
        let u = dx.hypot(dy);
        let (a, b) = (self.w, to.w);
        if u < 1e-6 * a.min(b) {
            return Look { x: self.x + dx * t, y: self.y + dy * t, w: a * (b / a).powf(t) };
        }
        let r2 = RHO * RHO;
        let r = |w: f64, sign: f64| -((b * b - a * a + sign * r2 * r2 * u * u) / (2.0 * w * r2 * u)).asinh();
        let (r0, r1) = (r(a, 1.0), r(b, -1.0));
        let s = r0 + (r1 - r0) * t;
        let gone = a / r2 * (r0.cosh() * s.tanh() - r0.sinh()) / u;
        Look { x: self.x + dx * gone, y: self.y + dy * gone, w: a * r0.cosh() / s.cosh() }
    }
}

/// Which stop is shown in shot `shot` of visit `visit`; the first of every
/// visit is the whole machine.
pub fn pick(stops: &[Stop], visit: usize, shot: usize) -> Option<usize> {
    let (n, k) = (stops.len(), shot % SHOTS);
    if k == 0 || n == 0 {
        return None;
    }
    let round = visit + shot / SHOTS;
    let boards: Vec<usize> = (0..n).filter(|i| stops[*i].board).collect();
    if k == SHOTS - 1 && !boards.is_empty() {
        return Some(boards[round % boards.len()]);
    }
    // From the beginning of the wiring to its end, other places every time.
    let each = SHOTS - 1;
    Some(((k - 1) * n / each.min(n) + round) % n)
}

/// The camera, `into` a shot (0..1) of `long` seconds.
pub fn camera(stops: &[Stop], whole: &Area, aspect: f64, visit: usize, shot: usize, into: f64, long: f64) -> (Look, Option<usize>) {
    let look = |shot: usize, into: f64| {
        let l = match pick(stops, visit, shot) {
            Some(i) => Look::at(&stops[i].area, stops[i].air, aspect),
            None => Look::at(whole, 1.08, aspect),
        };
        Look { w: l.w * (1.0 - CREEP * into), ..l }
    };
    let to = look(shot, into);
    let Some(before) = shot.checked_sub(1) else { return (to, None) };
    let t = (into * long / (long * 0.55).min(2.4)).min(1.0);
    let t = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    (look(before, 1.0).between(to, t), pick(stops, visit, shot))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(x: f64, w: f64, board: bool) -> Stop {
        Stop { area: Area { x, y: 0.0, w, h: w * 0.5 }, air: 1.5, board, names: Vec::new() }
    }

    #[test]
    fn a_flight_begins_and_ends_where_it_should_and_never_jumps() {
        let (a, b) = (Look { x: 0.0, y: 10.0, w: 4000.0 }, Look { x: 1500.0, y: -80.0, w: 3.0 });
        for (a, b) in [(a, b), (b, a), (a, Look { w: 5.0, ..a }), (b, Look { x: b.x + 2000.0, ..b })] {
            let near = |p: Look, q: Look| ((p.x - q.x).hypot(p.y - q.y) / q.w).max((p.w / q.w).ln().abs());
            assert!(near(a.between(b, 1e-9), a) < 1e-3 && near(a.between(b, 1.0 - 1e-9), b) < 1e-3);
            let mut last = a;
            for i in 1..=600 {
                let l = a.between(b, i as f64 / 600.0);
                assert!(l.w > 0.0 && near(l, last) < 0.06, "{l:?} after {last:?}");
                last = l;
            }
        }
    }

    #[test]
    fn a_tour_sees_the_whole_first_and_everything_in_time() {
        let stops: Vec<Stop> = (0..7).map(|i| stop(i as f64 * 100.0, 20.0, i == 4)).collect();
        assert_eq!(pick(&stops, 3, 0), None);
        let mut seen = [false; 7];
        for visit in 0..7 {
            assert_eq!(pick(&stops, visit, 3), Some(4));
            (1..3).filter_map(|s| pick(&stops, visit, s)).for_each(|i| seen[i] = true);
        }
        assert_eq!(seen, [true; 7]);
        // Few places, or none, are no trouble.
        assert!((1..12).all(|s| pick(&stops[..1], s, s).is_none_or(|i| i == 0)));
        assert_eq!(pick(&[], 1, 2), None);
    }

    #[test]
    fn the_camera_goes_on_from_shot_to_shot() {
        let stops: Vec<Stop> = (0..5).map(|i| stop(i as f64 * 300.0, 40.0, false)).collect();
        let whole = Area { x: 0.0, y: 0.0, w: 1500.0, h: 400.0 };
        for shot in 0..9 {
            let (a, _) = camera(&stops, &whole, 2.0, 1, shot, 1.0, 4.0);
            let (b, _) = camera(&stops, &whole, 2.0, 1, shot + 1, 0.0, 4.0);
            assert!((a.x - b.x).abs() < 1e-6 && (a.w - b.w).abs() < 1e-6);
        }
    }
}
