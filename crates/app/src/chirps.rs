//! How late a microphone is, where nothing says so: play some chirps, listen,
//! and look where they are in what was heard.

use std::f32::consts::TAU;

/// When each begins, in seconds. No two are equally far apart, so only the
/// right delay fits all of them.
const AT: [f32; 6] = [0.05, 0.42, 0.71, 1.17, 1.50, 2.04];
const LONG: f32 = 0.03;
/// Where small speakers and microphones are good and rooms are quiet.
const FROM: f32 = 1500.0;
const TO: f32 = 6000.0;
const LOUD: f32 = 0.35;
/// Longer than any headphones without a cable take.
const MOST: f32 = 0.7;

fn chirp(sr: f32) -> Vec<f32> {
    let n = (LONG * sr) as usize;
    let at = |i: usize| {
        let (t, x) = (i as f32 / sr, i as f32 / n as f32);
        let fade = 0.5 - 0.5 * (TAU * x).cos();
        fade * (TAU * (FROM + (TO - FROM) * 0.5 * x) * t).sin()
    };
    (0..n).map(at).collect()
}

fn starts(sr: f32) -> [usize; 6] {
    AT.map(|t| (t * sr) as usize)
}

/// What to play.
pub fn sound(sr: f32) -> Vec<f32> {
    let one = chirp(sr);
    let mut all = vec![0.0; starts(sr)[5] + one.len()];
    for s in starts(sr) {
        for (o, x) in all[s..].iter_mut().zip(&one) {
            *o = x * LOUD;
        }
    }
    all
}

/// Seconds from playing to hearing, in what was heard from the moment at which
/// [`sound`] began. Nothing if the chirps can't be made out.
pub fn find(heard: &[f32], sr: f32) -> Option<f32> {
    let one = chirp(sr);
    let long = (MOST * sr) as usize;
    let each: Vec<Vec<f32>> = starts(sr)
        .iter()
        .map(|&s| {
            let like = |d: usize| heard.get(s + d..s + d + one.len()).map_or(0.0, |h| h.iter().zip(&one).map(|(a, b)| a * b).sum());
            (0..long).map(like).collect()
        })
        .collect();
    let all: Vec<f32> = (0..long).map(|d| each.iter().map(|e| e[d]).sum::<f32>().abs()).collect();
    let (top, peak) = all.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(d, x)| (d, *x))?;
    let mut sorted = all.clone();
    let (_, usual, _) = sorted.select_nth_unstable_by(long / 2, f32::total_cmp);
    // Most of them have to agree, or it was a door.
    let agree = each.iter().filter(|e| e[top].abs() > 0.4 * peak / each.len() as f32).count();
    if peak <= 0.0 || peak < 10.0 * *usual || agree < 4 {
        return None;
    }
    // Walls may be louder than the straight way, but never sooner.
    let near = top.saturating_sub((0.015 * sr) as usize);
    let first = (near..top).find(|&d| all[d] > 0.5 * peak).unwrap_or(top);
    let end = (first + (0.0005 * sr) as usize).min(long - 1);
    let best = (first..=end).max_by(|&a, &b| all[a].total_cmp(&all[b]))?;
    Some(best as f32 / sr)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Some noise with the power of a loud room, always the same.
    fn noise(n: usize, loud: f32) -> Vec<f32> {
        let mut x = 0x1234_5678u32;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as f32 / u32::MAX as f32 * 2.0 - 1.0
        };
        (0..n).map(|_| next() * loud).collect()
    }

    fn room(sr: f32, late: f32, gain: f32, loud: f32) -> Vec<f32> {
        let s = sound(sr);
        let mut heard = noise(s.len() + (0.8 * sr) as usize, loud);
        for (after, g) in [(0.0, gain), (0.004, gain * 1.2), (0.011, -gain * 0.7)] {
            let d = ((late + after) * sr) as usize;
            heard.iter_mut().skip(d).zip(&s).for_each(|(h, x)| *h += x * g);
        }
        heard
    }

    #[test]
    fn the_delay_is_found_in_noise_and_echoes() {
        for sr in [32_000.0, 44_100.0, 48_000.0] {
            for late in [0.0, 0.0123, 0.047, 0.31, 0.62] {
                for gain in [0.5, -0.05] {
                    let found = find(&room(sr, late, gain, 0.02), sr).unwrap();
                    assert!((found - late).abs() < 0.0005, "{sr} {late} {gain}: {found}");
                }
            }
        }
    }

    #[test]
    fn nothing_is_found_where_nothing_was_heard() {
        let sr = 48_000.0;
        assert_eq!(find(&vec![0.0; 200_000], sr), None);
        assert_eq!(find(&noise(200_000, 0.5), sr), None);
        assert_eq!(find(&[], sr), None);
        let hum: Vec<f32> = (0..200_000).map(|i| (i as f32 * 0.31).sin() * 0.5).collect();
        assert_eq!(find(&hum, sr), None);
        let mut door = noise(200_000, 0.001);
        door[60_000..61_000].copy_from_slice(&noise(1000, 1.0));
        assert_eq!(find(&door, sr), None);
    }
}
