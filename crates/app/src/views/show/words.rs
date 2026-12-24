//! The lyrics: the line that is sung, lit up syllable by syllable, and the
//! one after it.

use innards_dsp::singer::Way;
use innards_ui::gfx::text::Face;
use innards_ui::{Painter, TextStyle, Vec2, ease_out_expo, smoothstep, theme, vec2};

use super::score::{Line, Score, Syllable};

/// A line is there this much before its first word, in seconds.
const EARLY: f32 = 0.45;
/// It moves to its place in this time.
const MOVE: f32 = 0.4;
/// And stays after its last word.
const STAY: f32 = 1.1;
/// The next line shows up this much before it is sung.
const COMING: f32 = 4.5;

pub struct Lyrics<'a> {
    pub score: &'a Score,
    pub now: f32,
    /// Middle of the line that is sung.
    pub at: Vec2,
    pub width: f32,
    pub size: f32,
}

fn style(size: f32) -> TextStyle {
    theme::huge().face(Face::Demi).size(size)
}

/// Where the words break if one row is too narrow. Two are enough for
/// everything that is one breath.
fn rows(p: &mut Painter, line: &Line, st: &TextStyle, width: f32) -> Vec<(usize, usize)> {
    let widths: Vec<f32> = line.words.iter().map(|w| w.iter().map(|s| p.text_width(&s.text, st)).sum()).collect();
    let space = p.text_width(" ", st);
    let of = |a: usize, b: usize| widths[a..b].iter().sum::<f32>() + space * (b - a).saturating_sub(1) as f32;
    let n = widths.len();
    if of(0, n) <= width || n < 2 {
        return vec![(0, n)];
    }
    let cut = (1..n).min_by(|a, b| of(0, *a).max(of(*a, n)).total_cmp(&of(0, *b).max(of(*b, n)))).unwrap_or(1);
    vec![(0, cut), (cut, n)]
}

impl Lyrics<'_> {
    pub fn draw(&self, p: &mut Painter) {
        let lines = &self.score.lines;
        // The one that is on, or was last.
        let on = lines.iter().rposition(|l| self.now >= l.start - EARLY);
        for i in on.map_or(0, |i| i.saturating_sub(1))..lines.len() {
            let l = &lines[i];
            let since = self.now - (l.start - EARLY);
            if since < -COMING {
                break;
            }
            let next = lines.get(i + 1).map_or(f32::MAX, |n| n.start - EARLY);
            // Away when the next one comes, or some time after its end.
            let gone = smoothstep(0.0, MOVE, self.now - next.min(l.end + STAY));
            if gone >= 1.0 {
                continue;
            }
            if since < 0.0 {
                // Waits below; only one does.
                if on.is_none_or(|o| i == o + 1) {
                    let seen = smoothstep(COMING, COMING - 0.6, -since);
                    self.line(p, l, 1.0, 0.0, seen);
                }
                break;
            }
            let come = ease_out_expo((since / MOVE).min(1.0));
            self.line(p, l, 1.0 - come, gone, 1.0 - gone);
        }
        let answer = self.score.others.iter().rev().find(|l| self.now >= l.start - EARLY && self.now < l.end + STAY);
        if let Some(l) = answer {
            let seen = smoothstep(0.0, 0.3, self.now - l.start + EARLY) * (1.0 - smoothstep(0.0, 0.4, self.now - l.end - STAY + 0.4));
            let small = Lyrics { at: self.at - vec2(0.0, self.size * 2.05), size: self.size * 0.52, ..*self };
            small.line(p, l, 0.0, 0.0, seen);
        }
    }

    /// `below`: 1 is the place of the next line, 0 that of the one that is
    /// sung. `above`: on its way out.
    fn line(&self, p: &mut Painter, l: &Line, below: f32, above: f32, seen: f32) {
        let hue = self.score.lanes[l.lane].hue;
        let mut size = self.size * (1.0 - 0.42 * below);
        let mut rows = rows(p, l, &style(size), self.width);
        let widest = |p: &mut Painter, rows: &[(usize, usize)], size: f32| rows.iter().map(|r| self.row(p, l, *r, size)).fold(0.0, f32::max);
        let w = widest(p, &rows, size);
        if w > self.width {
            size *= self.width / w;
        }
        if below > 0.5 && rows.len() > 1 {
            // What is to come may be small, but in one row if it can.
            let one = self.row(p, l, (0, l.words.len()), size);
            if one * 0.8 < self.width {
                size *= (self.width / one).min(1.0);
                rows = vec![(0, l.words.len())];
            }
        }
        let st = style(size);
        let high = size * 1.22;
        let y = self.at.y + self.size * (1.42 * below - 0.9 * above);
        for (k, r) in rows.iter().enumerate() {
            let w = self.row(p, l, *r, size);
            let mut x = self.at.x - w * 0.5;
            let base = y + size * 0.35 - high * (rows.len() - 1 - k) as f32;
            for word in &l.words[r.0..r.1] {
                for s in word {
                    x += self.syllable(p, s, x, base, &st, hue, below, seen);
                }
                x += p.text_width(" ", &st);
            }
        }
    }

    fn row(&self, p: &mut Painter, l: &Line, r: (usize, usize), size: f32) -> f32 {
        let st = style(size);
        let words = &l.words[r.0..r.1];
        let letters: f32 = words.iter().flatten().map(|s| p.text_width(&s.text, &st)).sum();
        letters + p.text_width(" ", &st) * words.len().saturating_sub(1) as f32
    }

    #[allow(clippy::too_many_arguments)]
    fn syllable(&self, p: &mut Painter, s: &Syllable, x: f32, base: f32, st: &TextStyle, hue: theme::Hue, below: f32, seen: f32) -> f32 {
        // Up when it is sung, and down again.
        let t = self.now - s.start;
        let lit = if t < 0.0 { smoothstep(-0.06, 0.0, t) } else { 1.0 - smoothstep(0.0, 0.35, self.now - s.end) };
        let sung = t >= 0.0;
        let rest = theme::BONE.alpha(if sung { 0.95 } else { 0.42 - 0.08 * below });
        let whisper = if s.way.has(Way::WHISPER) { 0.7 } else { 1.0 };
        let c = rest.mix(hue.base.mix(hue.bright, 0.35), lit);
        let c = c.alpha(c.a * seen * whisper);
        // Belted words are brighter, high ones go up.
        let glow = lit * if s.way.has(Way::BELT) { 1.5 } else { 0.7 } * whisper;
        let up = st.size * lit * (0.05 + 0.09 * s.up);
        p.with_glow(glow, |p| p.with_snap(false, |p| p.text(x, base - up, &s.text, &st.color(c))))
    }
}
