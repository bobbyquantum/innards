//! "Turn into audio": what a track or some of its clips play, rendered in the
//! background and put on a track of its own, with the old one silent. Good
//! for handing a sound to the sample editor, and for giving the engine a rest.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use innards_dsp::Sample;
use innards_song::{AudioClip, Clip, Content, Part, Project, RenderOptions, Rendering, Strip, Target, Tick, Track, TrackKind};
use innards_ui::widgets::{Button, progress};
use innards_ui::{Align, Ui, layer, rect, theme};

use super::jobs::{Job, Poll};
use crate::desk::Desk;

/// Longest echo that is kept after the last clip, in seconds.
const TAIL: f32 = 12.0;
/// What is quieter than this at the end is cut off (−100 dB).
const SILENCE: f32 = 1e-5;

/// What is to become audio.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub track: u64,
    /// Only these clips; otherwise the whole track.
    pub clips: Option<BTreeSet<u64>>,
}

impl Order {
    /// The clips, one order for each track they are on.
    pub fn clips(p: &Project, ids: &BTreeSet<u64>) -> Vec<Self> {
        let of = |t: &Arc<Track>| {
            let mine: BTreeSet<u64> = t.clips.iter().map(|c| c.id).filter(|c| ids.contains(c)).collect();
            (!mine.is_empty()).then(|| Self { track: t.id, clips: Some(mine) })
        };
        p.tracks.iter().filter_map(of).collect()
    }

    fn has(&self, c: &Clip) -> bool {
        self.clips.as_ref().is_none_or(|ids| ids.contains(&c.id))
    }

    /// From the first clip to the end of the last one.
    fn range(&self, t: &Track) -> Option<(Tick, Tick)> {
        let mine = || t.clips.iter().filter(|c| self.has(c) && !c.muted);
        Some((mine().map(|c| c.start).min()?, mine().map(|c| c.end()).max()?))
    }

    /// The song with nothing in it but this and what it listens to. The fader
    /// and all that comes after it stay with the new track.
    fn alone(&self, p: &Project) -> Project {
        let mut need = BTreeSet::from([self.track]);
        loop {
            let feeds = |t: &Track| t.output.into_iter().chain(t.sends.iter().map(|s| s.to)).any(|b| need.contains(&b) && b != self.track);
            let heard = |id: u64| p.tracks.iter().any(|t| need.contains(&t.id) && t.devices().any(|d| d.sidechain == Some(id)));
            let more: Vec<u64> = p.tracks.iter().filter(|t| !need.contains(&t.id) && (heard(t.id) || feeds(t))).map(|t| t.id).collect();
            if more.is_empty() {
                break;
            }
            need.extend(more);
        }
        let mut q = p.clone();
        q.tracks.retain(|t| need.contains(&t.id));
        for t in q.tracks.iter_mut().map(Arc::make_mut) {
            t.strip.solo = false;
            t.output = t.output.filter(|b| need.contains(b));
            if t.id == self.track {
                t.strip = Strip::default();
                t.output = None;
                t.sends.clear();
                t.automation.retain(|l| matches!(l.target, Target::Param { .. }));
                t.clips.retain(|c| self.has(c));
            }
        }
        let master = Arc::make_mut(&mut q.master);
        master.inserts.clear();
        master.automation.clear();
        q
    }

    /// Put the result below the old track. Returns the new one.
    fn settle(&self, p: &mut Project, name: &str, s: Arc<Sample>) -> Option<u64> {
        let i = p.tracks.iter().position(|t| t.id == self.track)?;
        let old = p.tracks[i].clone();
        let (from, _) = self.range(&old)?;
        let map = p.tempo_map();
        let end = map.tick(map.seconds(from as f64) + s.seconds() as f64).ceil() as Tick;
        let (id, clip) = (p.fresh_id(), p.fresh_id());
        let one = old.clips.iter().find(|c| self.has(c)).filter(|_| self.clips.as_ref().is_some_and(|c| c.len() == 1));
        let title = one.map_or(&old.name, |c| &c.name);
        let content = Content::Audio(AudioClip { sample: name.into(), fade_in: 0.0, ..Default::default() });
        let clip = Clip { id: clip, start: from, len: (end - from).max(1), name: title.clone(), content, ..Default::default() };
        p.samples.insert(name, s);
        p.tracks.insert(i + 1, Arc::new(Track {
            id,
            name: format!("{} audio", old.name),
            kind: TrackKind::Audio,
            instrument: None,
            inserts: Vec::new(),
            strip: Strip { mute: false, ..old.strip },
            clips: vec![Arc::new(clip)],
            automation: old.automation.iter().filter(|l| !matches!(l.target, Target::Param { .. })).cloned().collect(),
            show_automation: false,
            ..(*old).clone()
        }));
        let whole = self.clips.is_none();
        if let Some(t) = p.track_mut(self.track) {
            if whole {
                (t.strip.mute, t.strip.solo, t.resting) = (true, false, true);
            }
            for c in t.clips.iter_mut().filter(|c| !whole && self.has(c)) {
                Arc::make_mut(c).muted = true;
            }
        }
        // Whoever listened to the old track now listens to the new one.
        let all: Vec<u64> = p.all_tracks().map(|t| t.id).filter(|_| whole).collect();
        for t in all {
            if !p.track(t).is_some_and(|t| t.devices().any(|d| d.sidechain == Some(self.track))) {
                continue;
            }
            let Some(t) = p.track_mut(t) else { continue };
            for d in t.instrument.iter_mut().chain(&mut t.inserts).filter(|d| d.sidechain == Some(self.track)) {
                d.sidechain = Some(id);
            }
        }
        Some(id)
    }
}

/// One order being rendered.
struct Making {
    track: u64,
    /// Nothing to render if there are no clips.
    song: Option<Rendering>,
    out: [Vec<f32>; 2],
    sample_rate: f32,
}

impl Making {
    fn new(order: &Order, p: &Project, sample_rate: f32) -> Self {
        let range = p.track(order.track).and_then(|t| order.range(t));
        let song = range.map(|r| {
            let o = RenderOptions { sample_rate, range: Some(r), stems: true, tail: TAIL, helpers: 2 };
            Rendering::new(&order.alone(p), &o)
        });
        Self { track: order.track, song, out: Default::default(), sample_rate }
    }

    /// Do a little more. After the last piece there is a sample, without
    /// length if there is nothing to hear, or `None` if it was stopped.
    fn go_on(&mut self, progress: impl FnMut(f32) -> bool) -> Option<Option<Sample>> {
        if let Some(song) = &mut self.song {
            let (part, out) = (Part::Stem(self.track), &mut self.out);
            let done = song.go_on(progress, |p, l, r| {
                if p == part {
                    out[0].extend_from_slice(l);
                    out[1].extend_from_slice(r);
                }
                Ok(())
            });
            match done {
                Ok(None) => return None,
                Ok(Some(o)) if !o.stopped => {}
                _ => return Some(None),
            }
        }
        let mut out = std::mem::take(&mut self.out);
        let last = |x: &Vec<f32>| x.iter().rposition(|x| x.abs() > SILENCE).map_or(0, |i| i + 1);
        let n = last(&out[0]).max(last(&out[1]));
        out.iter_mut().for_each(|x| x.truncate(n));
        let [l, r] = out;
        // The same on both sides needs only one.
        let channels = if l == r { vec![l] } else { vec![l, r] };
        Some(Some(Sample { channels, ..Sample::mono("", self.sample_rate, Vec::new()) }))
    }
}

struct Run {
    orders: Vec<Order>,
    /// The song it is for.
    song: u64,
    job: Job<Option<Vec<Sample>>>,
    done: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct Bouncer {
    run: Option<Run>,
}

impl Bouncer {
    /// Call every frame, in window coordinates; `up` keeps clear of what is
    /// at the bottom right already.
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, up: f32) {
        let asked = std::mem::take(&mut desk.wants_audio);
        if !asked.is_empty() {
            match self.run {
                Some(_) => desk.complain("Still turning something else into audio"),
                None => self.begin(ui, desk, asked),
            }
        }
        let Some(run) = &mut self.run else { return };
        if run.song != desk.songs {
            run.stop.store(true, Ordering::Relaxed);
            self.run = None;
            return;
        }
        match run.job.poll(desk.is_offline()) {
            Poll::Working => {
                card(ui, run, up);
                ui.request_redraw();
            }
            Poll::Failed => {
                self.run = None;
                desk.complain("This could not be turned into audio");
            }
            Poll::Done(sounds) => {
                let run = self.run.take();
                if let (Some(run), Some(sounds)) = (run, sounds) {
                    arrive(desk, &run.orders, sounds);
                }
                ui.request_redraw();
            }
        }
    }

    fn begin(&mut self, ui: &Ui, desk: &Desk, orders: Vec<Order>) {
        let (done, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        let (d, s, mine) = (done.clone(), stop.clone(), orders.clone());
        let (mut p, rate) = (desk.p.clone(), desk.export_rate());
        let (mut now, mut ready) = (None, Vec::new());
        let job = Job::pieces(ui.waker(), ui.time(), move || {
            let Some(order) = mine.get(ready.len()) else { return Some(Some(std::mem::take(&mut ready))) };
            let making = now.get_or_insert_with(|| {
                // Some sounds may still have been on their way.
                innards_content::factory::fill(&mut p);
                Making::new(order, &p, rate)
            });
            let made = making.go_on(|x| {
                d.store(((ready.len() as f32 + x) / mine.len() as f32).to_bits(), Ordering::Relaxed);
                !s.load(Ordering::Relaxed)
            })?;
            now = None;
            match made {
                Some(sound) => ready.push(sound),
                None => return Some(None),
            }
            None
        });
        self.run = Some(Run { orders, song: desk.songs, job, done, stop });
    }

    pub fn is_on(&self) -> bool {
        self.run.is_some()
    }
}

fn arrive(desk: &mut Desk, orders: &[Order], sounds: Vec<Sample>) {
    // The track may have been deleted meanwhile.
    let there = |o: &Order| desk.p.track(o.track).is_some_and(|t| o.range(t).is_some());
    let (mut ready, mut silent) = (Vec::new(), 0);
    for (o, s) in orders.iter().zip(sounds) {
        match s.channels.first().is_some_and(|c| !c.is_empty()) {
            true if there(o) => ready.push((o, s)),
            true => {}
            false => silent += 1,
        }
    }
    if ready.is_empty() {
        if silent > 0 {
            desk.complain("There is nothing to hear in it, so there is no audio to make");
        }
        return;
    }
    let old: Vec<String> = ready.iter().filter_map(|(o, _)| desk.p.track(o.track)).map(|t| t.name.clone()).collect();
    let whole = orders.iter().all(|o| o.clips.is_none());
    let last = desk.edit("Turn into audio", |p| {
        let mut last = None;
        for ((o, s), track) in ready.into_iter().zip(&old) {
            let stem = format!("{track} audio");
            let free = |n: &String| p.samples.get(n).is_none();
            let name = std::iter::once(stem.clone()).chain((2..).map(|i| format!("{stem} {i}"))).find(free).unwrap_or(stem);
            let s = Arc::new(Sample { name: name.clone(), ..s });
            last = o.settle(p, &name, s).or(last);
        }
        last
    });
    let Some(new) = last else { return };
    desk.select_track(new);
    let what = if whole { "The old track is muted, and its devices rest." } else { "The old clips are muted." };
    desk.notice(format!("“{}” is audio now. {what}", old.join("”, “")));
}

fn card(ui: &mut Ui, run: &Run, up: f32) {
    let w = ui.window();
    let r = rect(w.right() - 316.0, w.bottom() - 74.0 - up, 300.0, 58.0);
    let done = f32::from_bits(run.done.load(Ordering::Relaxed));
    ui.overlay(layer::POPUP, |ui| {
        ui.p.frosted(r, theme::R_PLATE, theme::PLATE.alpha(0.86), theme::EDGE);
        let mut inner = r.inset(12.0);
        let bar = inner.take_bottom(4.0);
        let stop = inner.take_right(60.0);
        ui.p.text_in(inner, Align::Left, &format!("Turning into audio, {:.0} %", done * 100.0), &theme::small());
        progress(ui, bar, Some(done), theme::NEUTRAL);
        if Button::new("Cancel").id("cancel audio").ghost().show(ui, stop.centered(60.0, 22.0)).clicked {
            run.stop.store(true, Ordering::Relaxed);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_song::render;

    fn made(o: &Order, p: &Project) -> Sample {
        let mut m = Making::new(o, p, 48_000.0);
        std::iter::repeat_with(|| m.go_on(|_| true)).flatten().next().flatten().expect("not stopped")
    }

    fn mix(p: &Project) -> Vec<f32> {
        let o = RenderOptions { range: Some((0, 8 * innards_song::PPQ)), helpers: 0, tail: 0.0, ..Default::default() };
        render(p, &o, |_| true).left
    }

    /// The song sounds the same with the audio in place of the track, the
    /// fader and the sends included.
    #[test]
    fn a_track_as_audio_sounds_like_the_track() {
        let mut p = crate::fixture::groove();
        let drums = p.tracks.iter().find(|t| t.name == "Drums").expect("drums").id;
        p.track_mut(drums).expect("drums").strip.gain_db = -5.0;
        p.track_mut(drums).expect("drums").strip.pan = 0.3;
        p.tracks.retain(|t| t.id == drums);
        let before = mix(&p);
        let order = Order { track: drums, clips: None };
        let s = made(&order, &p);
        assert!(!s.channels[0].is_empty());
        let new = order.settle(&mut p, "Drums audio", Arc::new(s)).expect("a track");
        assert!(p.track(drums).is_some_and(|t| t.strip.mute && t.resting));
        assert_eq!(p.tracks[1].id, new);
        let after = mix(&p);
        let (mut off, mut sum) = (0.0, 0.0);
        for (a, b) in before.iter().zip(&after) {
            off += (a - b) * (a - b);
            sum += a * a;
        }
        assert!(sum > 1.0 && off < sum * 1e-3, "{off} of {sum}");
        // Heard again as before.
        p.track_mut(new).expect("new").strip.mute = true;
        p.track_mut(drums).expect("drums").strip.mute = false;
        let again = mix(&p);
        assert!(before.iter().zip(&again).all(|(a, b)| (a - b).abs() < 1e-6));
    }

    #[test]
    fn what_it_listens_to_comes_along_and_the_rest_does_not() {
        let mut p = Project::new("t", 120.0);
        let plate = innards_devices::patch("plate").expect("plate");
        let [a, b, c, bus] = ["a", "b", "c", "bus"].map(|n| p.add_track(n, if n == "bus" { TrackKind::Bus } else { TrackKind::Instrument }, 0.0));
        let d = p.add_insert(a, &plate);
        p.device_mut(d).expect("plate").sidechain = Some(bus);
        p.track_mut(b).expect("b").output = Some(bus);
        p.track_mut(c).expect("c").strip.solo = true;
        let clip = p.add_notes(a, 0, 960, "x", vec![]);
        let q = Order { track: a, clips: Some([clip].into()) }.alone(&p);
        assert_eq!(q.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["a", "b", "bus"]);
        // Those who listened to it listen to the new one.
        p.device_mut(d).expect("plate").sidechain = None;
        let e = p.add_insert(b, &plate);
        p.device_mut(e).expect("plate").sidechain = Some(a);
        let s = Arc::new(Sample::mono("s", 48_000.0, vec![0.1; 48_000]));
        let new = Order { track: a, clips: None }.settle(&mut p, "s", s).expect("new");
        assert_eq!(p.device(e).and_then(|d| d.1.sidechain), Some(new));
    }
}
