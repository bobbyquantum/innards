//! Ways to sing a word, written on it like a singer marks a lyric sheet:
//! `love!` belts it, `(love)` whispers. What a word is stays in
//! [`super::text`]; this is how it is meant.

use super::kernel::{Ctl, inp};

/// Several at once are fine: a whispered word can fall off at its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Way(u16);

impl Way {
    pub const PLAIN: Way = Way(0);
    /// Pressed and loud, chest voice however high it is.
    pub const BELT: Way = Way(1);
    /// Air alone, no voice.
    pub const WHISPER: Way = Way(1 << 1);
    /// Rough, with the false cords swinging along.
    pub const GROWL: Way = Way(1 << 2);
    /// The voice breaks and flips up into the head.
    pub const FLIP: Way = Way(1 << 3);
    /// Wide vibrato at once.
    pub const SHAKE: Way = Way(1 << 4);
    /// Slides into the note from well below.
    pub const SCOOP: Way = Way(1 << 5);
    /// Drops off the end of the note.
    pub const FALL: Way = Way(1 << 6);
    /// Half spoken: the pitch only hints at the note.
    pub const SAY: Way = Way(1 << 7);
    /// What the line is about: the whole of it leads there and away again.
    pub const POINT: Way = Way(1 << 8);

    pub const fn has(self, w: Way) -> bool {
        self.0 & w.0 != 0
    }
    pub const fn with(self, w: Way) -> Way {
        Way(self.0 | w.0)
    }
    pub const fn without(self, w: Way) -> Way {
        Way(self.0 & !w.0)
    }
}

/// How each is written, with a name and what it does. A pair of signs goes
/// around one word or many, a single one stands before or after a word.
pub struct Sign {
    pub way: Way,
    pub before: &'static str,
    pub after: &'static str,
    pub name: &'static str,
    pub doc: &'static str,
}

const fn sign(way: Way, before: &'static str, after: &'static str, name: &'static str, doc: &'static str) -> Sign {
    Sign { way, before, after, name, doc }
}

pub const SIGNS: [Sign; 9] = [
    sign(Way::BELT, "", "!", "Belt it", "Loud and pressed, from the chest."),
    sign(Way::WHISPER, "(", ")", "Whisper", "Air alone, close to the ear."),
    sign(Way::SAY, "\"", "\"", "Half spoken", "The pitch only hints at the note, and sinks."),
    sign(Way::GROWL, "*", "*", "Growl", "Rough, from deep in the throat."),
    sign(Way::FLIP, "^", "", "Flip up", "The voice breaks into a light head voice."),
    sign(Way::SCOOP, "/", "", "Scoop", "Slides up into the note."),
    sign(Way::FALL, "", "\\", "Fall off", "Drops away at the end of the note."),
    sign(Way::SHAKE, "", "~", "Shake", "Wide vibrato from the start."),
    sign(Way::POINT, ">", "", "The line is about this", "The whole line leads up to this word."),
];

/// A lyric without its signs, and what they said.
#[derive(Default, Debug, PartialEq)]
struct Marked {
    core: String,
    own: Way,
    /// Pairs that begin before this word, and that end after it.
    opens: Way,
    closes: Way,
}

fn sign_at(c: char, front: bool) -> Option<&'static Sign> {
    let c = if matches!(c, '“' | '”' | '„') { '"' } else { c };
    SIGNS.iter().find(|s| if front { s.before } else { s.after }.starts_with(c))
}

/// Whether text without letters only goes on with the vowel before.
pub(super) fn is_hold(s: &str) -> bool {
    s.chars().all(|c| matches!(c, '-' | '_' | '+' | '~' | '–' | '—') || c.is_whitespace())
}

fn read(lyric: &str) -> Marked {
    let mut l = lyric.trim();
    let mut m = Marked::default();
    // Held notes are written `-` or `~`; a sign must follow something.
    if l.chars().all(|c| c == '~') {
        m.core = l.into();
        return m;
    }
    while let Some(s) = l.chars().next().and_then(|c| sign_at(c, true)) {
        if s.after.is_empty() { m.own = m.own.with(s.way) } else { m.opens = m.opens.with(s.way) }
        let mut c = l.chars();
        c.next();
        l = c.as_str();
    }
    // `hel!-`: the hyphen says that the word goes on.
    let mut dash = "";
    while let Some(c) = l.chars().next_back() {
        match sign_at(c, false) {
            None if c == '-' && dash.is_empty() && !is_hold(l) => dash = "-",
            Some(s) if s.before.is_empty() => m.own = m.own.with(s.way),
            Some(s) => m.closes = m.closes.with(s.way),
            None if matches!(c, ',' | '.' | ';' | ':' | '?' | '…') => {}
            None => break,
        }
        l = &l[..l.len() - c.len_utf8()];
    }
    m.core = format!("{l}{dash}");
    m
}

/// Which word each note is in; held notes are in the one before.
fn in_words(cores: &[&str]) -> Vec<usize> {
    let (mut word, mut joined) = (Vec::with_capacity(cores.len()), false);
    for c in cores {
        let now = word.last().copied().unwrap_or(0);
        if is_hold(c) {
            word.push(now);
            continue;
        }
        word.push(now + !(joined || c.starts_with('-')) as usize);
        joined = c.ends_with('-');
    }
    word
}

/// Lyrics of a line of notes without their signs, and how to sing each.
pub fn read_all(lyrics: &[&str]) -> (Vec<String>, Vec<Way>) {
    let marked: Vec<Marked> = lyrics.iter().map(|l| read(l)).collect();
    let mut ways = vec![Way::PLAIN; lyrics.len()];
    let holds = |i: usize| marked.get(i + 1).is_some_and(|n| is_hold(&n.core));
    let word = in_words(&marked.iter().map(|m| m.core.as_str()).collect::<Vec<_>>());
    let word_start = |i: usize| (0..=i).find(|&a| word[a] == word[i]).unwrap_or(i);
    let word_end = |i: usize| (i..word.len()).rfind(|&a| word[a] == word[i]).unwrap_or(i);
    let mut put = |from: usize, to: usize, w: Way| ways[from..=to].iter_mut().for_each(|x| *x = x.with(w));
    for (i, m) in marked.iter().enumerate() {
        for s in SIGNS.iter().filter(|s| m.opens.has(s.way)) {
            // As far as it closes; what never does is for one word.
            let close = (i..marked.len()).find(|&j| marked[j].closes.has(s.way) || j > i && marked[j].opens.has(s.way));
            let to = match close {
                Some(j) if marked[j].closes.has(s.way) => j,
                _ => i,
            };
            put(i, word_end(to), s.way);
        }
        for s in SIGNS.iter().filter(|s| m.own.has(s.way)) {
            let last = (i..marked.len()).find(|&j| !holds(j)).unwrap_or(i);
            match s.way {
                Way::BELT | Way::POINT => put(word_start(i), word_end(i), s.way),
                Way::FLIP => put(i, word_end(i), s.way),
                Way::SCOOP => put(i, i, s.way),
                Way::FALL => put(last, last, s.way),
                _ => put(i, last, s.way),
            }
        }
    }
    (marked.into_iter().map(|m| m.core).collect(), ways)
}

/// The lyric without the signs for these ways.
fn plain(lyric: &str, off: Way) -> String {
    let l = lyric.trim();
    let (cores, _) = read_all(&[l]);
    let core = cores[0].strip_suffix('-').filter(|c| !c.is_empty()).unwrap_or(&cores[0]);
    let Some(at) = l.find(core).filter(|_| !core.is_empty()) else { return l.into() };
    let (before, after) = (&l[..at], &l[at + core.len()..]);
    let keep = |t: &str, front: bool| -> String { t.chars().filter(|c| sign_at(*c, front).is_none_or(|s| !off.has(s.way))).collect() };
    format!("{}{core}{}", keep(before, true), keep(after, false))
}

/// Put a sign into a lyric, before the hyphen that goes on.
fn write(lyric: &mut String, sign: &Sign, before: bool, after: bool) {
    if after {
        let goes_on = lyric.ends_with('-') && !is_hold(&read(lyric).core);
        let at = lyric.len() - goes_on as usize;
        lyric.insert_str(at, sign.after);
    }
    if before {
        lyric.insert_str(0, sign.before);
    }
}

/// Whether the picked ones of a line of lyrics are all sung this way; what
/// happens at one end of a word counts for all of it.
pub fn is_marked(lyrics: &[&str], picked: &[usize], way: Way) -> bool {
    let (cores, ways) = read_all(lyrics);
    let word = in_words(&cores.iter().map(String::as_str).collect::<Vec<_>>());
    let point = [Way::SCOOP, Way::FALL].contains(&way);
    let has = |i: usize| ways[i].has(way) || point && (0..word.len()).any(|k| word[k] == word[i] && ways[k].has(way));
    let mut all = picked.iter().filter(|i| **i < ways.len() && !lyrics[**i].trim().is_empty()).peekable();
    all.peek().is_some() && all.all(|i| has(*i))
}

/// Write (`on`) or take away a sign for the picked ones of a line of lyrics,
/// one per note. Signs go where a person would put them: once around words
/// that follow each other, once on a word of many notes.
pub fn mark(lyrics: &[&str], picked: &[usize], sign: &Sign, on: bool) -> Vec<String> {
    let (cores, mut ways) = read_all(lyrics);
    let word = in_words(&cores.iter().map(String::as_str).collect::<Vec<_>>());
    let mut out: Vec<String> = lyrics.iter().map(|l| l.to_string()).collect();
    let empty = |i: usize| lyrics[i].trim().is_empty();
    if !sign.before.is_empty() && !sign.after.is_empty() {
        let n = ways.len();
        for &i in picked.iter().filter(|i| **i < n) {
            ways[i] = if on { ways[i].with(sign.way) } else { ways[i].without(sign.way) };
        }
        out.iter_mut().filter(|l| !l.is_empty()).for_each(|l| *l = plain(l, sign.way));
        let mut from = 0;
        for run in ways.chunk_by(|a, b| a.has(sign.way) == b.has(sign.way)) {
            let to = from + run.len();
            let mut has_text = (from..to).filter(|i| !empty(*i));
            if run[0].has(sign.way)
                && let Some(first) = has_text.next()
            {
                let last = has_text.next_back().unwrap_or(first);
                write(&mut out[last], sign, false, true);
                write(&mut out[first], sign, true, false);
            }
            from = to;
        }
        return out;
    }
    let mut words: Vec<usize> = picked.iter().filter_map(|i| word.get(*i).copied()).collect();
    words.dedup();
    for w in words {
        let here: Vec<usize> = (0..word.len()).filter(|i| word[*i] == w && !empty(*i)).collect();
        for &i in &here {
            out[i] = plain(&out[i], sign.way);
        }
        let mut mine = here.iter().copied().filter(|i| picked.contains(i));
        let at = match sign.way {
            // A shout is for all of the word.
            Way::BELT => here.iter().copied().rfind(|i| !is_hold(&cores[*i])),
            _ if sign.after.is_empty() => mine.next(),
            _ => mine.next_back(),
        };
        if let Some(i) = at.or(here.last().copied()).filter(|_| on) {
            write(&mut out[i], sign, !sign.before.is_empty(), !sign.after.is_empty());
        }
    }
    out
}

/// What the voice can see of the note it is on.
#[derive(Clone, Copy)]
pub(super) struct Spot {
    /// Seconds since the vowel began; `None` before.
    pub vowel: Option<f32>,
    /// Seconds until something else comes, if that is in sight.
    pub left: Option<f32>,
    /// How far the last sound has died away, 0..1.
    pub gone: f32,
}

/// Turns ways into movements: nothing in a throat switches.
#[derive(Clone, Copy, Default)]
pub(super) struct Acting {
    much: [f32; 8],
    /// Cords that have flipped.
    flipped: f32,
    /// The syllable before was in the head, too.
    was_up: bool,
}

/// What to add to the voice at this moment, besides its inputs.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct Act {
    pub bend: f32,
    pub db: f32,
    pub head: f32,
    pub whisper: f32,
}

impl Acting {
    /// A syllable begins. Out of silence there is nothing to move from.
    pub fn begin(&mut self, from: Way, to: Way, fresh: bool) {
        self.was_up = from.has(Way::FLIP) && !fresh;
        if fresh {
            self.much = std::array::from_fn(|i| (to.0 >> i & 1) as f32);
            self.flipped = 0.0;
        }
    }

    pub fn step(&mut self, way: Way, s: Spot, c: &mut Ctl, dt: f32) -> Act {
        if way == Way::PLAIN && self.much == [0.0; 8] && self.flipped == 0.0 {
            return Act::default();
        }
        let k = (dt / 0.03).min(1.0);
        for (i, m) in self.much.iter_mut().enumerate() {
            let to = (way.0 >> i & 1) as f32;
            *m += k * (to - *m);
            if to == 0.0 && *m < 1e-3 {
                *m = 0.0;
            }
        }
        let [belt, whisper, growl, flip, shake, scoop, fall, say] = self.much;
        // Before the vowel everything is as at its start.
        let t = s.vowel.unwrap_or(0.0);
        // The chest holds on for a moment, then lets go all at once.
        let up = way.has(Way::FLIP) && (self.was_up || t > 0.075);
        self.flipped += (dt / 0.009).min(1.0) * (up as u8 as f32 - self.flipped);
        if !up && self.flipped < 1e-3 {
            self.flipped = 0.0;
        }

        let more = |c: &mut Ctl, i: usize, by: f32| c[i] += by;
        more(c, inp::TENSION, 0.42 * belt + 0.2 * growl - 0.3 * whisper - 0.2 * self.flipped);
        more(c, inp::GROWL, 0.05 * belt + 0.7 * growl);
        more(c, inp::AIR, 0.12 * self.flipped + 0.5 * whisper);
        more(c, inp::BRIGHT, 0.15 * belt);
        more(c, inp::VIB, 0.5 * shake);
        c[inp::VIB] *= (1.0 + 0.6 * shake) * (1.0 - 0.9 * whisper) * (1.0 - say);
        c[inp::VIB_DELAY] *= 1.0 - 0.95 * shake;
        c[inp::REGISTER] *= 1.0 - 0.9 * belt;
        c[inp::RING] *= 1.0 - 0.7 * say.max(whisper);
        for (i, most) in [(inp::TENSION, 1.0), (inp::GROWL, 1.3), (inp::AIR, 1.0), (inp::VIB, 2.0)] {
            c[i] = c[i].clamp(0.0, most);
        }

        let into = 1.0 - smooth(t / 0.2);
        // A push from below, as a shout has it.
        let punch = 1.0 - smooth(t / 0.09);
        let end = s.left.map_or(0.0, |l| smooth(1.0 - l / 0.23)).max(if s.gone > 0.0 { 1.0 } else { 0.0 });
        // Speech jumps up on a word and sinks through it.
        let sink = 1.0 - 4.5 * smooth(t / 0.45) - 2.0 * end;
        let crack = if way.has(Way::FLIP) && !self.was_up { flip * (1.0 - self.flipped) } else { 0.0 };
        Act {
            bend: -3.0 * scoop * into - 1.2 * belt * punch - 2.5 * crack - fall * (4.0 * end + 4.0 * s.gone) + say * sink,
            db: 3.0 * belt + 1.5 * growl - 1.5 * self.flipped - 4.0 * fall * end * end,
            head: self.flipped,
            whisper,
        }
    }
}

/// 0 to 1 for x from 0 to 1, flat at both ends.
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ways of each note in short.
    fn ways(l: &[&str]) -> Vec<String> {
        let (core, ways) = read_all(l);
        assert!(core.iter().all(|c| !c.contains(['!', '*', '(', ')', '^', '/', '\\', '"'])), "{core:?}");
        let short = |w: &Way| SIGNS.iter().zip("bwsgfcdvp".chars()).filter(|(s, _)| w.has(s.way)).map(|x| x.1).collect();
        ways.iter().map(short).collect()
    }

    #[test]
    fn signs_are_read_and_taken_off() {
        let (core, _) = read_all(&["(hel-", "lo)", "/love~,", "-~", "*[AA M]*", "a/b", "~", "don't", "hel!-", "hey!?"]);
        assert_eq!(core, ["hel-", "lo", "love", "-", "[AA M]", "a/b", "~", "don't", "hel-", "hey"]);
        assert_eq!(ways(&["love!", "(love)", "\"love\"", "*love*", "^love", "/love", "love\\", "love~", ">love"]), ["b", "w", "s", "g", "f", "c", "d", "v", "p"]);
        assert_eq!(ways(&["love", "", "-", "~", "I", "love,"]), ["", "", "", "", "", ""]);
        assert_eq!(ways(&["*/love!*"]), ["bgc"]);
    }

    #[test]
    fn signs_reach_as_far_as_they_should() {
        // Around many words, or only one if nobody closes.
        assert_eq!(ways(&["a", "(o-", "ver", "and", "-", "o-", "ver)", "a"]), ["", "w", "w", "w", "w", "w", "w", ""]);
        assert_eq!(ways(&["(o-", "ver", "and"]), ["w", "w", ""]);
        assert_eq!(ways(&["“stay", "here”", "now"]), ["s", "s", ""]);
        // A shout is the whole word, a fall its very end.
        assert_eq!(ways(&["oh", "hel-", "lo!", "-", "you"]), ["", "b", "b", "b", ""]);
        assert_eq!(ways(&["ev-", "-", "ery!", "a"]), ["b", "b", "b", ""]);
        assert_eq!(ways(&["/hel-", "lo\\", "-", "-", "you"]), ["c", "", "", "d", ""]);
        assert_eq!(ways(&["to-", "mor-", "row~", "-", "a"]), ["", "", "v", "v", ""]);
        assert_eq!(ways(&["a-", "^way", "-", "a"]), ["", "f", "f", ""]);
        assert_eq!(ways(&["love", "-\\", "you"]), ["", "d", ""]);
    }

    #[test]
    fn signs_are_written_where_a_person_would() {
        let line = ["o-", "ver", "and", "o-", "ver", "-", "a-", "gain,"];
        let of = |w: Way| SIGNS.iter().find(|s| s.way == w).unwrap();
        let put = |l: &[&str], p: &[usize], w: Way, on: bool| mark(l, p, of(w), on).join(" ");
        assert_eq!(put(&line, &[0, 1, 2], Way::WHISPER, true), "(o- ver and) o- ver - a- gain,");
        assert_eq!(put(&line, &[6, 7], Way::BELT, true), "o- ver and o- ver - a- gain,!");
        assert_eq!(put(&line, &[3], Way::BELT, true), "o- ver and o- ver! - a- gain,");
        assert_eq!(put(&line, &[3], Way::SCOOP, true), "o- ver and /o- ver - a- gain,");
        assert_eq!(put(&line, &[3, 4, 5], Way::FALL, true), "o- ver and o- ver -\\ a- gain,");
        assert_eq!(put(&line, &[2, 6], Way::FLIP, true), "o- ver ^and o- ver - ^a- gain,");
        // Taking one word out of three leaves the others.
        let l = ["(o-", "ver", "and", "a-", "gain)"];
        assert_eq!(put(&l, &[2], Way::WHISPER, false), "(o- ver) and (a- gain)");
        assert_eq!(put(&l, &[0, 1, 2, 3, 4], Way::WHISPER, false), "o- ver and a- gain");
        assert_eq!(put(&["*/love!*"], &[0], Way::GROWL, false), "/love!");
        assert_eq!(put(&["*/lo!-*", "ve"], &[0], Way::BELT, false), "*/lo-* ve");
        assert_eq!(put(&["oh", "", ""], &[0, 1, 2], Way::SHAKE, true), "oh~  ");
        // Any order, any number of times: what is read is what was written.
        let mut rng = crate::Rng::new(9);
        let mut l: Vec<String> = line.iter().map(|s| s.to_string()).collect();
        for _ in 0..2000 {
            let sign = &SIGNS[rng.next_u32() as usize % SIGNS.len()];
            let (i, on) = (rng.next_u32() as usize % l.len(), rng.next_u32() & 1 == 1);
            l = mark(&l.iter().map(String::as_str).collect::<Vec<_>>(), &[i], sign, on);
            let refs: Vec<&str> = l.iter().map(String::as_str).collect();
            let core = read_all(&refs).0;
            assert_eq!(core, ["o-", "ver", "and", "o-", "ver", "-", "a-", "gain"], "{l:?}");
            // A pair may close in the middle of a word, and then reaches to its end.
            assert!(is_marked(&refs, &[i], sign.way) || !on, "{i} {l:?}");
            let joins = |i: usize| core[i].len() > 1 && core[i].ends_with('-');
            let text: String = l.iter().enumerate().map(|(i, w)| if joins(i) { w.clone() } else { format!("{w} ") }).collect();
            let again = crate::singer::split_line(&text);
            assert_eq!(again.len(), l.len(), "{l:?} {again:?}");
        }
    }

    #[test]
    fn nothing_is_changed_without_signs() {
        let mut a = Acting::default();
        let mut c: Ctl = [0.5; inp::COUNT];
        let act = a.step(Way::PLAIN, Spot { vowel: Some(0.1), left: Some(0.0), gone: 0.5 }, &mut c, 1e-3);
        assert_eq!((act, c), (Act::default(), [0.5; inp::COUNT]));
        // And afterwards everything comes to rest again.
        a.begin(Way::PLAIN, Way(255), true);
        for _ in 0..2000 {
            a.step(Way::PLAIN, Spot { vowel: Some(1.0), left: None, gone: 0.0 }, &mut [0.5; inp::COUNT], 1e-3);
        }
        assert_eq!((a.much, a.flipped), ([0.0; 8], 0.0));
    }
}
