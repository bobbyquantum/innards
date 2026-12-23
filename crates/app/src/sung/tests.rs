use std::path::Path;

use innards_dsp::pitch::sing::{AH, Sound, sing};
use innards_dsp::pitch::track_pitch;
use innards_song::MASTER;
use innards_ui::{Headless, vec2};

use super::*;
use crate::{Desk, Place, Shell};

const SR: f32 = 48_000.0;

/// (start, length, key, dB), in seconds. Notes that touch are tied.
const TUNE: &[(f32, f32, f32, f32)] = &[
    (0.30, 0.55, 57.0, -6.0),
    (0.85, 0.45, 60.0, -3.0),
    (1.30, 0.90, 64.0, 0.0),
    (2.45, 0.40, 62.0, -10.0),
    (2.85, 0.40, 60.0, -8.0),
    (3.25, 1.10, 57.0, -4.0),
    (4.60, 0.50, 59.0, -2.0),
    (5.10, 1.20, 60.0, 0.0),
];

/// What a person did, as (note, dB) at a time: slides of 120 ms, vibrato that
/// comes late, a little flat, swelling and fading.
fn truth(t: f32) -> Option<(f32, f32)> {
    let i = TUNE.iter().position(|n| n.0 <= t && t < n.0 + n.1)?;
    let n = TUNE[i];
    let tied = i > 0 && (TUNE[i - 1].0 + TUNE[i - 1].1 - n.0).abs() < 1e-3;
    let from = if tied { TUNE[i - 1].2 } else { n.2 - 1.0 };
    let x = ((t - n.0) / 0.12).clamp(0.0, 1.0);
    let slid = from + (n.2 - from) * x * x * (3.0 - 2.0 * x);
    let deep = 0.45 * ((t - n.0 - 0.25) * 4.0).clamp(0.0, 1.0);
    let vibrato = deep * (std::f32::consts::TAU * 5.6 * (t - n.0)).sin();
    let swell = 4.0 * (std::f32::consts::PI * (t - n.0) / n.1).sin() - 4.0;
    Some((slid + vibrato - 0.2, n.3 + swell))
}

/// A song with a recording of that at beat 2, on the first of two tracks.
fn song() -> (Project, u64) {
    let take = sing(SR, 6.8, AH, |t| truth(t).map_or(Sound::Silence, |(n, _)| Sound::Voice(n)));
    let mut gain = 0.0f32;
    let x = take.audio.iter().enumerate().map(|(i, x)| {
        let want = truth(i as f32 / SR).map_or(gain, |(_, db)| 0.8 * 10f32.powf(db / 20.0));
        gain += (want - gain) / (0.01 * SR);
        x * gain
    });
    let mut p = Project { name: "Test".into(), ..Default::default() };
    p.tempo[0].bpm = 97.0;
    let s = Arc::new(Sample::mono("me", SR, x.collect()));
    let (track, clip) = ops::add_sample(&mut p, None, 960, "me", &s, 0.2);
    p.add_track("Other", TrackKind::Instrument, 0.5);
    assert_eq!(p.tracks[0].id, track);
    (p, clip)
}

fn recording(p: &Project, clip: u64) -> Recording {
    Recording::Clip(p.clip(clip).expect("clip").1.clone())
}

fn heard(p: &Project) -> Vec<f32> {
    let o = RenderOptions { tail: 0.5, helpers: 1, ..Default::default() };
    let r = render(p, &o, |_| true);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    middle(&r.left, &r.right)
}

fn percentile(v: &mut [f32], p: f32) -> f32 {
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * p) as usize]
}

/// The recording and the singer who took it over, compared: cents apart (in
/// the middle, 95 %) at the best delay in ms, and dB apart (95 %).
fn compare(p: &Project, s: &Singing) -> (f32, f32, f32, f32) {
    let start = p.tempo_map().seconds(960.0) as f32;
    let x = heard(p);
    let points = track_pitch(&x, SR);
    let sung = |t: f32| {
        let i = points.partition_point(|q| q.time < t).clamp(1, points.len() - 1);
        let (a, b) = (&points[i - 1], &points[i]);
        let u = (t - a.time) / (b.time - a.time).max(1e-6);
        (a.voiced && b.voiced).then_some((a.note + (b.note - a.note) * u, a.level))
    };
    // Away from the ends of phrases, where one fades and the other has gone.
    let inside = |t: f32| truth(t - 0.04).is_some() && truth(t + 0.04).is_some();
    let times: Vec<f32> = (0..1300).map(|i| i as f32 * 0.005).filter(|t| inside(*t)).collect();
    let apart = |late: f32| {
        let one = |t: &f32| Some((sung(start + t + late)?.0 - (truth(*t)?.0 - s.tuning)) * 100.0);
        let mut all: Vec<f32> = times.iter().filter_map(one).map(f32::abs).collect();
        assert!(all.len() as f32 > 0.95 * times.len() as f32, "{} of {}", all.len(), times.len());
        (percentile(&mut all, 0.5), percentile(&mut all, 0.95))
    };
    let best = (-40..=40).map(|ms| ms as f32 / 1000.0).min_by(|a, b| {
        let sum = |x| { let (m, w) = apart(x); m + w };
        sum(*a).total_cmp(&sum(*b))
    });
    let late = best.expect("some");
    let (half, most) = apart(0.0);
    let db = |t: &f32| Some((20.0 * sung(start + t)?.1.max(1e-6).log10(), truth(*t)?.1));
    let levels: Vec<(f32, f32)> = times.iter().filter_map(db).collect();
    let usual = levels.iter().map(|(a, b)| a - b).sum::<f32>() / levels.len() as f32;
    let mut off: Vec<f32> = levels.iter().map(|(a, b)| (a - b - usual).abs()).collect();
    println!("at best {:?} cents", apart(late));
    (half, most, late * 1000.0, percentile(&mut off, 0.95))
}

#[test]
fn the_voice_comes_back() {
    let (mut p, clip) = song();
    let of = recording(&p, clip);
    let s = of.hear(&p);
    println!("tuning {:.2}, {} notes", s.tuning, s.notes.len());
    let keys: Vec<f32> = s.notes.iter().map(|n| n.key as f32).collect();
    assert_eq!(keys, TUNE.iter().map(|n| n.2).collect::<Vec<_>>());
    let (track, new) = put(&mut p, &of, &s, Wanted::Voice, 0.4).expect("still there");

    // Right below, at the same place, and instead of the recording.
    assert_eq!(p.tracks[1].id, track);
    let (_, c) = p.clip(new).expect("made");
    assert_eq!((c.start, c.len), (960, p.clip(clip).unwrap().1.len));
    assert!(p.clip(clip).unwrap().1.muted && p.track(MASTER).is_some());

    let t = p.track(track).unwrap();
    let sizes: Vec<usize> = t.automation.iter().map(|l| l.points.len()).collect();
    println!("{} with {sizes:?} points in 6 s", t.instrument.as_ref().unwrap().params["voice"]);
    assert!(sizes.iter().all(|n| (4..260).contains(n)), "{sizes:?}");
    assert!(t.automation.iter().all(|l| l.points.windows(2).all(|w| w[0].tick < w[1].tick)));

    // Notes written later are left alone.
    assert!(t.automation.iter().all(|l| l.points[0].value == 0.0 && l.points.last().unwrap().value == 0.0));

    let (half, most, late, db) = compare(&p, &s);
    println!("{half:.1} cents, 95 % {most:.1} cents; {late} ms late; level 95 % {db:.1} dB");
    assert!(half < 8.0 && most < 40.0 && late.abs() <= 5.0 && db < 4.0);
}

/// The built-in singer with words, vibrato and slides of its own, copied by
/// another take of the singer.
#[test]
fn a_singer_copies_a_singer() {
    let words = ["sil-", "ver", "moon", "a-", "bove", "the", "sea"];
    let keys = [57.0, 60.0, 64.0, 62.0, 60.0, 59.0, 57.0];
    let mut at = 0.3;
    let notes: Vec<(f64, f64, f32, &str)> = words.iter().zip(keys).enumerate().map(|(i, (w, k))| {
        let len = if i % 3 == 2 { 1.0 } else { 0.45 };
        at += len;
        (at - len, len, k, *w)
    }).collect();
    let milo = innards_dsp::singer::preset("Milo").expect("voice");
    let x = innards_dsp::singer::sing_with(&notes, milo, SR, &[], 3);
    let was = track_pitch(&x, SR);
    let mut p = Project::default();
    let (_, clip) = ops::add_sample(&mut p, None, 0, "take", &Arc::new(Sample::mono("take", SR, x)), 0.2);
    let of = recording(&p, clip);
    let s = of.hear(&p);
    put(&mut p, &of, &s, Wanted::Voice, 0.4).expect("there");
    let is = track_pitch(&heard(&p), SR);
    let mut off: Vec<f32> = was.iter().zip(&is).filter(|(a, b)| a.voiced && b.voiced).map(|(a, b)| (b.note - a.note + s.tuning).abs() * 100.0).collect();
    let (half, most) = (percentile(&mut off, 0.5), percentile(&mut off, 0.9));
    println!("{} of {} notes; {half:.1} cents, 90 % {most:.1} cents over {} points", s.notes.len(), notes.len(), off.len());
    assert!(s.notes.len() >= 6 && half < 12.0 && most < 60.0);
}

/// Tracks with their clips and whether those are silent.
fn shape(p: &Project) -> Vec<(u64, Vec<(u64, Tick, Tick, bool)>)> {
    p.tracks.iter().map(|t| (t.id, t.clips.iter().map(|c| (c.id, c.start, c.len, c.muted)).collect())).collect()
}

/// The whole interface around that song.
struct Table {
    shell: Shell,
    h: Headless,
    clip: u64,
}

impl Table {
    fn new(p: Project, clip: u64, place: Option<Place>) -> Self {
        let mut desk = Desk::offline();
        desk.open(p, None);
        place.into_iter().for_each(|p| desk.dive(p));
        let mut t = Self { shell: Shell::new(desk), h: Headless::new(1400, 860, 1.0).expect("headless"), clip };
        t.run(40);
        t
    }
    fn run(&mut self, frames: usize) {
        for _ in 0..frames {
            self.shell.desk.run(1.0 / 60.0);
            self.h.frame(&mut self.shell);
        }
    }
    fn picture(&mut self, name: &str) {
        if let Ok(dir) = std::env::var("SHEETS") {
            self.h.screenshot(Path::new(&format!("{dir}/{name}.png"))).expect("written");
        }
    }
    /// From the menu of the recording's clip.
    fn choose(&mut self, what: &str) {
        let r = self.h.find(&format!("clip {}", self.clip)).expect("clip");
        self.h.right_click(vec2(r.x + 60.0, r.center().y));
        self.run(20);
        self.picture("sung-menu");
        self.h.click_on(what);
        self.run(1);
    }
    fn done(&mut self) {
        self.shell.desk.finish_jobs();
        self.run(30);
    }
    fn p(&self) -> &Project {
        &self.shell.desk.p
    }
    fn said(&self) -> &str {
        self.shell.desk.notices.last().map_or("", |n| n.text.as_str())
    }
}

#[test]
fn a_clip_is_sung_from_its_menu_in_one_step() {
    let (p, clip) = song();
    let mut t = Table::new(p.clone(), clip, None);
    t.choose("Sing this with a voice");
    assert_eq!(t.shell.desk.hearing().as_deref(), Some("me"), "in the background");
    t.run(2);
    t.picture("sung-listening");
    t.shell.desk.finish_jobs();
    assert!(t.said().contains("sings the 8 notes of “me”. The recording is muted") && t.said().contains("cents too low"), "{}", t.said());
    t.run(30);
    t.picture("sung-voice");
    let made = t.p().tracks[1].clone();
    assert_eq!((t.p().tracks.len(), t.shell.desk.sel.track), (3, Some(made.id)));
    assert_eq!((made.name.as_str(), made.clips[0].name.as_str()), ("Milo", "me"));
    assert!(made.show_automation && made.clips[0].notes().is_some_and(|n| n.len() == 8 && n.iter().all(|n| n.lyric.is_empty())));
    assert!(t.p().clip(clip).unwrap().1.muted);
    t.shell.desk.undo();
    assert_eq!(shape(t.p()), shape(&p));
    assert_eq!(t.shell.desk.hearing(), None);
}

#[test]
fn just_the_notes() {
    let (p, clip) = song();
    let mut t = Table::new(p, clip, None);
    t.choose("Make notes from this");
    t.done();
    t.picture("sung-notes");
    let made = &t.p().tracks[1];
    assert!(made.automation.is_empty() && made.clips[0].notes().is_some_and(|n| n.len() == 8));
    assert!(!t.p().clip(clip).unwrap().1.muted);
}

#[test]
fn the_sample_editor_begins_at_the_cursor() {
    let (p, clip) = song();
    let mut t = Table::new(p, clip, Some(Place::Sample("me".into())));
    t.shell.desk.cursor = 2 * t.p().bar();
    t.h.key("n");
    t.run(60);
    t.picture("sung-editor");
    t.h.click_on("Sing this with a voice");
    t.run(1);
    t.done();
    let made = t.p().tracks.last().expect("track");
    let c = &made.clips[0];
    assert_eq!((c.start, c.len % t.p().bar()), (2 * t.p().bar(), 0));
    assert!(c.notes().is_some_and(|n| n.len() == 8 && n[7].start + n[7].len <= c.len));
    assert!(!t.p().clip(clip).unwrap().1.muted);
}

#[test]
fn what_cannot_be_done_is_said() {
    let (mut p, clip) = song();
    let mut rng = innards_dsp::kernel::Rng::new(5);
    let rain = Sample::mono("rain", SR, (0..96_000).map(|_| 0.2 * rng.bipolar()).collect());
    let (_, wet) = ops::add_sample(&mut p, None, 0, "rain", &Arc::new(rain), 0.1);
    let mut t = Table::new(p, clip, None);
    let before = shape(t.p());

    let of = recording(t.p(), wet);
    t.shell.desk.hear(of, Wanted::Voice);
    t.shell.desk.finish_jobs();
    assert!(t.said().starts_with("No melody found in “rain”"), "{}", t.said());

    // The person changes their mind, or the song, before it is done.
    let of = recording(t.p(), clip);
    t.shell.desk.hear(of.clone(), Wanted::Voice);
    t.shell.desk.stop_hearing();
    t.shell.desk.finish_jobs();
    assert_eq!(shape(t.p()), before);
    t.shell.desk.hear(of.clone(), Wanted::Voice);
    t.shell.desk.edit("Delete", |p| ops::remove(p, &[clip].into()));
    t.shell.desk.finish_jobs();
    assert!(t.said().contains("changed or gone") && t.p().tracks.len() == 3, "{}", t.said());
    t.shell.desk.hear(of, Wanted::Voice);
    t.shell.desk.open(Project::default(), None);
    t.shell.desk.finish_jobs();
    assert!(t.p().tracks.is_empty());
}
