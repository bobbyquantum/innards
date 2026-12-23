//! What can be found out about a sample by listening to it: its note and
//! its tempo.

use innards_dsp::{Sample, measure, pitch};
use innards_song::note_name;

/// Seconds of a sample that are enough to tell its note.
const LISTEN: f32 = 12.0;

pub fn mono(s: &Sample) -> Vec<f32> {
    s.left().iter().zip(s.right()).map(|(l, r)| 0.5 * (l + r)).collect()
}

/// The note a sample has for most of its length, as a fractional key.
pub fn root(s: &Sample) -> Option<f32> {
    let x = mono(s);
    let n = x.len().min((LISTEN * s.sample_rate) as usize);
    let sure = |p: &pitch::PitchPoint| p.voiced && p.confidence > 0.5;
    let mut heard: Vec<(f32, f32)> =
        pitch::track_pitch(&x[..n], s.sample_rate).iter().filter(|p| sure(p)).map(|p| (p.note, p.level * p.confidence)).collect();
    if heard.len() < 8 {
        return None;
    }
    heard.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = heard.iter().map(|h| h.1).sum::<f32>() / 2.0;
    let mut sum = 0.0;
    let at = heard.iter().position(|h| {
        sum += h.1;
        sum >= half
    });
    at.map(|i| heard[i].0)
}

/// "A2", or "A2 +14" with cents if it is off.
pub fn root_name(note: f32) -> String {
    let key = note.round().clamp(0.0, 127.0);
    let cents = ((note - key) * 100.0).round() as i32;
    let name = note_name(key as u8);
    if cents == 0 { name } else { format!("{name} {cents:+}") }
}

/// Beats per minute of a loop, if its hits keep a beat. Loops nearly always
/// last a whole number of beats, so those tempos are tried first.
pub fn tempo(s: &Sample) -> Option<f32> {
    let hits = measure::onsets(s.left(), s.right(), s.sample_rate);
    if hits.len() < 3 {
        return None;
    }
    let length = s.seconds();
    let whole = [2, 4, 6, 8, 12, 16, 24, 32, 48, 64].map(|beats| beats as f32 * 60.0 / length);
    let best = |bpms: &mut dyn Iterator<Item = f32>| {
        let fitting = bpms.filter(|b| (62.0..190.0).contains(b)).map(|b| (b, steadiness(&hits, b)));
        fitting.max_by(|a, b| a.1.total_cmp(&b.1))
    };
    if let Some((bpm, fit)) = best(&mut whole.into_iter())
        && fit > 0.55
    {
        return Some(tidy(bpm));
    }
    let any = best(&mut (0..1100).map(|i| 70.0 + i as f32 * 0.1));
    any.filter(|(_, fit)| *fit > 0.6).map(|(bpm, _)| tidy(bpm))
}

/// Recorded loops were made at whole tempos more often than not.
fn tidy(bpm: f32) -> f32 {
    if (bpm - bpm.round()).abs() < 0.06 { bpm.round() } else { bpm }
}

/// How well hits sit on the sixteenths of a tempo, 0 to 1, counting beats
/// more, and usual tempos a little.
fn steadiness(hits: &[f32], bpm: f32) -> f32 {
    let along = |per_beat: f32| {
        let (mut re, mut im) = (0.0f32, 0.0f32);
        for t in hits {
            let (s, c) = (std::f32::consts::TAU * t * bpm / 60.0 * per_beat).sin_cos();
            (re, im) = (re + c, im + s);
        }
        re.hypot(im) / hits.len() as f32
    };
    let usual = 1.0 - ((bpm / 112.0).log2().abs() * 0.12).min(0.2);
    (0.7 * along(4.0) + 0.3 * along(1.0).max(along(2.0))) * usual
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hears_the_note() {
        let saw = |hz: f32| (0..48_000).map(|i| (i as f32 * hz / 48_000.0).fract() - 0.5).collect();
        let heard = root(&Sample::mono("a", 48_000.0, saw(110.0))).expect("a note");
        assert!((heard - 45.0).abs() < 0.05, "{heard}");
        assert_eq!((root_name(45.0), root_name(59.9)), (note_name(45), format!("{} -10", note_name(60))));
        let mut seed = 1u32;
        let noise = (0..48_000).map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed as f32 / u32::MAX as f32 - 0.5
        });
        assert_eq!(root(&Sample::mono("n", 48_000.0, noise.collect())), None);
    }

    #[test]
    fn hears_the_tempo_of_factory_loops() {
        let mut wrong = vec![];
        let mut count = 0;
        for bpm in [84.0f32, 96.0, 120.0, 140.0, 172.0] {
            let step = 60.0 / bpm / 4.0 * 48_000.0;
            let beat = [1.0, 0.0, 0.4, 0.0, 0.9, 0.0, 0.4, 0.3, 1.0, 0.0, 0.7, 0.0, 0.9, 0.0, 0.4, 0.0];
            let n = (step * 16.0) as usize;
            let x = (0..n).map(|i| {
                let k = i as f32 / step;
                let t = k.fract() * step / 48_000.0;
                beat[k as usize % 16] * (-t * 60.0).exp() * (t * 900.0).sin()
            });
            let heard = tempo(&Sample::mono("l", 48_000.0, x.collect()));
            count += 1;
            // Half and double time are matters of taste.
            let fits = heard.is_some_and(|h| [0.5, 1.0, 2.0].iter().any(|k| (h - bpm * k).abs() < 1.0));
            if !fits {
                wrong.push((bpm, heard));
            }
        }
        assert!(wrong.is_empty(), "{count}: {wrong:?}");
    }
}
