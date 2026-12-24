//! Who is on stage: every voice of the song is a head. Whoever sings the
//! words stands in the middle, the others at the sides, looking inwards.

use std::collections::HashMap;

use innards_ui::theme;
use innards_ui::{Align, Paint, Rect, Ui, rect, smoothstep, vec2};

use super::score::{Lane, Score};
use crate::desk::Desk;
use crate::parts::head::{self, Face, Pose};

/// Somebody comes this much before their first note, and leaves after the
/// last one, in seconds.
const EARLY: f32 = 0.9;
const LATE: f32 = 1.4;
/// Heads at the sides; more than that would be ants.
const SIDES: usize = 10;

#[derive(Default)]
struct Person {
    pose: Pose,
    at: Option<Rect>,
    seen: f32,
    lids: f32,
    brow: f32,
}

#[derive(Default)]
pub struct Cast {
    people: HashMap<u64, Person>,
}

/// Where heads may be.
pub struct Room {
    pub middle: Rect,
    /// Left and right; or, on a phone, one row that both share.
    pub sides: [Rect; 2],
    pub row: bool,
}

/// Who stands in the middle now.
pub fn front(score: &Score, now: f32) -> Option<usize> {
    let here = |i: &&usize| score.lanes[**i].is_busy(now, EARLY, LATE);
    let talks = |i: &&usize| score.lines.iter().chain(&score.others).any(|l| l.lane == **i && now > l.start - EARLY && now < l.end + LATE);
    let words = score.cast.iter().filter(here).find(talks);
    words.or_else(|| score.cast.iter().find(here)).copied()
}

/// The place of the `k`-th of `n` in a side, where `most` have room.
fn seat(r: Rect, k: usize, n: usize, most: usize) -> Rect {
    let (mut best, mut size) = ((1, most.max(1)), 0.0);
    for cols in 1..=most.max(1) {
        let rows = most.max(1).div_ceil(cols);
        let s = (r.w / cols as f32).min(r.h / rows as f32);
        if s > size {
            (best, size) = ((cols, rows), s);
        }
    }
    let size = size.min(r.w.max(r.h) * 0.62);
    let cols = best.0;
    let rows = n.max(1).div_ceil(cols);
    let (c, q) = (k % cols, k / cols);
    // The last row is centred.
    let here = if q + 1 == rows { n - q * cols } else { cols };
    let x = r.center().x + (c as f32 - (here as f32 - 1.0) * 0.5) * size;
    let y = r.center().y + (q as f32 - (rows as f32 - 1.0) * 0.5) * size;
    Rect::from_center(vec2(x, y), size, size)
}

impl Cast {
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, score: &Score, now: f32, room: &Room, level: impl Fn(u64) -> f32) {
        let front = front(score, now);
        let playing = desk.playing();
        // Everybody keeps a side, so that nobody walks through the others.
        let seated = |side: Option<usize>| -> Vec<usize> {
            let all = score.cast.iter().copied().enumerate().take(SIDES + 1);
            let mine = all.filter(|(k, i)| side.is_none_or(|s| k % 2 != s) && Some(*i) != front);
            mine.map(|(_, i)| i).filter(|i| score.lanes[*i].is_busy(now, EARLY, LATE)).collect()
        };
        let sides = if room.row { [seated(None), Vec::new()] } else { [seated(Some(0)), seated(Some(1))] };
        let dt = ui.dt();
        let time = ui.time() as f32;
        // Those in the middle last, in front of the others.
        let mut order: Vec<usize> = score.cast.iter().copied().take(SIDES + 1).filter(|i| Some(*i) != front).collect();
        order.extend(front);
        for i in order {
            let lane = &score.lanes[i];
            let Some(mouth) = lane.mouth else { continue };
            let middle = Some(i) == front;
            let here = middle || lane.is_busy(now, EARLY, LATE);
            let place = (0..2).find_map(|s| Some((s, sides[s].iter().position(|o| *o == i)?)));
            let to = match place {
                _ if middle => Some(room.middle),
                Some((s, k)) => Some(seat(room.sides[s], k, sides[s].len(), sides[0].len().max(sides[1].len()))),
                // On the way out.
                None => None,
            };
            let who = self.people.entry(lane.track).or_default();
            if who.seen < 0.02 && !here {
                who.at = None;
                continue;
            }
            // Whoever comes is there; whoever is there walks.
            let near = 1.0 - (-7.0 * dt).exp();
            let Some(at) = who.at.map(|a| to.map_or(a, |to| a.lerp(to, near))).or(to) else { continue };
            who.at = Some(at);
            who.seen += (if here { 1.0 } else { 0.0 } - who.seen) * (1.0 - (-6.0 * dt).exp());

            let mut out = [0.0; 16];
            let n = lane.device.map_or(0, |d| desk.watch(d, mouth.chip, &mut out));
            let told = if mouth.open { Pose::read(&out[..n]).filter(|p| p.level > 0.01) } else { Pose::sung(&out[..n]) };
            let loud = level(lane.track);
            let mut to = told.filter(|_| playing || loud > 0.01).unwrap_or(Pose { jaw: 0.08, ..Pose::default() });
            to.level = to.level.min(1.0) * loud.min(1.0).sqrt();
            who.pose.follow(to, 1.0 - (-28.0 * dt).exp());
            let (lids, brow) = look(lane, now);
            who.lids += (lids - who.lids) * (1.0 - (-16.0 * dt).exp());
            who.brow += (brow - who.brow) * (1.0 - (-9.0 * dt).exp());

            let face = Face { turned: !middle && at.center().x > room.middle.center().x + 1.0, lids: who.lids, brow: who.brow };
            let (pose, seen) = (who.pose, who.seen);
            ui.opacity(seen, |ui| {
                let shine = lane.hue.base.alpha(0.05 + 0.13 * pose.level);
                let glow = at.w * 0.62;
                ui.p.circle(at.center(), glow, Paint::radial(shine, lane.hue.base.alpha(0.0), glow));
                head::draw_face(&mut ui.p, at, &pose, &face, lane.hue, time);
                if !middle && at.w > 66.0 {
                    let label = rect(at.x, at.bottom() - 2.0, at.w, 13.0);
                    let st = theme::engraved().color(lane.hue.base.alpha(0.55 + 0.45 * pose.level));
                    if ui.p.text_width(&lane.name, &st) <= at.w + 8.0 {
                        ui.p.text_in(label.inset_xy(-6.0, 0.0), Align::Center, &lane.name, &st);
                    }
                }
            });
        }
    }
}

/// What the eye does: it closes on long notes, blinks before a phrase, and
/// the brow goes up with the pitch.
fn look(lane: &Lane, now: f32) -> (f32, f32) {
    let begins = lane.busy.iter().map(|b| now - b.0 + 0.45).any(|t| (0.0..0.14).contains(&t));
    match lane.now(now) {
        Some(h) if !lane.drums => {
            let long = h.end - h.start;
            let into = now - h.start;
            let shut = if long > 0.9 { smoothstep(0.25, 0.5, into) * (1.0 - smoothstep(long - 0.2, long, into)) } else { 0.0 };
            (0.85 - 0.85 * shut, h.up * 1.6 - 0.4)
        }
        Some(_) => (1.0, 0.8),
        None if begins => (0.0, 0.2),
        None => (0.8, 0.0),
    }
}
