//! A whole song as one small picture made of its real notes and waveforms.
//! Independent of the project, so it can be kept when that is gone.

use std::fmt::Write;

use innards_song::{Content, Project};
use innards_ui::theme;

/// Width and height of the picture in pixels.
pub const W: usize = 720;
pub const H: usize = 232;

/// Height of one track in the picture.
pub fn lane_height(tracks: usize) -> f32 {
    (H as f32 / tracks.max(1) as f32).min(40.0)
}

/// Stands for a `|` in a name.
const BAR: char = '\u{1f}';

/// A clip on its lane; x in thousandths of the song's length.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub lane: u16,
    pub x: (u16, u16),
    /// Notes as (from, to, height 0..255, strength 0..255), x as above but
    /// ten times finer.
    pub notes: Vec<(u16, u16, u8, u8)>,
    /// Peaks 0..255 for audio, evenly spread.
    pub wave: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Miniature {
    /// What the song calls itself; its file may be called otherwise.
    pub name: String,
    pub hues: Vec<f32>,
    pub strips: Vec<Strip>,
    pub seconds: f32,
    pub bpm: f32,
    pub key: String,
    pub devices: u16,
}

impl Miniature {
    pub fn of(p: &Project) -> Self {
        let map = p.tempo_map();
        let end = p.end().max(1);
        let x = |t: i64| t.clamp(0, end) as f64 / end as f64;
        let lanes: Vec<_> = p.tracks.iter().filter(|t| !t.clips.is_empty()).collect();
        let mut m = Self {
            name: p.name.clone(),
            hues: lanes.iter().map(|t| t.hue).collect(),
            seconds: map.seconds(end as f64) as f32,
            bpm: p.tempo.first().map_or(120.0, |t| t.bpm as f32),
            key: p.key.name(),
            devices: p.devices().count() as u16,
            ..Default::default()
        };
        for (lane, t) in lanes.iter().enumerate() {
            let keys = || t.clips.iter().filter_map(|c| c.notes()).flat_map(|n| n.iter()).map(|n| n.key);
            let (lo, hi) = (keys().min().unwrap_or(0), keys().max().unwrap_or(0));
            let span = (hi - lo).max(7) as f32;
            for c in t.clips.iter().filter(|c| !c.muted) {
                let place = (x(c.start) * 1000.0, x(c.end()) * 1000.0);
                let mut s = Strip { lane: lane as u16, x: (place.0 as u16, place.1 as u16), notes: vec![], wave: vec![] };
                match &c.content {
                    Content::Notes(list) => {
                        s.notes = c
                            .sounding()
                            .iter()
                            .map(|(a, b, i)| {
                                let n = &list[*i];
                                let up = ((n.key - lo) as f32 + (span - (hi - lo) as f32) / 2.0) / span;
                                ((x(*a) * 10_000.0) as u16, (x(*b) * 10_000.0) as u16, (up * 255.0) as u8, (n.vel * 255.0) as u8)
                            })
                            .collect();
                    }
                    Content::Audio(a) => {
                        let columns = ((place.1 - place.0) * W as f64 / 1000.0).ceil().max(1.0) as usize;
                        s.wave = p.samples.get(&a.sample).map_or(Vec::new(), |sample| {
                            let from = map.seconds(c.start as f64);
                            let looped = c.loop_len.map(|l| map.seconds((c.start + l) as f64) - from);
                            peaks(sample, columns, |t| {
                                let at = map.seconds(c.start as f64 + t * c.len as f64) - from;
                                let at = looped.filter(|l| *l > 0.0).map_or(at, |l| at % l);
                                a.start + at * a.rate
                            })
                        });
                    }
                }
                m.strips.push(s);
            }
        }
        m
    }

    /// One line of text for keeping.
    pub fn to_text(&self) -> String {
        // It must not end the field or the line.
        let name: String = self.name.chars().filter(|c| !c.is_control()).map(|c| if c == '|' { BAR } else { c }).collect();
        let mut s = format!("{name}|{}|{}|{}|{}|", self.seconds, self.bpm, self.key, self.devices);
        for h in &self.hues {
            let _ = write!(s, "{h} ");
        }
        for t in &self.strips {
            let _ = write!(s, "|{} {} {} ", t.lane, t.x.0, t.x.1);
            for (a, b, y, v) in &t.notes {
                let _ = write!(s, "{a} {b} {y} {v} ");
            }
            s.push('/');
            for w in &t.wave {
                let _ = write!(s, "{w} ");
            }
        }
        s
    }

    pub fn from_text(s: &str) -> Option<Self> {
        fn all<T: std::str::FromStr>(s: &str) -> Option<Vec<T>> {
            s.split_whitespace().map(|v| v.parse().ok()).collect()
        }
        let mut f = s.split('|');
        let mut m = Self {
            name: f.next()?.replace(BAR, "|"),
            seconds: f.next()?.parse().ok()?,
            bpm: f.next()?.parse().ok()?,
            key: f.next()?.into(),
            devices: f.next()?.parse().ok()?,
            hues: all(f.next()?)?,
            strips: Vec::new(),
        };
        for part in f {
            let (notes, wave) = part.split_once('/')?;
            let v: Vec<u16> = all(notes)?;
            let [lane, a, b, rest @ ..] = &v[..] else { return None };
            let notes = rest.chunks_exact(4).map(|n| (n[0], n[1], n[2] as u8, n[3] as u8)).collect();
            m.strips.push(Strip { lane: *lane, x: (*a, *b), notes, wave: all(wave)? });
        }
        Some(m)
    }

    /// Drawn as light: RGBA with straight alpha, `W` × `H`.
    pub fn picture(&self) -> Vec<u8> {
        let mut light = vec![[0.0_f32; 3]; W * H];
        let mut ground = light.clone();
        let lanes = self.hues.len() as f32;
        let lane_h = lane_height(self.hues.len());
        let top = (H as f32 - lane_h * lanes) / 2.0;
        let add = |light: &mut [[f32; 3]], x0: f32, x1: f32, y0: f32, y1: f32, c: innards_ui::Color, k: f32| {
            let (a, b) = (x0.max(0.0) as usize, (x1.ceil() as usize).min(W));
            for y in y0.max(0.0) as usize..(y1.ceil() as usize).min(H) {
                let cover_y = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).clamp(0.0, 1.0);
                for x in a..b {
                    let cover = (x1.min(x as f32 + 1.0) - x0.max(x as f32)).clamp(0.0, 1.0) * cover_y * k;
                    let q = &mut light[y * W + x];
                    for (v, c) in q.iter_mut().zip([c.r, c.g, c.b]) {
                        *v += c * c * cover;
                    }
                }
            }
        };
        for s in &self.strips {
            let hue = theme::hue(self.hues.get(s.lane as usize).copied().unwrap_or(0.0));
            let y = top + s.lane as f32 * lane_h;
            let (x0, x1) = (s.x.0 as f32 / 1000.0 * W as f32, s.x.1 as f32 / 1000.0 * W as f32 - 0.8);
            add(&mut ground, x0, x1, y + 0.8, y + lane_h - 0.8, hue.dim, 0.10);
            add(&mut ground, x0, x0 + 1.2, y + 0.8, y + lane_h - 0.8, hue.base, 0.35);
            let pad = (lane_h * 0.14).min(5.0);
            let room = lane_h - 2.0 * pad;
            let thick = (room / 8.0).clamp(1.3, 3.0);
            for (a, b, up, vel) in &s.notes {
                let ny = y + pad + (room - thick) * (1.0 - *up as f32 / 255.0);
                let (a, b) = (*a as f32 / 10_000.0 * W as f32, *b as f32 / 10_000.0 * W as f32);
                let k = 0.35 + 0.65 * *vel as f32 / 255.0;
                add(&mut light, a, (b - 0.5).max(a + 0.9), ny, ny + thick, hue.base.mix(hue.bright, 0.3), 1.5 * k);
            }
            let mid = y + lane_h / 2.0;
            for (i, w) in s.wave.iter().enumerate() {
                let h = (*w as f32 / 255.0 * room / 2.0).max(0.4);
                let a = x0 + i as f32;
                if a < x1 {
                    add(&mut light, a, a + 1.0, mid - h, mid + h, hue.base, 0.75);
                }
            }
        }
        bloom(&mut light);
        for (q, g) in light.iter_mut().zip(&ground) {
            (0..3).for_each(|i| q[i] += g[i]);
        }
        // Straight alpha: over the dark film this is the same as adding.
        light
            .iter()
            .flat_map(|q| {
                let c = q.map(|v| (1.0 - (-v * 1.5).exp()).sqrt());
                let a = c[0].max(c[1]).max(c[2]).max(1e-4);
                [c[0] / a, c[1] / a, c[2] / a, a].map(|v| (v.min(1.0) * 255.0) as u8)
            })
            .collect()
    }
}

fn peaks(s: &innards_dsp::Sample, columns: usize, at: impl Fn(f64) -> f64) -> Vec<u8> {
    let x = &s.channels[0];
    let frame = |t: f64| (at(t) * s.sample_rate as f64).clamp(0.0, x.len() as f64) as usize;
    let loudest = x.iter().step_by(7).fold(1e-6_f32, |m, v| m.max(v.abs()));
    (0..columns)
        .map(|i| {
            let (a, b) = (frame(i as f64 / columns as f64), frame((i as f64 + 0.98) / columns as f64));
            let part = &x[a.min(b)..b.max(a)];
            let step = (part.len() / 200).max(1);
            let peak = part.iter().step_by(step).fold(0.0_f32, |m, v| m.max(v.abs()));
            (peak / loudest * 255.0) as u8
        })
        .collect()
}

/// A soft glow around everything.
fn bloom(light: &mut [[f32; 3]]) {
    let mut soft = light.to_vec();
    for radius in [3, 7] {
        blur(&mut soft, W, H, 1, W, radius);
        blur(&mut soft, H, W, W, 1, radius);
    }
    for (q, s) in light.iter_mut().zip(&soft) {
        for (v, s) in q.iter_mut().zip(s) {
            *v += s * 0.55;
        }
    }
}

/// Box blur of `lines` lines with `n` points `step` apart.
fn blur(v: &mut [[f32; 3]], n: usize, lines: usize, step: usize, line: usize, radius: usize) {
    let mut copy = vec![[0.0; 3]; n];
    let k = 1.0 / (2 * radius + 1) as f32;
    for l in 0..lines {
        for (i, c) in copy.iter_mut().enumerate() {
            *c = v[l * line + i * step];
        }
        let mut sum = [0.0; 3];
        for c in &copy[..radius.min(n)] {
            (0..3).for_each(|j| sum[j] += c[j]);
        }
        for i in 0..n {
            if i + radius < n {
                (0..3).for_each(|j| sum[j] += copy[i + radius][j]);
            }
            v[l * line + i * step] = sum.map(|s| s.max(0.0) * k);
            if i >= radius {
                (0..3).for_each(|j| sum[j] -= copy[i - radius][j]);
            }
        }
    }
}

/// "3:07"
pub fn duration(seconds: f32) -> String {
    let s = seconds.round().max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_becomes_a_picture_and_text_and_back() {
        let m = Miniature::of(&crate::fixture::song());
        assert_eq!(m.hues.len(), 4);
        assert!(m.strips.iter().any(|s| s.notes.len() > 30) && m.strips.iter().any(|s| s.wave.len() > 500));
        assert_eq!(Miniature::from_text(&m.to_text()).as_ref(), Some(&m));
        assert_eq!(Miniature::from_text("nonsense|"), None);
        let px = m.picture();
        assert_eq!(px.len(), W * H * 4);
        let lit = px.chunks(4).filter(|c| c[3] > 128).count();
        assert!((W * H / 50..W * H * 3 / 4).contains(&lit), "{lit}");
        let empty = Miniature::of(&Project::default());
        assert!(empty.strips.is_empty() && empty.picture().chunks(4).all(|c| c[3] < 8));
    }
}
