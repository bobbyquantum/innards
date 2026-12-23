//! What everybody plays. E dorian with excursions; four sixteenths to a beat.

use innards_song::beats;

use super::groove::{Chart, ghosts};
use crate::compose::{Notes, Shape, grid, mel};

// ---- the chart ------------------------------------------------------------------

pub const VAMP: Chart = &[("Em9", 16.0)];
pub const THEME: Chart = &[("Em9", 4.0), ("A13", 4.0), ("Cmaj9", 4.0), ("B11", 2.0), ("B7#9", 2.0)];
/// The bass climbs G, G sharp, A, A sharp, B, then jumps the last fence.
pub const CLIMB: Chart =
    &[("Gmaj9", 2.0), ("G#dim7", 2.0), ("Am9", 2.0), ("A#dim7", 2.0), ("Bm7", 4.0), ("Dm9", 2.0), ("G13", 2.0)];
/// Second half: C, C sharp, D, D sharp, and home to E.
pub const CHORUS: Chart = &[
    ("Cmaj9", 4.0),
    ("D11", 4.0),
    ("Bm7", 4.0),
    ("Em9", 4.0),
    ("Cmaj9", 4.0),
    ("C#m7b5", 4.0),
    ("D11", 4.0),
    ("D#dim7", 4.0),
];
/// D sharp diminished is also the way into D flat, as far from E as it gets.
pub const BRIDGE: Chart = &[
    ("Dbmaj9", 4.0),
    ("Bbm9", 4.0),
    ("Ebm9", 4.0),
    ("Ab11", 4.0),
    ("Fm7", 4.0),
    ("Bbm9", 4.0),
    ("Gbmaj9", 4.0),
    ("B11", 2.0),
    ("B7#9", 2.0),
];
/// Over an E that doesn't move, one voice climbs: B, C, C sharp, D, D sharp.
pub const LADDER: Chart = &[("Em", 4.0), ("Cmaj7/E", 4.0), ("Em6", 4.0), ("Em7", 2.0), ("B7/E", 2.0)];

// ---- the lick -------------------------------------------------------------------

/// Everybody in unison. Opens the show and closes it.
pub fn lick() -> Notes {
    mel("e4:.25! . e5! d5 . b4 a#4! a4 . g4 a4 a#4 b4! . d5 d#5 | e5! . . . . . d4 d#4 e4! . . . . . . .").gate(0.8)
}

/// The last time it falls over its own feet and lands on the final chord.
pub fn last_lick() -> Notes {
    mel("e4:.25! . e5! d5 . b4 a#4! a4 . g4 a4 a#4 b4! . d5 d#5 | e5! . . . . . d4 d#4 e4! . . . d5! . d#5! .").gate(0.8)
}

// ---- bass -----------------------------------------------------------------------

/// Four bars on E: thumb on the floor, pops an octave up, room for the snare.
pub fn bass_vamp() -> Notes {
    ghosts(mel(
        "e1:.25! _ . e2! . e1? d2 e2! | . b1 . d2~ _ . e1? e1 |
         e1! _ . e2! . e1? d2 e2! | g2! . f#2~ e2 d2 b1 . . |
         e1! _ . e2! . e1? d2 e2! | . b1 . d2~ _ . e1? e1 |
         g1! _ g#1 a1 . a1? a#1 b1 | . d2! . b1 d2 . d#2 .",
    ))
}

pub fn bass_theme() -> Notes {
    ghosts(mel(
        "e1:.25! _ . e1? . e1 . e2! | . d2 e2! . b1 . d2 e1? |
         a1! _ . a1? . a1 . a2! | . g2 a2! . e2 . a1? b1 |
         c2~! _ _ . c2? c2 . g2! | . c3! . g2 . e2 d2 c2? |
         b1! _ . b1? . f#2 . b2! | . a2! . f#2 d#2 . f#1 f1 |
         e1! _ . e1? . e1 . e2! | . d2 e2! . g2~ _ e2 d2 |
         a1! _ . a1? . a1 . a2! | . g2 a2! . f#2 . e2 c#2 |
         c2! _ . c2? g2! . c2? c2 | . g2! . c3! b2 g2 e2 d2 |
         b1! . b2! . a2 b2! . f#2 | . a2! f#2 e2 d#2 . f#1 f1",
    ))
}

pub fn bass_climb() -> Notes {
    ghosts(mel(
        "g1:.25! _ g2! . g1? g1 g2! . | g#1! _ g#2! . g#1? g#1 g#2! g#1? |
         a1! _ a2! . a1? a1 a2! . | a#1! _ a#2! . a#1? a#1 a#2! a#1? |
         b1! _ b2! . b1? b1 b2! b1? | . d2 . f#2! . a2 f#2 d2 |
         d2! _ d3! . a1 . d2 . | g1! _ . . . . a1 b1",
    ))
}

pub fn bass_chorus() -> Notes {
    ghosts(mel(
        "c2:.25~! _ . c3! . c2 c3! c2? | . g2 c3! . b1 c2 c#2 . |
         d2! _ . d3! . d2 d3! d2? | . a1 d3! . d2 c2 . c2? |
         b1! _ . b2! . b1 b2! b1? | . f#2 b2! . a1 b1 d2 . |
         e2! _ . e3! . e2 d2 b1 | . e1! _ . b1? b1 . b1 |
         c2! _ . c3! . c2 c3! c2? | . g2 c3! . c2? c2 c2 . |
         c#2! _ . c#3! . c#2 c#3! c#2? | . g2 c#3! . c#2? c#2 c#2 . |
         d2! _ . d3! . d2 d3! d2? | . a2 d3! . d2? d2 d2 . |
         d#2! _ . d#3! . d#2 d#3! . | c3! a2 f#2 d#2~ _ d#2? d#2 .",
    ))
}

/// No thumb here: long notes and slides, the dancers get their breath back.
pub fn bass_bridge() -> Notes {
    ghosts(mel(
        "c#2:.25 _ _ _ _ _ . g#1 | c#2 . g#2~ _ _ _ f2 . |
         a#1 _ _ _ _ _ . f2 | a#1 . a#2! . g#2 f2 c#2 . |
         d#2 _ _ _ _ _ . a#1 | d#2 . f#2~ _ _ _ d#2 . |
         g#1 _ _ _ . g#1 . g#2! | . g#1 g#2! . f#2 d#2 c#2 . |
         f1 _ _ _ _ _ . c2 | f1 . f2! . d#2 c2 g#1 . |
         a#1 _ _ _ . a#1 . a#2! | . g#2 f2 . c#2 . a#1 g1 |
         f#1 _ _ _ . f#1 . f#2! | . f2 c#2 . a#1 . f#1 a#1 |
         b1! _ . b1? . f#2 . b2! | b1! _ . . . . . .",
    ))
}

// ---- tunes ----------------------------------------------------------------------

/// The theme: low flute, mostly off the beat, two bars asking, two answering.
pub fn theme() -> Notes {
    mel(".:.25 . b4 d5 e5! _ _ d5? e5 _ g5! _ f#5 _ e5 _ |
         c#5! _ _ _ _ . . . . . b4 d5? c#5 _ e5! _ |
         _ _ . d5? b4 _ . . . . g4 a4 b4 _ d5 _ |
         c#5! _ _ b4? a4 _ f#4 _ _ . . . . . . . |
         . . b4 d5 e5! _ _ d5? e5 _ g5! _ f#5 _ e5 _ |
         c#5! _ _ _ _ . . . . . e5 f#5 g5 _ a5! _ |
         _ _ . b5 a5 _ g5 _ . . e5 g5 f#5! _ e5 _ |
         f#5! _ _ e5? c#5 _ e5 _ d5! . d#5! . . . . .")
}

/// The chorus: one long note, then a stumble down the stairs. Two bars later
/// everybody in the room can sing it.
pub fn chorus() -> Notes {
    mel("g5:1.5! f#5:.5 e5:.75 d5:.25 e5:1 | a5:1.5! g5:.5 e5:.75 g5:.25 e5:1 |
         f#5:1.5! e5:.5 d5:.75 b4:.25 d5:1 | e5:2 .:.5 b4:.5 d5 e5 |
         g5:1.5! f#5:.5 e5:.75 d5:.25 e5:1 | b5:1.5! a5:.5 g5:.75 e5:.25 g5:1 |
         c6:1.5! b5:.5 a5:.75 g5:.25 a5:1 | c6:.75! a5:.25 f#5:.5 a5:.5 c6:.5 .:.5 d#5:.125 e5 f#5 g5 a5 b5 c6 d6")
}

/// The last chorus, sung by people who have had a good evening.
pub fn last_chorus() -> Notes {
    mel("g5:1! b5:.5 f#5:.75 e5:.25 e5:.5 d5:.25 e5:.75 | a5:1! c6:.5 g5:.75 e5:.25 e5:.5 g5:.25 e5:.75 |
         f#5:1! a5:.5 e5:.5 d5:.75 b4:.25 d5:1 | e5:2 .:.5 b4:.5 d5 e5 |
         g5:1! b5:.5 f#5:.75 e5:.25 e5:.5 d5:.25 e5:.75 | b5:1.5! c#6:.5 b5:.75 g5:.25 e5:.5 g5:.5 |
         c6:1! e6:.5 b5:.75 a5:.25 a5:.5 g5:.25 a5:.75 | c6:.75! a5:.25 f#5:.5 a5:.5 c6:.5 .:.5 d#5:.125 e5 f#5 g5 a5 b5 c6 d6")
}

/// Violins over the climb: a step up with every chord, then the pick-up.
pub fn climb_strings() -> Notes {
    mel("b4:2 d5 e5 g5 f#5:3 a5:1 a5:1.75 .:.25 b5:.25! .:.25 b4:.5 d5 e5")
}

/// Under the second chorus and later: what the flute has to say about it, in
/// the gaps of the tune.
pub fn counter() -> Notes {
    mel(".:.25 . b4 d5 e5 _ g5 _ . . . . b4 d5 e5 g5 |
         . . c5 d5 e5 _ g5 _ . . . . c5 e5 g5 a5 |
         . . a4 b4 d5 _ f#5 _ . . . . f#5 e5 d5 b4 |
         g5 _ f#5 e5 d5 e5 b4 _ . . . . . . . . |
         . . b4 d5 e5 _ g5 _ . . . . b4 d5 e5 g5 |
         . . c#5 e5 g5 _ b5 _ . . . . e5 g5 b5 c#6 |
         . . d5 e5 g5 _ c6 _ . . . . a5 c6 d6 e6 |
         c6 _ a5 _ f#5 _ d#5 _ . . . . . . . .")
}

/// Violins answering the second theme from above.
pub fn theme_answer() -> Notes {
    mel("b5:3.5 .:.5 | c#6:1! .:.5 e6:.25! d6 c#6 .:.25 b5 a5 f#5 g5 a5 b5 |
         b5:3.5 .:.5 | a5:1 f#5:.5 .:.5 c#5:.125 d#5 e5 f#5 g5 a5 b5 c#6 d6:.5! d#6:.5! |
         e6:3.5 .:.5 | g6:1! .:.5 e6:.25! d6 c#6 .:.25 b5 a5 f#5 g5 a5 b5 |
         b5:3 .:1 | e6:1 c#6:.5 .:.5 d6:.5! d#6! .:.5 b5:.25 d6")
}

pub fn bridge_strings() -> Notes {
    mel("g#4:1 c5 f5:1.5 d#5:.5 | c#5:3 .:.5 c5:.5 | a#4:1 c#5 f#5:1.5 f5:.5 | d#5:2.5 .:.5 c#5:.5 d#5 |
         g#5:1.5 f5:.5 d#5 c5 d#5 f5 | c#5:2 f5:1 g#5 | a#5:1.5 g#5:.5 f5 c#5 f5 g#5 | a5:1.5 f#5:.5 a5:.5! .:1.5")
}

/// Out of the breakdown one voice climbs by semitones.
pub fn ladder_strings() -> Notes {
    mel("b4:4 c5 c#5 d5:2 d#5:1 b4:.125 c#5 d#5 e5 f#5 g5 a5 b5")
}

pub fn solo() -> Notes {
    mel(".:.25 . b4 d5 e5~! _ _ g5 _ e5 d5 b4 d5 _ _ . |
         . . c#5 e5 g5! _ f#5 e5 c#5 _ b4 a4 b4~ c#5~ e5! _ |
         _ _ . g5 . g5 a5~ b5! _ _ a5 g5 e5 _ d5 b4 |
         c#5 _ e5 _ f#5! _ a5 _ a#5~! a5~ f#5 d#5 b4 _ d5 d#5~ |
         b5! _ _ _ a5 g5 f#5 d5 f5! _ d5 b4 g#4 b4 d5 f5 |
         e5! _ _ c5 e5 g5 b5 _ a#5! _ g5 e5 c#5 e5 g5 a#5~ |
         b5! _ _ _ _ . b5 d6~ _ b5 a5 f#5 a5 b5~ _ d6~ |
         e6! _ _ d6 c6 a5 f5 a5 b5~! _ _ _ . . . .")
}

/// The clavi's half of the conversation with the bass.
pub fn clavi_answers() -> Notes {
    mel(".:.25 . . . (g3 d4)! . (g3 d4)? . e4! . d4 . b3 d4 . . |
         . . . . (g3 d4)! . . (g3 d4)? . . a3 a#3 b3! . (a3 c#4)! . |
         . . . . (g3 d4)! . (g3 d4)? . e4! . g4 . e4 d4 . b3? |
         . . (c#4 g4)! . . (c4 f#4)? . (b3 f4)! . . b3 d4 . . (a3 d#4)! .")
    .gate(0.75)
}

/// Single notes under the palm: a second guitar that is really a drum.
pub fn ticker() -> Notes {
    mel("b4:.25! . . b4 . e5! . b4 . . f#5! . e5 . b4 . |
         b4! . . b4 . e5! . b4 . . g5! . f#5 . e5 .")
    .gate(0.7)
}

/// A slide down the neck in sixteenths of ever less conviction.
pub fn tumble(from: &str) -> Notes {
    let top = mel(&format!("{from}:.375!"));
    let key = top[0].key;
    let mut out = top;
    for (i, down) in [2, 4, 7, 10, 14].iter().enumerate() {
        let mut n = out[0].clone();
        (n.start, n.len, n.key, n.slide) = (beats(0.375 + 0.125 * i as f64), beats(0.125), key - down, true);
        out.push(n);
    }
    out
}

// ---- drums ----------------------------------------------------------------------

/// Patterns for several drums, laid over each other.
pub fn tab(rows: &[(u8, &str)]) -> Notes {
    rows.iter().flat_map(|(key, row)| grid(row, *key, 0.25)).collect()
}

const KICK: u8 = 36;
const RIM: u8 = 37;
const SNARE: u8 = 38;
const CLOSED: u8 = 42;
const PEDAL: u8 = 44;
const OPEN: u8 = 46;
pub const CRASH: u8 = 49;

pub struct Kit {
    pub kick: Notes,
    pub snare: Notes,
    pub hats: Notes,
}

/// How a section ends.
#[derive(Clone, Copy, PartialEq)]
pub enum Fill {
    None,
    /// A beat on the snare.
    Small,
    /// Two beats round the toms.
    Round,
    /// Everyone stops on beat three, the drummer has the rest.
    Stop,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Beat {
    /// Four on the floor, open hats between, ghosts around the backbeat.
    Pocket,
    /// The same with the ride on top and a kick that skips.
    Chorus,
    /// Off the dance floor: the kick follows the bass, the stick is on the rim.
    Away,
}

pub fn drums(bars: usize, beat: Beat, end: Fill) -> Kit {
    let [kicks, snares, closed, open] = match beat {
        Beat::Pocket => [
            ["X...X...X...X...", "X...X...X...X..o", "X...X...X...X...", "X...X...X..oX.o."],
            ["....X..-.-..X...", "....X..-.-..X..-", "....X....-.-X...", "....X..-.-..X-.o"],
            ["x-.-x-.-x-.-x-.-", "x-.-x-.-x-.-x-.o", "x-.-x-.-x-.-x-.-", "x-.-x-.-x-o-x.o-"],
            ["..x...x...x...x.", "..x...x...x...x.", "..x...x...x...x.", "..x...x.......X."],
        ],
        Beat::Chorus => [
            ["X...X...X...X...", "X...X..oX...X...", "X...X...X...X.o.", "X..oX...X..oX..."],
            ["....X..-.-..X..-", "....X....-..X-..", "....X..-.-..X..-", "....X..-.--.X..o"],
            ["x...x...x...x...", "x...x...x...x..-", "x...x...x...x...", "x...x...x.o-x..."],
            ["..x...x...x...x.", "..x...x...x...X.", "..x...x...x...x.", "..x...x.......X."],
        ],
        Beat::Away => [
            ["X......oX.......", "X......oX.....o.", "X......oX.......", "X.....o.X..o...."],
            ["....x.......x...", "....x.......x..-", "....x.......x...", "....x..-.-..x..."],
            ["................", "................", "................", "............x.xx"],
            ["................", "................", "................", "................"],
        ],
    };
    let ride = beat != Beat::Pocket;
    let mut kit = Kit { kick: Vec::new(), snare: Vec::new(), hats: Vec::new() };
    for b in 0..bars {
        let at = b as f64 * 4.0;
        let last = b + 1 == bars;
        // A small remark in the middle of long sections.
        let fill = match (last, end) {
            (true, f) => f,
            (false, _) if bars > 4 && b % 4 == 3 => Fill::Small,
            _ => Fill::None,
        };
        let (upto, toms): (f64, Notes) = match fill {
            Fill::None => (4.0, Vec::new()),
            Fill::Small => (3.0, tab(&[(SNARE, "............X-xx"), (48, "..............x.")])),
            Fill::Round => (2.0, tab(&[(SNARE, "........X-x....."), (48, "...........xx..."), (45, ".............x.."), (41, "..............XX")])),
            Fill::Stop => (2.0, tab(&[(SNARE, "........X....-xX"), (45, "............x..."), (KICK, "........X.......")])),
        };
        let keep = |n: Notes| n.cut(0.0, upto).at(at);
        let i = b % 4;
        kit.kick.extend(tab(&[(KICK, kicks[i])]).cut(0.0, if fill == Fill::Stop { 2.0 } else { 4.0 }).at(at));
        kit.snare.extend(keep(tab(&[(if beat == Beat::Away { RIM } else { SNARE }, snares[i])])));
        kit.snare.extend(toms.into_iter().filter(|n| n.key != KICK).collect::<Notes>().at(at));
        if fill == Fill::Stop {
            kit.kick.extend(tab(&[(KICK, "........X.......")]).at(at));
        }
        kit.hats.extend(keep(tab(&[(CLOSED, closed[i]), (OPEN, open[i])])));
        if ride {
            kit.hats.extend(keep(tab(&[(51, "x...o...x...o..."), (53, "..o...o...o...o.")])).vel(0.7));
        }
        if upto < 4.0 {
            kit.hats.extend(tab(&[(PEDAL, "............x...")]).at(at));
        }
    }
    kit
}

/// The band hits the lick together.
pub fn lick_drums(last: bool) -> Kit {
    let mut kick = tab(&[(KICK, "X.....X.....X...")]);
    kick.extend(tab(&[(KICK, "X.......X...")]).at(4.0));
    let mut snare = tab(&[(SNARE, "..X..x....--..xx")]);
    snare.extend(tab(&[(SNARE, "......xx")]).at(4.0));
    if last {
        snare.extend(tab(&[(SNARE, "............X.X.")]).at(4.0));
        kick.extend(tab(&[(KICK, "............X.X.")]).at(4.0));
    } else {
        snare.extend(tab(&[(SNARE, "..........X-x..."), (48, ".............xx."), (41, "...............X")]).at(4.0));
    }
    let hats = tab(&[(CLOSED, "x-x-x-x-x-x-x-x-")]).with(tab(&[(CRASH, "X.......X..."), (PEDAL, "....x.....")]).at(4.0));
    Kit { kick, snare, hats }
}

/// Congas, and whoever holds the tambourine and the cowbell.
pub fn hands(bars: usize, bell: bool, tambourine: bool) -> Notes {
    let mut out = Vec::new();
    for b in 0..bars {
        let bar = if b % 2 == 0 {
            tab(&[(62, "-.--X.-.-.--X.-."), (63, "..............xo"), (64, "......xo........")])
        } else {
            tab(&[(62, "-.--X.-.-.-.X.-."), (63, "...x......xo...x"), (64, "......xo......x.")])
        };
        out.extend(bar.at(b as f64 * 4.0));
        if bell {
            out.extend(tab(&[(56, "x...o...x...o.o.")]).at(b as f64 * 4.0));
        }
        if tambourine {
            out.extend(tab(&[(54, "-.x--.x--.x--.xo")]).at(b as f64 * 4.0));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::groove::length;
    use super::*;
    use crate::compose::chord;

    /// Long notes must not rub a semitone above a chord tone, and every part
    /// must be as long as its chart.
    #[test]
    fn tunes_fit_the_chart() {
        let twice = |n: Notes| n.times(2, 16.0);
        let parts: Vec<(&str, Chart, usize, Notes)> = vec![
            ("theme", THEME, 2, theme()),
            ("answer", THEME, 2, theme_answer()),
            ("ticker", THEME, 2, twice(ticker().times(2, 8.0))),
            ("chorus", CHORUS, 1, chorus()),
            ("last chorus", CHORUS, 1, last_chorus()),
            ("counter", CHORUS, 1, counter()),
            ("climb", CLIMB, 1, climb_strings()),
            ("bridge", BRIDGE, 1, bridge_strings()),
            ("ladder", LADDER, 1, ladder_strings()),
            ("bass theme", THEME, 2, bass_theme()),
            ("bass climb", CLIMB, 1, bass_climb()),
            ("bass chorus", CHORUS, 1, bass_chorus()),
            ("bass bridge", BRIDGE, 1, bass_bridge()),
        ];
        let mut rubs = Vec::new();
        for (name, chart, times, notes) in parts {
            let period = length(chart);
            let end = notes.iter().map(|n| n.end()).max().unwrap_or(0);
            assert!(end <= beats(period * times as f64), "{name} is too long: {}", end as f64 / 960.0);
            for n in notes.iter().filter(|n| n.len >= beats(0.45)) {
                let mut at = 0.0;
                let here = (n.start as f64 / 960.0) % period;
                let sym = chart.iter().find(|c| (at..{ at += c.1; at }).contains(&here)).expect("in the chart").0;
                let pcs = chord(sym).1;
                let pc = n.key % 12;
                if !pcs.contains(&pc) && pcs.contains(&((pc + 11) % 12)) {
                    rubs.push(format!("{name}: {} over {sym} at beat {here}", innards_song::note_name(n.key)));
                }
            }
        }
        assert!(rubs.is_empty(), "{rubs:#?}");
    }

    #[test]
    fn the_bass_stays_on_its_strings() {
        for line in [bass_vamp(), bass_theme(), bass_climb(), bass_chorus(), bass_bridge(), lick().up(-24)] {
            assert!(line.iter().all(|n| (28..=55).contains(&n.key)));
        }
    }
}
