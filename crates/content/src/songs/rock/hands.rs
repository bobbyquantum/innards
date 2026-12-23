//! How it is played: who is early and who is late, the hand on the bridge,
//! the finger that bends the string, and the drummer.

use innards_dsp::Rng;
use innards_song::{Note, Point, Target, beats};

use super::score::MUTED;
use crate::Composer;
use crate::compose::{Notes, Shape, grid};

/// Around this tempo; it moves a little.
pub const BPM: f64 = 116.0;

/// One player's habits.
pub struct Player {
    /// Milliseconds behind the beat; negative pushes.
    pub late: f64,
    /// Human error, milliseconds and share of velocity.
    pub loose: f64,
    pub uneven: f32,
    pub seed: u64,
}

pub const KICK: Player = Player { late: 0.0, loose: 1.5, uneven: 0.04, seed: 1 };
/// The backbeat sits down a moment later than everybody expects.
pub const SNARE: Player = Player { late: 9.0, loose: 2.5, uneven: 0.07, seed: 2 };
pub const CYMBALS: Player = Player { late: -3.0, loose: 3.0, uneven: 0.09, seed: 3 };
pub const BASS: Player = Player { late: 5.0, loose: 2.5, uneven: 0.06, seed: 4 };
/// Left is on it, right leans back: that is what makes them two.
pub const LEFT: Player = Player { late: -2.0, loose: 4.0, uneven: 0.08, seed: 5 };
pub const RIGHT: Player = Player { late: 8.0, loose: 6.0, uneven: 0.12, seed: 6 };
pub const CLEAN: Player = Player { late: 4.0, loose: 6.0, uneven: 0.12, seed: 7 };
pub const LEAD: Player = Player { late: 11.0, loose: 5.0, uneven: 0.05, seed: 8 };

impl Player {
    /// Notes as this player would play them. Chords stay together.
    pub fn play(&self, mut notes: Notes, take: u64) -> Notes {
        let ms = |t: f64| beats(t * BPM / 60_000.0);
        notes.sort_by_key(|n| (n.start, n.key));
        let mut rng = Rng::new(self.seed * 1000 + take);
        let (mut from, mut off, mut touch) = (i64::MIN, 0, 1.0);
        for n in &mut notes {
            if n.start != from {
                from = n.start;
                off = ms(self.late + rng.bipolar() as f64 * self.loose);
                touch = 1.0 + rng.bipolar() * self.uneven;
            }
            n.start = (n.start + off).max(0);
            n.vel = (n.vel * touch).clamp(0.02, 1.0);
        }
        // A slide needs the note it comes from.
        for i in 1..notes.len() {
            if notes[i].slide {
                notes[i - 1].len = notes[i].start - notes[i - 1].start;
            }
        }
        notes
    }
}

/// All notes of a track in song time.
fn played(s: &mut Composer, track: u64) -> Vec<Note> {
    let mut all: Vec<Note> = Vec::new();
    for c in &s.track(track).clips {
        let Some(notes) = c.notes() else { continue };
        all.extend(c.sounding().into_iter().map(|(on, off, i)| Note { start: on, len: off - on, ..notes[i].clone() }));
    }
    all.sort_by_key(|n| n.start);
    all
}

/// Lays the palm on the bridge for every soft stroke of a rhythm guitar and
/// lifts it for the accents: the mod wheel of `strum` is the hand.
pub fn palm(s: &mut Composer, track: u64, weight: f32) {
    let notes = played(s, track);
    let lane = s.track(track).lane_mut(Target::Wheel);
    let mut down = None;
    for n in notes {
        let muted = n.vel < MUTED + 0.13;
        if down != Some(muted) {
            down = Some(muted);
            // A hand needs a moment to get there.
            let tick = (n.start - beats(0.02)).max(0);
            lane.insert(Point { tick, value: if muted { weight } else { 0.0 }, bend: 0.0, hold: true });
        }
    }
}

/// The left hand of a soloist. Accented notes are bent up into place, and
/// whatever is held long enough starts to shake.
pub fn sing(s: &mut Composer, track: u64, bend: f32) {
    let notes = played(s, track);
    let t = s.track(track);
    for (i, n) in notes.iter().enumerate() {
        if n.vel > 0.93 && n.len > beats(0.45) && !n.slide {
            let up = beats(if n.len > beats(1.0) { 0.24 } else { 0.13 });
            // A whole tone for the long ones, a smear for the others.
            let from = if n.len > beats(1.0) { bend } else { bend * 0.5 };
            let lane = t.lane_mut(Target::Bend);
            lane.insert(Point { tick: (n.start - beats(0.03)).max(0), value: 0.0, bend: 0.0, hold: false });
            lane.insert(Point { tick: n.start, value: -from, bend: -0.25, hold: false });
            lane.insert(Point { tick: n.start + up, value: 0.0, bend: 0.0, hold: false });
        }
        if n.len > beats(1.2) {
            let lane = t.lane_mut(Target::Pressure);
            let end = notes.get(i + 1).map_or(n.end(), |m| m.start.min(n.end()));
            let grow = n.start + n.len * 2 / 5;
            lane.insert(Point { tick: n.start, value: 0.0, bend: 0.0, hold: false });
            lane.insert(Point { tick: grow, value: 0.06, bend: 0.0, hold: false });
            lane.insert(Point { tick: (end - beats(0.1)).max(grow + 1), value: 0.4, bend: 0.0, hold: false });
            lane.insert(Point { tick: end, value: 0.0, bend: 0.0, hold: false });
        }
    }
}

// ---- the drummer -------------------------------------------------------------------

pub const K: u8 = 36;
pub const RIM: u8 = 37;
pub const S: u8 = 38;
pub const FLOOR: u8 = 41;
pub const HAT: u8 = 42;
pub const PEDAL: u8 = 44;
pub const MID: u8 = 45;
pub const OPEN: u8 = 46;
pub const HIGH: u8 = 48;
pub const CRASH: u8 = 49;
pub const RIDE: u8 = 51;
pub const BELL: u8 = 53;
pub const CRASH2: u8 = 57;

/// Rows of sixteenths as in `grid`, plus `f` for a flam and `r` for a drag
/// (two quick soft strokes before the note).
pub fn tab(rows: &[(u8, &str)]) -> Notes {
    let mut out = Notes::new();
    for (key, row) in rows {
        out.extend(grid(&row.replace(['f', 'r'], "X"), *key, 0.25));
        for (i, c) in row.chars().filter(|c| !matches!(c, ' ' | '|')).enumerate() {
            let at = i as f64 * 0.25;
            let grace = |before: f64, vel| Note::new(at - before, 0.05, *key, vel);
            match c {
                'f' if i > 0 => out.push(grace(0.06, 0.4)),
                'r' if i > 0 => out.extend([grace(0.22, 0.3), grace(0.11, 0.38)]),
                _ => {}
            }
        }
    }
    out
}

/// What the three microphone groups get.
pub struct Part {
    pub kick: Notes,
    pub skins: Notes,
    pub metal: Notes,
}

/// Sorts a part onto its tracks.
pub fn split(all: Notes) -> Part {
    let take = |f: fn(u8) -> bool| all.iter().filter(|n| f(n.key)).cloned().collect();
    Part {
        kick: take(|k| k == K),
        skins: take(|k| [RIM, S, FLOOR, MID, HIGH].contains(&k)),
        metal: take(|k| ![K, RIM, S, FLOOR, MID, HIGH].contains(&k)),
    }
}

/// The riff, 14 beats: kick under the accents, ghosts between them.
pub fn riff_beat(last: bool, wash: u8) -> Notes {
    let one = tab(&[
        (K, "X....oX....X..X. X..o..X....X..X. X....oX..o.X..X. X..X..X."),
        (S, "....X..-.-..X..- ....X-.-.-..X-.o ....X..-.-..X..- ....r..."),
        (wash, "X.o.x.o.x.o.x.o. X.o.x.o.x.o.x.o. X.o.x.o.x.o.x.o. X..X..X."),
        (PEDAL, "....o.......o... ....o.......o... ....o.......o... ........"),
    ]);
    if !last {
        return one;
    }
    // The hole: round the toms and back into the next part.
    one.cut(0.0, 12.0)
        .with(tab(&[(K, "X..X...."), (S, "....xX.."), (HIGH, "......x."), (FLOOR, ".......X"), (wash, "X..X....")]).at(12.0))
}

/// Verse: tight hats, a kick that answers the bass.
pub fn road_beat() -> Notes {
    let two = tab(&[
        (K, "X..o......X..o.. X..o...X..X....."),
        (S, "....X..-.-..X.-. ....X..-.-..X--o"),
        (HAT, "x-o-x-o-x-o-x-o- x-o-x-o-x-o-x-.."),
        (OPEN, "................ ..............x."),
    ]);
    two.clone().times(3, 8.0).then(24.0, two.cut(0.0, 4.0)).then(28.0, tab(&[
        (K, "X.....X.X..x..x."),
        (S, "....X..-....XxXX"),
        (HAT, "x-o-x-o-x-......"),
        (OPEN, "..........x....."),
        (FLOOR, "............x.x."),
    ]))
}

/// Under the tune: the kick has its rhythm, the ride goes on over it.
pub fn hook_beat() -> Notes {
    let two = tab(&[
        (K, "X.....X...X...o. X..o..X...X....."),
        (S, "....X..-....X..- ....X..-.-..X-.-"),
        (RIDE, "x.o.x.o.x.o.x.o. x.o.x.o.x.o.x.o."),
        (PEDAL, "....o.......o... ....o.......o..."),
    ]);
    let crashes = tab(&[(CRASH, "X...............")]).times(2, 16.0);
    two.clone().times(3, 8.0).then(24.0, tab(&[
        (K, "X.....X...X...o. X.....X...X.x..."),
        (S, "....X..-....X..- ....X..f....XXXX"),
        (RIDE, "x.o.x.o.x.o.x.o. x.o.x.o.x......."),
        (HIGH, "................ .........xx....."),
        (FLOOR, "................ ...........xx.x."),
    ])).with(crashes)
}

/// The solo: the bell of the ride, more kick, and a last bar in triplets.
pub fn solo_beat() -> Notes {
    let two = tab(&[
        (K, "X....oX....X..X. X..o..X..X....X."),
        (S, "....X..-.-..X..- ....X..-.-r.X-.o"),
        (BELL, "X...X...X...X... X...X...X...X..."),
        (RIDE, "..o...o...o...o. ..o...o...o...o."),
        (PEDAL, "....x.......x... ....x.......x..."),
    ]);
    let last = tab(&[(K, "X.......X......."), (S, "....X..f........"), (CRASH2, "X.......X......."), (BELL, "....x...........")]);
    // Six strokes to the half: the only triplets in the song.
    let fall: Notes = [HIGH, HIGH, MID, MID, FLOOR, FLOOR]
        .iter()
        .enumerate()
        .map(|(i, k)| Note::new(2.0 + i as f64 / 3.0, 0.2, *k, 0.7 + 0.05 * i as f32))
        .collect();
    two.times(3, 8.0).then(24.0, tab(&[(K, "X..o..X....X..X."), (S, "....X..-.-..X..-"), (BELL, "X...X...X...X..."), (RIDE, "..o...o...o...o.")]))
        .then(28.0, last.with(fall))
        .with(tab(&[(CRASH, "X...............")]).times(2, 16.0))
}

/// The heart of the quiet part, twelve bars, coming in slowly.
pub fn quiet_beat() -> Notes {
    let pulse = tab(&[(K, "o.....-........."), (RIM, "........-.......")]);
    let more = tab(&[(K, "x.....o........."), (RIM, "........x.....-."), (HAT, "-...-...-...-..."), (FLOOR, "..............-.")]);
    pulse.times(4, 4.0).at(16.0).with(more.times(4, 4.0).at(32.0))
}

/// Eight bars from a finger on a drum to all arms.
pub fn climb_beat() -> Notes {
    let toms = |row: &str| tab(&[(FLOOR, row)]);
    let mut out = Notes::new();
    for (bar, row) in ["x..ooox..oox.ox.", "x..ooox..oox.ox.", "x.oxooxxooxxoxxx", "x.oxooxxooxxoxxx"].iter().enumerate() {
        out.extend(toms(row).at(bar as f64 * 4.0));
        out.extend(tab(&[(K, "x...x...x...x...")]).vel(0.75).at(bar as f64 * 4.0));
    }
    for bar in 4..7 {
        out.extend(tab(&[(FLOOR, "x.oxooxxooxxoxxx"), (MID, "......x....x..x."), (K, "x.x.x.x.x.x.x.x."), (S, "x..-..x..-.x-.x-")]).at(bar as f64 * 4.0));
    }
    let mut out = out.swell(0.42, 1.0);
    // A roll, one hit, and then nobody dares to move.
    out.extend(grid("oooooooooooooooo", S, 0.125).swell(0.6, 1.5).at(28.0));
    out.extend(tab(&[(K, "X.o.X.o.X......."), (S, "........f......."), (CRASH, "........X.......")]).at(28.0));
    out
}

/// First time round the finale is half as fast as everything around it.
pub fn wide_beat() -> Notes {
    let two = tab(&[
        (K, "X.....X....X..X. X.....X..o.X...."),
        (S, "........X......- ........X....-.o"),
        (CRASH2, "X...x...x...x... X...x...x...x..."),
        (PEDAL, "....o.......o... ....o.......o..."),
    ]);
    let fill = tab(&[
        (K, "X.....X....X..X. X.....X...X.x.x."),
        (S, "........X......- ........f..x...."),
        (CRASH2, "X...x...x...x... X...x...x......."),
        (HIGH, "................ .........xx....."),
        (MID, "................ ............xx.."),
        (FLOOR, "................ ..............XX"),
    ]);
    let crash = tab(&[(CRASH, "X...............")]);
    two.clone().then(8.0, fill.clone()).then(16.0, two.clone()).then(24.0, fill.clone()).then(32.0, two).then(40.0, fill)
        .then(48.0, tab(&[
            (K, "X.....X....X..X. X...X...X...X..."),
            (S, "........X......- xxxxxxxxXXXXXXXX"),
            (CRASH2, "X...x...x...x... X...x...x...x..."),
        ]))
        .with((0..7).flat_map(|i| crash.clone().at(i as f64 * 8.0)).collect())
}

/// Second time: the riff's own beat, bar after bar, and nobody holds back.
pub fn tall_beat() -> Notes {
    let two = tab(&[
        (K, "X....oX....X..X. X..o..X..o.X..X."),
        (S, "....X..-.-..X..- ....X..-.-..X-.o"),
        (CRASH2, "X...x...x...x... X...x...x...x..."),
        (BELL, "..x...x...x...x. ..x...x...x...x."),
    ]);
    let fill = tab(&[
        (K, "X....oX....X..X. X..o..X..o.x.x.x"),
        (S, "....X..-.-..X..- ....X..f.xx....."),
        (CRASH2, "X...x...x...x... X...x...x......."),
        (HIGH, "................ ...........xx..."),
        (FLOOR, "................ .............xXX"),
    ]);
    let crash = tab(&[(CRASH, "X...............")]);
    two.clone().then(8.0, fill.clone()).then(16.0, two.clone()).then(24.0, fill.clone()).then(32.0, two).then(40.0, fill)
        .then(48.0, tab(&[
            (K, "X....oX....X..X. X.X.X.X.X.X.X.X."),
            (S, "....X..-.-..X..- xxxxXxxxXxxxXXXX"),
            (CRASH2, "X...x...x...x... X...x...x...x..."),
            (FLOOR, "................ x.x.x.x.x.x.xxxx"),
        ]))
        .with((0..7).flat_map(|i| crash.clone().at(i as f64 * 8.0)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flams_come_before_the_beat() {
        let n = tab(&[(S, "....f...")]);
        assert_eq!(n.len(), 2);
        assert!(n[1].start < n[0].start && n[1].vel < n[0].vel);
    }

    #[test]
    fn beats_fill_their_sections() {
        for (beat, bars) in [(riff_beat(false, OPEN), 3.5), (road_beat(), 8.0), (hook_beat(), 8.0), (solo_beat(), 8.0), (quiet_beat(), 12.0), (climb_beat(), 8.0), (wide_beat(), 14.0), (tall_beat(), 14.0)] {
            let last = beat.iter().map(|n| n.start).max().unwrap_or(0);
            assert!(last < beats(bars * 4.0) && last > beats(bars * 4.0 - 4.0));
        }
    }

    #[test]
    fn two_takes_are_never_the_same() {
        let n = super::super::score::riff(&[0, 7], &[38], 0, super::super::score::End::Turn);
        let (l, r) = (LEFT.play(n.clone(), 1), RIGHT.play(n, 1));
        let apart: f64 = l.iter().zip(&r).map(|(a, b)| (a.start - b.start).abs() as f64).sum::<f64>() / l.len() as f64;
        assert!(apart > 10.0, "{apart} ticks");
    }
}
