//! Every recipe, held to what a sound designer would check by ear.

use std::collections::HashSet;
use std::sync::OnceLock;

use innards_dsp::{math, testkit};

use super::measure::{Facts, db, facts, mono};
use super::offline::{SR, frames};
use super::*;

struct Made {
    name: &'static str,
    s: Arc<Sample>,
    f: Facts,
}

/// Everything, rendered once for all tests.
fn all() -> &'static [Made] {
    static ALL: OnceLock<Vec<Made>> = OnceLock::new();
    ALL.get_or_init(|| {
        let names: Vec<String> = recipes().map(|r| format!("{FACTORY}{}", r.name)).collect();
        make_all(&names);
        recipes()
            .map(|r| {
                let s = get(&format!("{FACTORY}{}", r.name)).expect("it has a recipe");
                Made { name: r.name, f: facts(&s), s }
            })
            .collect()
    })
}

fn group(prefix: &str) -> impl Iterator<Item = &'static Made> {
    all().iter().filter(move |m| m.name.starts_with(prefix))
}

fn one(name: &str) -> &'static Made {
    all().iter().find(|m| m.name == name).unwrap_or_else(|| panic!("no sample {name}"))
}

/// Collect complaints, then fail with all of them.
fn expect(faults: Vec<String>) {
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
}

#[test]
fn names_and_tags() {
    let mut seen = HashSet::new();
    for r in recipes() {
        assert!(seen.insert(r.name), "{} twice", r.name);
        assert!(!r.tags.is_empty() && r.name.contains('/'), "{}", r.name);
        assert!(!r.name.contains("  ") && r.name == r.name.to_lowercase(), "{}", r.name);
    }
    println!("{} samples", seen.len());
}

#[test]
fn same_every_time() {
    let some: Vec<&Recipe> = recipes().step_by(7).collect();
    for r in some {
        let again = (r.make)();
        let first = one(r.name);
        assert!(again.channels == first.s.channels, "{} differs from render to render", r.name);
    }
}

#[test]
fn levels_starts_and_ends() {
    let mut bad = Vec::new();
    let mut seconds = 0.0;
    for m in all() {
        let (n, f) = (m.name, &m.f);
        seconds += f.seconds * m.s.channels.len() as f32;
        let mut check = |ok: bool, what: String| {
            if !ok {
                bad.push(format!("{n}: {what}"));
            }
        };
        check(m.s.channels.iter().flatten().all(|v| v.is_finite()), "not finite".into());
        check((-7.5..=-0.9).contains(&f.peak_db) || f.loud_db > -21.0 && f.peak_db < -0.9, format!("peaks at {:.1} dB", f.peak_db));
        check(f.dc.abs() < 0.004, format!("offset {:.4}", f.dc));
        let endless = m.s.loop_points.is_some() || m.s.bpm.is_some();
        let swells = ["riser", "reverse", "whoosh", "breath"].iter().any(|w| n.contains(w));
        if !endless {
            check(f.end_db < -40.0, format!("ends at {:.0} dB", f.end_db));
            check(m.s.channels.iter().all(|c| c.last().is_some_and(|v| v.abs() < 1e-3)), "ends with a step".into());
            check(m.s.channels.iter().all(|c| c[0].abs() < 1e-3), "starts with a step".into());
        }
        if !endless && !swells {
            check(f.onset < 0.001, format!("starts after {:.1} ms", f.onset * 1000.0));
        }
        if n.starts_with("drums/") {
            check(f.seconds < 4.0, format!("{:.1} s long", f.seconds));
            check(m.s.bpm.is_none() && m.s.slices.is_empty(), "is no loop".into());
        }
    }
    println!("{} samples, {:.0} MB", all().len(), seconds * SR * 4.0 / 1e6);
    expect(bad);
}

#[test]
fn drums_are_where_they_belong() {
    let mut bad = Vec::new();
    for kit in ["tight", "room", "dusty", "eight", "nine", "break", "metal", "glitch"] {
        let f = |what: &str| &one(&format!("drums/{kit}/{what}")).f;
        let mut check = |what: &str, ok: bool| {
            if !ok {
                bad.push(format!("{kit}/{what}: {:?}", f(what)));
            }
        };
        let digital = kit == "glitch";
        check("kick", (40.0..80.0).contains(&f("kick").lowest));
        check("kick", f("kick").bands[0].max(f("kick").bands[1]) > -6.5);
        // Loud and soft are different sounds, not only different levels.
        check("kick soft", f("kick soft").centroid < 0.8 * f("kick").centroid);
        check("snare soft", f("snare soft").centroid < 0.88 * f("snare").centroid);
        check("snare", (165.0..250.0).contains(&f("snare").lowest));
        check("snare", f("snare").bands[4] > -16.0);
        for hat in ["hat closed", "hat open", "hat pedal"] {
            let b = f(hat).bands;
            check(hat, digital || b[5].max(b[6]) > -4.0);
            check(hat, b[0].max(b[1]).max(b[2]) < -22.0);
        }
        check("hat closed", f("hat closed").fall < 0.35 && f("hat open").fall > 1.5 * f("hat closed").fall);
        check("crash", f("crash").fall > 0.5 && f("crash").centroid > 4000.0);
        check("ride bell", f("ride bell").bands[3] > -6.0);
        let toms = ["tom low", "tom mid", "tom high"].map(|t| f(t).lowest);
        check("tom mid", toms[0] < toms[1] && toms[1] < toms[2] && toms[0] < 140.0);
        // Two takes of a snare are close relatives, not twins.
        let (a, b) = (one(&format!("drums/{kit}/snare")), one(&format!("drums/{kit}/snare 2")));
        check("snare 2", a.s.channels != b.s.channels && (a.f.loud_db - b.f.loud_db).abs() < 2.0);
    }
    expect(bad);
}

/// Distance between two sounds in average dB per band, plus length.
fn apart(a: &Facts, b: &Facts) -> f32 {
    let bands: f32 = a.bands.iter().zip(&b.bands).map(|(x, y)| (x.max(-40.0) - y.max(-40.0)).abs()).sum::<f32>() / 7.0;
    bands + 6.0 * (a.fall / b.fall).log2().abs()
}

#[test]
fn kits_have_characters_of_their_own() {
    let kits = ["tight", "room", "dusty", "eight", "nine", "break", "metal", "glitch"];
    let mut bad = Vec::new();
    for (i, a) in kits.iter().enumerate() {
        for b in &kits[..i] {
            let each = ["kick", "snare", "hat closed", "hat open", "tom low", "clap"]
                .map(|w| apart(&one(&format!("drums/{a}/{w}")).f, &one(&format!("drums/{b}/{w}")).f));
            let mean = each.iter().sum::<f32>() / each.len() as f32;
            println!("{a:>7} {b:>7} {mean:>5.1} dB  {each:.1?}");
            if mean < 4.0 {
                bad.push(format!("{a} and {b} are only {mean:.1} dB apart"));
            }
        }
    }
    expect(bad);
}

#[test]
fn loops_are_exact_and_marked() {
    let mut bad = Vec::new();
    for m in group("loops/") {
        let s = &m.s;
        let bpm = s.bpm.expect("a loop has a tempo") as f64;
        assert!(m.name.ends_with(&format!(" {bpm}")), "{} at {bpm}", m.name);
        let bar = 240.0 / bpm * SR as f64;
        let bars = s.len() as f64 / bar;
        if bars.fract() != 0.0 || bars < 1.0 {
            bad.push(format!("{}: {bars} bars", m.name));
        }
        if s.slices.first() != Some(&0) || !s.slices.is_sorted() || s.slices.len() < 3 {
            bad.push(format!("{}: slices {:?}", m.name, s.slices));
        }
        // After a mark the level rises, or at least the treble does.
        let mut x = mono(s);
        super::offline::filter(&mut x, super::offline::Filter::HighShelf(12.0), 1500.0, 0.7);
        let energy = |from: usize, len: usize| (0..len).map(|i| x[(from + i) % x.len()].powi(2)).sum::<f32>() / len as f32;
        let weak = s
            .slices
            .iter()
            .filter(|k| {
                let before = energy(*k + s.len() - frames(0.006), frames(0.005));
                let after = (0..5).map(|j| energy(*k + j * frames(0.004), frames(0.005))).fold(0.0f32, f32::max);
                after < 1.3 * before
            })
            .count();
        let melodic = m.name.starts_with("loops/melody");
        if melodic {
            // Legato changes the notes, not the level.
            for k in s.slices.iter().skip(1).filter(|k| **k + frames(0.25) < s.len()) {
                let (_, a) = super::measure::power(&x[k - frames(0.12)..*k]);
                let (_, b) = super::measure::power(&x[k + frames(0.08)..k + frames(0.2)]);
                let dot = |p: &[f32], q: &[f32]| p.iter().zip(q).map(|(p, q)| (p * q).sqrt()).sum::<f32>();
                let like = dot(&a, &b) / (dot(&a, &a) * dot(&b, &b)).sqrt();
                if like > 0.988 {
                    bad.push(format!("{}: nothing new at {:.2} s ({like:.3})", m.name, *k as f32 / SR));
                }
            }
        }
        // Soft strokes under a ringing cymbal can hide; most must not.
        println!("{:<34} {:>2} slices, {weak} hidden", m.name, s.slices.len());
        if !melodic && weak * 5 > s.slices.len() {
            bad.push(format!("{}: {weak} of {} marks sit on nothing", m.name, s.slices.len()));
        }
        // The end leads into the start without a click.
        let step = |a: f32, b: f32| (a - b).abs();
        for c in &s.channels {
            let seam = step(c[c.len() - 1], c[0]);
            // A hit on the one may jump, as it does in itself.
            let attack = c[..frames(0.003)].windows(2).map(|w| step(w[0], w[1])).fold(0.05f32, f32::max);
            if seam > 1.2 * attack {
                bad.push(format!("{}: jumps by {seam:.3} at the seam", m.name));
            }
        }
    }
    expect(bad);
}

#[test]
fn held_notes_repeat_without_a_seam() {
    let mut bad = Vec::new();
    let mut count = 0;
    for m in all() {
        let Some((from, to)) = m.s.loop_points else { continue };
        count += 1;
        assert!(from < to && to <= m.s.len(), "{}", m.name);
        for c in &m.s.channels {
            // Played on past the end, the wave must go where it would have gone.
            let on = |i: usize| if i < to { c[i] } else { c[from + (i - to) % (to - from)] };
            let bend = |i: usize| (on(i + 1) - 2.0 * on(i) + on(i - 1)).abs();
            let usual = (0..4000).map(|k| bend(from + 1 + k * (to - from - 4) / 4000)).fold(0.0f32, f32::max);
            let seam = (to - 2..to + 2).map(bend).fold(0.0f32, f32::max);
            if seam > 1.5 * usual + 1e-4 {
                bad.push(format!("{}: seam {seam:.4} against {usual:.4}", m.name));
            }
            // And no dip or bump in level around it.
            let level = |a: usize| testkit::rms(&(a..a + frames(0.05)).map(on).collect::<Vec<_>>());
            let around: Vec<f32> = (0..8).map(|k| level(to - frames(0.2) + k * frames(0.05))).collect();
            let everywhere: Vec<f32> = (0..40).map(|k| level(from + k * (to - from - frames(0.05)) / 40)).collect();
            let span = |v: &[f32]| (v.iter().copied().fold(f32::MAX, f32::min), v.iter().copied().fold(0.0, f32::max));
            let ((lo, hi), (a, b)) = (span(&around), span(&everywhere));
            if lo < 0.7 * a || hi > 1.4 * b {
                bad.push(format!("{}: level {lo:.3}..{hi:.3} at the seam, {a:.3}..{b:.3} elsewhere", m.name));
            }
        }
    }
    assert!(count > 30, "only {count} looped samples");
    expect(bad);
}

#[test]
fn instruments_are_in_tune_and_even() {
    let mut bad = Vec::new();
    let sets = ["tones/choir/ah", "tones/choir/oo", "tones/strings", "tones/brass/sustain", "tones/brass/stab", "tones/flute", "tones/upright", "tones/muted guitar", "tones/mellow keys"];
    for set in sets {
        let mut loud = Vec::new();
        for m in group(set) {
            let hz = math::note_to_hz(m.s.root);
            let x = mono(&m.s);
            let start = if m.s.loop_points.is_some() { frames(0.7) } else { frames(0.07) };
            let got = testkit::pitch(&x[start.min(x.len() / 4)..], SR, hz * 0.7, hz * 1.5);
            let cents = 1200.0 * (got / hz).log2();
            println!("{:<30} {hz:>7.1} Hz {cents:>+6.1} ct {:>6.1} dB", m.name, m.f.loud_db);
            if cents.is_nan() || cents.abs() > 15.0 {
                bad.push(format!("{}: {cents:+.0} cents off", m.name));
            }
            loud.push(m.f.loud_db);
        }
        assert!(loud.len() >= 4, "{set}");
        let spread = loud.iter().copied().fold(f32::MIN, f32::max) - loud.iter().copied().fold(f32::MAX, f32::min);
        if spread > 5.0 {
            bad.push(format!("{set}: {spread:.1} dB between roots"));
        }
    }
    expect(bad);
}

#[test]
fn vowels_differ() {
    // "ah" is open: its energy sits higher than that of "oo".
    for note in ["c3", "g3", "d4", "a4"] {
        let [ah, oo] = ["ah", "oo"].map(|v| one(&format!("tones/choir/{v} {note}")).f.bands[3]);
        assert!(ah > oo + 6.0, "{note}: {ah:.1} against {oo:.1}");
    }
    assert!(db(1.0).abs() < 1e-6);
}
