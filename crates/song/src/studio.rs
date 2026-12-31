//! The host side: keeps the running rig in step with the project.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use innards_dsp::{BLOCK, Sample, SamplePool};
use innards_dsp::math::db_to_gain;
use innards_engine::{CompileOptions, Engine, Event, Host, NodeKind, Patch, PatchBuilder, Prim, VoiceMode};

use crate::ear::EarSender;
use crate::model::{Device, MASTER, Project, Tick, Track, TrackKind};
use crate::course::MOST_WAIT;
use crate::rig::{AudioSide, Cmd, Link, MAIN, MAX_SENDS, Rig, Side, Slot, Source, StripShared, Tap, TrackRt, load, store};
use crate::score::Score;

/// Buffers whose peaks a meter still shows when frames are rare.
const MOST_MISSED: usize = 32;

/// Levels of one track since they were last read.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Meter {
    pub peak: [f32; 2],
    pub rms: [f32; 2],
    /// Linear fader gain and pan as heard now, automation included.
    pub gain: f32,
    pub pan: f32,
}

/// A live event captured while recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recorded {
    pub track: u64,
    pub tick: f64,
    pub event: Event,
}

/// Sends live events to whichever track is armed; clone it into MIDI
/// callbacks.
#[derive(Clone)]
pub struct LiveSender {
    link: Arc<Link>,
    target: Arc<AtomicU64>,
}

impl LiveSender {
    pub fn send(&self, ev: Event) -> bool {
        self.link.heard.force_push(ev);
        self.link.touched.fetch_add(1, Ordering::AcqRel);
        let mut t = self.target.load(Ordering::Relaxed);
        // A key ends on the track where it began, whatever was selected since.
        match ev {
            Event::NoteOn { key, velocity, .. } if velocity > 0.0 => {
                let before = self.link.struck[key as usize & 127].swap(t, Ordering::Relaxed);
                if before != 0 && before != t {
                    let _ = self.link.cmds.push(Cmd::Live(before, Event::off(key)));
                }
            }
            Event::NoteOn { key, .. } | Event::NoteOff { key } => {
                match self.link.struck[key as usize & 127].swap(0, Ordering::Relaxed) {
                    0 => {}
                    began => t = began,
                }
            }
            _ => {}
        }
        t != 0 && self.link.cmds.push(Cmd::Live(t, ev)).is_ok()
    }
}

struct Running {
    host: Host,
    patch: Arc<Patch>,
    voice: VoiceMode,
    params: BTreeMap<String, f32>,
    error: Option<String>,
    /// New samples haven't reached it yet.
    resample: bool,
}

pub struct Studio {
    link: Arc<Link>,
    sr: f32,
    devices: HashMap<u64, Running>,
    strips: HashMap<u64, Arc<StripShared>>,
    last: Option<Project>,
    shape: Vec<TrackShape>,
    live_target: Arc<AtomicU64>,
    /// How late each track's own output is, in samples.
    late: HashMap<u64, usize>,
    /// A device was too busy to take its latest patch.
    behind: bool,
    /// Devices that panicked and nobody has asked about yet.
    crashed: Vec<u64>,
    /// See [`Studio::look_at`]: the buffers heard since it was last called.
    looks: Option<(u32, u32)>,
}

/// The parts of a track that decide how the rig is wired.
#[derive(Clone, Debug, PartialEq)]
struct TrackShape {
    id: u64,
    instrument: bool,
    output: Option<u64>,
    sends: Vec<(u64, bool)>,
    /// id, bypass, side chain, latency
    devices: Vec<(u64, bool, Option<u64>, usize)>,
}

/// What is heard in place of a wiring that can't be.
pub fn silent_patch() -> Arc<Patch> {
    let mut b = PatchBuilder::new("silence");
    let z = b.konst(0.0);
    b.output("left", z);
    b.build()
}

impl Studio {
    /// A silent studio with an empty project. `helpers` extra DSP threads.
    pub fn new(sample_rate: f32, helpers: usize) -> (Studio, AudioSide) {
        let link = Arc::new(Link::new());
        let mut s = Studio {
            link: link.clone(),
            sr: sample_rate,
            devices: HashMap::new(),
            strips: HashMap::new(),
            last: None,
            shape: Vec::new(),
            live_target: Arc::new(AtomicU64::new(0)),
            late: HashMap::new(),
            behind: false,
            crashed: Vec::new(),
            looks: None,
        };
        let p = Project::default();
        let score = Score::build(&p, &|_, _| None);
        let rig = s.wire(&p, &mut HashMap::new());
        let audio = AudioSide::new(link, Box::new(rig), Box::new(score), sample_rate, helpers);
        s.shape = s.shapes(&p);
        s.last = Some(p);
        (s, audio)
    }

    pub fn sample_rate(&self) -> f32 {
        self.sr
    }

    // ---- keeping up with the project ---------------------------------------

    /// Edits came faster than the audio thread could take them: call
    /// [`Studio::sync`] again soon.
    pub fn behind(&self) -> bool {
        self.behind
    }

    /// Let the next [`Studio::sync`] make every device anew: another song may
    /// use the same ids for something else, and nothing of the last one
    /// should ring on in it.
    pub fn forget(&mut self) {
        self.devices.clear();
        self.strips.clear();
        self.shape.clear();
        // The audio thread still has the old score and the old loop.
        self.behind = true;
        self.last = self.last.take().map(|p| Project { loop_on: p.loop_on, loop_range: p.loop_range, ..Default::default() });
    }

    /// Make the engine match `p`. Cheap when little changed; call it after
    /// every edit, undo and load. Problems are reported per device by
    /// [`Studio::error`]; everything else keeps playing.
    pub fn sync(&mut self, p: &Project) {
        self.collect();
        let last = self.last.take().unwrap_or_default();
        if !same_sound(&last, p) || self.behind {
            self.touch();
        }
        let stale = changed_samples(&last.samples, &p.samples);
        let mut fresh: HashMap<u64, Box<Engine>> = HashMap::new();
        let mut alive = HashSet::new();
        let behind = std::mem::take(&mut self.behind);
        let open = open(p);
        for t in p.all_tracks() {
            let same = stale.is_empty() && !behind && last.track(t.id).is_some_and(|o| Arc::ptr_eq(o, t));
            for d in t.devices() {
                alive.insert(d.id);
                if same && self.devices.contains_key(&d.id) {
                    continue;
                }
                self.sync_device(d, p, &stale, &mut fresh);
            }
            self.sync_strip(t, open[&t.id]);
        }

        let shape = self.shapes(p);
        if shape != self.shape || !fresh.is_empty() {
            let rig = self.wire(p, &mut fresh);
            self.push(Cmd::Rig(Box::new(rig)));
            self.shape = shape;
        }
        self.devices.retain(|id, _| alive.contains(id));
        // A device that lagged behind has its knobs only now.
        if score_changed(&last, p) || !stale.is_empty() || behind {
            let score = Score::build(p, &|dev, name| {
                let h = &self.devices.get(&dev)?.host;
                let slot = h.slot(name)?;
                let info = h.info().params.iter().find(|i| i.slot == slot)?;
                Some((slot, info.spec.clone()))
            });
            self.push(Cmd::Score(Box::new(score)));
        }
        if (last.loop_on, last.loop_range) != (p.loop_on, p.loop_range) {
            let l = p.loop_on.then_some((p.loop_range.0 as f64, p.loop_range.1 as f64));
            self.push(Cmd::Loop(l));
        }
        self.last = Some(p.clone());
    }

    fn sync_device(&mut self, d: &Device, p: &Project, stale: &HashSet<String>, fresh: &mut HashMap<u64, Box<Engine>>) {
        let Some(r) = self.devices.get_mut(&d.id) else {
            let mut opts = CompileOptions::new(self.sr, 1);
            opts.samples = p.samples.clone();
            let (made, error) = match Host::new(&d.patch, opts.clone(), d.voice) {
                Ok(x) => (Ok(x), None),
                Err(e) => (Host::new(&silent_patch(), opts, d.voice), Some(e.0)),
            };
            let Ok((host, mut engine)) = made else { return };
            engine.protect();
            for (k, v) in &d.params {
                host.set_param(k, *v);
            }
            fresh.insert(d.id, Box::new(engine));
            let run = Running { host, patch: d.patch.clone(), voice: d.voice, params: d.params.clone(), error, resample: false };
            self.devices.insert(d.id, run);
            return;
        };
        r.resample |= !stale.is_empty() && uses_samples(&d.patch, stale);
        r.host.set_samples(p.samples.clone(), r.resample);
        let another = !Arc::ptr_eq(&r.patch, &d.patch) || r.resample;
        if (another || r.voice != d.voice) && r.host.is_busy() {
            self.behind = true;
            return;
        }
        if another {
            r.resample = false;
            r.error = r.host.load_as(&d.patch, d.voice).err().map(|e| e.0);
            r.voice = d.voice;
            r.patch = d.patch.clone();
            // It may be another device altogether, whose knobs have the same
            // names.
            let knobs = r.host.info().params.iter().map(|i| (&i.spec.name, i.spec.default));
            for (k, default) in knobs {
                r.host.set_param(k, d.params.get(k).copied().unwrap_or(default));
            }
        }
        if r.voice != d.voice {
            r.voice = d.voice;
            if let Err(e) = r.host.set_voice_mode(&d.patch, d.voice) {
                r.error = Some(e.0);
            }
        }
        if r.params != d.params {
            for (k, v) in &d.params {
                if r.params.get(k) != Some(v) {
                    r.host.set_param(k, *v);
                }
            }
            // Knobs put back to default.
            for k in r.params.keys().filter(|k| !d.params.contains_key(*k)) {
                if let Some(i) = r.host.info().params.iter().find(|i| i.spec.name == *k) {
                    r.host.set_param(k, i.spec.default);
                }
            }
            r.params = d.params.clone();
        }
    }

    fn sync_strip(&mut self, t: &Track, (open, shut): (bool, u32)) {
        let s = self.strips.entry(t.id).or_insert_with(|| Arc::new(StripShared::new()));
        let gain = |db: f32| if db <= -60.0 { 0.0 } else { db_to_gain(db) };
        store(&s.gain, gain(t.strip.gain_db));
        store(&s.pan, t.strip.pan);
        store(&s.width, t.strip.width);
        s.audible.store(open, Ordering::Relaxed);
        s.shut.store(shut, Ordering::Relaxed);
        for (a, send) in s.sends.iter().zip(&t.sends) {
            store(a, gain(send.gain_db));
        }
    }

    fn shapes(&self, p: &Project) -> Vec<TrackShape> {
        p.all_tracks()
            .map(|t| TrackShape {
                id: t.id,
                instrument: t.instrument.is_some(),
                output: t.output,
                sends: t.sends.iter().map(|s| (s.to, s.pre)).collect(),
                devices: t
                    .devices()
                    .map(|d| (d.id, t.is_off(d), d.sidechain, self.devices.get(&d.id).map_or(0, |r| r.host.latency())))
                    .collect(),
            })
            .collect()
    }

    /// Build the audio graph: order the tracks, compensate latency.
    fn wire(&mut self, p: &Project, fresh: &mut HashMap<u64, Box<Engine>>) -> Rig {
        let tracks: Vec<&Arc<Track>> = p.all_tracks().collect();
        let index: HashMap<u64, usize> = tracks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
        let master = tracks.len() - 1;
        let hears = hears(&tracks, &index);
        let sides = side_chains(&tracks, &index, &hears);
        // Depth-first order; an edge that would close a loop is dropped.
        let mut order = Vec::new();
        let mut mark = vec![0u8; tracks.len()];
        let mut dropped = HashSet::new();
        fn visit(
            i: usize,
            hears: &[Vec<(usize, Option<usize>)>],
            sides: &[Vec<(u64, usize)>],
            mark: &mut [u8],
            dropped: &mut HashSet<(usize, usize)>,
            order: &mut Vec<usize>,
        ) {
            mark[i] = 1;
            for j in hears[i].iter().map(|h| h.0).chain(sides[i].iter().map(|s| s.1)) {
                match mark[j] {
                    0 => visit(j, hears, sides, mark, dropped, order),
                    1 => {
                        dropped.insert((i, j));
                    }
                    _ => {}
                }
            }
            mark[i] = 2;
            order.push(i);
        }
        // The master hears everything reachable; start from the others so
        // disconnected buses still run, and finish with the master.
        for i in (0..tracks.len()).filter(|&i| i != master) {
            if mark[i] == 0 {
                visit(i, &hears, &sides, &mut mark, &mut dropped, &mut order);
            }
        }
        visit(master, &hears, &sides, &mut mark, &mut dropped, &mut order);
        order.dedup();

        let mut job_of = vec![usize::MAX; tracks.len()];
        for (j, &i) in order.iter().enumerate() {
            job_of[i] = j;
        }
        let heard: Vec<Vec<_>> = (0..tracks.len())
            .map(|i| hears[i].iter().copied().filter(|h| !dropped.contains(&(i, h.0))).collect())
            .collect();
        // Side chains with the device's place in the chain, and by how much
        // the devices before it are late.
        let latency = |t: &Track, d: &Device| if t.is_off(d) { 0 } else { self.devices.get(&d.id).map_or(0, |r| r.host.latency()) };
        let keys: Vec<Vec<(u64, usize, usize)>> = (0..tracks.len())
            .map(|i| {
                let mut far = 0;
                let slots = tracks[i].devices().filter_map(|d| {
                    let before = far;
                    far += latency(tracks[i], d);
                    let from = sides[i].iter().find(|s| s.0 == d.id && !dropped.contains(&(i, s.1)) && s.1 != i)?;
                    Some((d.id, from.1, before))
                });
                slots.collect()
            })
            .collect();
        let own: Vec<usize> = tracks.iter().map(|t| t.devices().map(|d| latency(t, d)).sum()).collect();
        let on = |i: usize, id: u64| tracks[i].devices().any(|d| d.id == id && !tracks[i].is_off(d));

        // When the sound of a track arrives before its first device: as soon
        // as all that it hears is there, side chains included.
        let mut arrive = vec![0usize; tracks.len()];
        let mut late = vec![0usize; tracks.len()];
        for &i in &order {
            let inputs = heard[i].iter().map(|h| late[h.0]).max().unwrap_or(0);
            let sides = keys[i].iter().filter(|k| on(i, k.0)).map(|k| late[k.1].saturating_sub(k.2)).max().unwrap_or(0);
            arrive[i] = inputs.max(sides);
            if heard[i].is_empty() {
                // It makes its sound itself, block by block.
                arrive[i] = arrive[i].next_multiple_of(BLOCK);
            }
            late[i] = arrive[i] + own[i];
        }
        // Now as late as possible: who begins late needs no delay after it.
        // By whole blocks, so that they are cut as before.
        let mut need = vec![usize::MAX; tracks.len()];
        for &i in order.iter().rev() {
            if need[i] != usize::MAX {
                let more = need[i].saturating_sub(late[i]).min(MOST_WAIT.saturating_sub(arrive[i])) / BLOCK * BLOCK;
                arrive[i] += more;
                late[i] += more;
            }
            for h in &heard[i] {
                need[h.0] = need[h.0].min(arrive[i]);
            }
            for k in keys[i].iter().filter(|k| on(i, k.0)) {
                need[k.1] = need[k.1].min(arrive[i] + k.2);
            }
        }
        let mut rts = Vec::new();
        let mut deps = Vec::new();
        for &i in &order {
            let t = tracks[i];
            let source = |&(j, k): &(usize, Option<usize>)| Source::new(job_of[j], tracks[j].id, k, arrive[i] - late[j]);
            let sources = heard[i].iter().map(source).collect();
            let mut dep: Vec<usize> = heard[i].iter().map(|h| job_of[h.0]).collect();
            let mut far = arrive[i];
            let slots = t
                .devices()
                .map(|d| {
                    far += latency(t, d);
                    let side = keys[i].iter().find(|k| k.0 == d.id).map(|&(_, from, before)| {
                        let wait = (arrive[i] + before).saturating_sub(late[from]);
                        Side::new(job_of[from], tracks[from].id, wait)
                    });
                    dep.extend(side.as_ref().map(|s| s.job));
                    Slot::new(d.id, fresh.remove(&d.id), t.is_off(d), far, side)
                })
                .collect();
            dep.sort_unstable();
            dep.dedup();
            let shared = self.strips.entry(t.id).or_insert_with(|| Arc::new(StripShared::new())).clone();
            let sends = t.sends.iter().take(MAX_SENDS).map(|s| s.pre).collect();
            let wait = (arrive[i] / BLOCK * BLOCK).min(MOST_WAIT);
            let mut rt = TrackRt::new(t.id, shared, t.instrument.is_some(), slots, sources, sends, late[i]);
            rt.wait = wait;
            rts.push(rt);
            deps.push(dep);
        }
        self.late = tracks.iter().zip(&late).map(|(t, l)| (t.id, *l)).collect();
        Rig::new(rts, deps)
    }

    /// Something changes that is heard. Has to come before it does.
    fn touch(&self) {
        self.link.touched.fetch_add(1, Ordering::AcqRel);
    }

    fn push(&self, cmd: Cmd) {
        // The queue is far longer than anything we send between callbacks;
        // if the audio thread is gone there is nobody to tell.
        let _ = self.link.cmds.push(cmd);
    }

    /// Free what the audio thread is done with.
    pub fn collect(&mut self) {
        while self.link.trash.pop().is_some() {}
        for r in self.devices.values() {
            r.host.collect_garbage();
        }
        for s in self.strips.values() {
            let id = s.crashed.swap(0, Ordering::Acquire);
            if let Some(r) = self.devices.get_mut(&id) {
                r.error = Some("it ran into a bug of the program and is switched off until it is changed".into());
                self.crashed.push(id);
            }
        }
    }

    /// Devices that ran into a bug since the last call. They are left out,
    /// [`Studio::error`] says so, and an edit gives them another chance.
    pub fn crashed(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.crashed)
    }

    // ---- transport -----------------------------------------------------------

    pub fn play(&self) {
        self.play_after(0);
    }
    /// Count in: the metronome alone for `ticks`, then the song. Until then
    /// the position stands still.
    pub fn play_after(&self, ticks: Tick) {
        self.touch();
        self.push(Cmd::Play(ticks as f64));
    }
    /// Ticks until the song starts, while it is being counted in.
    pub fn counting(&self) -> Option<f64> {
        Some(load(&self.link.counting) as f64).filter(|t| *t > 0.0)
    }
    pub fn stop(&self) {
        self.touch();
        self.push(Cmd::Stop);
    }
    pub fn seek(&self, tick: Tick) {
        self.touch();
        self.push(Cmd::Seek(tick as f64));
        self.link.position.store((tick as f64).to_bits(), Ordering::Relaxed);
    }
    pub fn metronome(&self, on: bool) {
        self.touch();
        self.push(Cmd::Click(on));
    }
    /// While on and playing, live events are queued for [`Studio::recorded`].
    pub fn record(&self, on: bool) {
        self.touch();
        self.push(Cmd::Record(on));
    }
    /// Preview a sample outside the song; `None` stops it.
    pub fn audition(&self, sample: Option<Arc<Sample>>) {
        self.touch();
        self.push(Cmd::Audition(sample));
    }
    /// Stop everything that sounds, including tails.
    pub fn panic(&self) {
        self.touch();
        self.push(Cmd::Reset);
    }
    /// For players that work ahead: from now on [`Studio::position`], meters
    /// and scopes tell what is heard at `time`, on the clock given to
    /// [`AudioSide::set_clock`], rather than what was made last. Call it once
    /// per frame.
    pub fn look_at(&mut self, time: f64) {
        let last = self.looks.map(|l| l.1);
        let now = self.playing().then(|| self.link.trail.at(time)).flatten();
        self.looks = now.map(|n| (last.filter(|l| *l < n).map_or(n, |l| l + 1), n));
    }
    /// The number of the buffer that is shown, for
    /// [`Host::read_watch_at`] and [`Host::read_probe_at`].
    pub fn shown(&self) -> Option<u32> {
        self.looks.map(|l| l.1)
    }
    /// Song position in ticks.
    pub fn position(&self) -> f64 {
        if let Some((_, n)) = self.looks.filter(|_| self.playing()) {
            return self.link.trail.moment(n).place.tick;
        }
        f64::from_bits(self.link.position.load(Ordering::Relaxed))
    }
    pub fn playing(&self) -> bool {
        self.link.playing.load(Ordering::Acquire)
    }
    /// Fraction of the audio deadline in use.
    pub fn load(&self) -> f32 {
        load(&self.link.load)
    }
    /// Total latency compensation in samples.
    pub fn latency(&self) -> usize {
        self.track_latency(MASTER)
    }
    /// The same up to the output of one track.
    pub fn track_latency(&self, track: u64) -> usize {
        self.late.get(&track).copied().unwrap_or(0)
    }
    /// When the start of the song was heard, or would have been, on the clock
    /// of the sound card. `None` before anything was played.
    pub fn heard_from(&self) -> Option<f64> {
        Some(f64::from_bits(self.link.heard_from.load(Ordering::Relaxed))).filter(|t| !t.is_nan())
    }

    // ---- live playing --------------------------------------------------------

    pub fn live(&self, track: u64, ev: Event) {
        self.touch();
        self.push(Cmd::Live(track, ev));
    }
    /// The same to hear what is being edited: it isn't recorded.
    pub fn strike(&self, track: u64, ev: Event) {
        self.touch();
        self.push(Cmd::Strike(track, ev));
    }
    /// Track that [`LiveSender`]s play; 0 = none.
    pub fn set_live_target(&self, track: u64) {
        self.live_target.store(track, Ordering::Relaxed);
    }
    pub fn live_sender(&self) -> LiveSender {
        LiveSender { link: self.link.clone(), target: self.live_target.clone() }
    }
    /// Where a microphone puts its sound for the track that [`Studio::hear`] names.
    pub fn ear(&self) -> EarSender {
        EarSender { link: self.link.clone() }
    }
    /// An audio track that a microphone is heard through, with all its
    /// devices; 0 = none.
    pub fn hear(&self, track: u64) {
        self.link.ear.track.store(track, Ordering::Relaxed);
    }
    /// The speakers fed the microphone, so nobody is heard any more. Tells it once.
    pub fn howled(&self) -> bool {
        self.link.ear.howled.swap(false, Ordering::Relaxed)
    }
    pub fn recorded(&self) -> Vec<Recorded> {
        std::iter::from_fn(|| self.link.recorded.pop())
            .map(|(track, tick, event)| Recorded { track, tick, event })
            .collect()
    }

    /// Everything played live (MIDI, letter keys) since the last call,
    /// recording or not.
    pub fn heard(&self) -> Vec<Event> {
        std::iter::from_fn(|| self.link.heard.pop()).collect()
    }

    // ---- looking inside --------------------------------------------------------

    /// Levels of a track. Peaks reset on reading, so read once per frame.
    pub fn meter(&self, track: u64) -> Meter {
        let Some(s) = self.strips.get(&track) else { return Meter::default() };
        if let Some((from, to)) = self.looks {
            let [_, _, l, r, gain, pan] = s.past.get(to);
            let peak = |c: usize| (from..=to).rev().take(MOST_MISSED).map(|n| s.past.get(n)[c]).fold(0.0, f32::max);
            return Meter { peak: [peak(0), peak(1)], rms: [l, r], gain, pan };
        }
        Meter {
            peak: [0, 1].map(|c| f32::from_bits(s.peak[c].swap(0, Ordering::Relaxed))),
            rms: [0, 1].map(|c| load(&s.rms[c])),
            gain: load(&s.gain_now),
            pan: load(&s.pan_now),
        }
    }

    /// Choose the track shown by [`Studio::focus_scope`].
    pub fn focus(&self, track: u64) {
        self.push(Cmd::Focus(track));
    }
    /// Latest master output, oldest first, up to [`crate::rig::TAP_LEN`] samples.
    pub fn master_scope(&self, left: &mut [f32], right: &mut [f32]) {
        let head = self.looks.map(|(_, n)| self.link.trail.moment(n).head);
        read_tap(&self.link.master, head, left, right);
    }
    pub fn focus_scope(&self, left: &mut [f32], right: &mut [f32]) {
        let head = self.looks.map(|(_, n)| self.link.trail.moment(n).focus);
        read_tap(&self.link.focus, head, left, right);
    }

    /// Telemetry of watched chip `i` of a device, as it belongs to what is
    /// heard, see [`Studio::look_at`]; returns how many values there are.
    pub fn read_watch(&self, device: u64, i: usize, out: &mut [f32]) -> usize {
        let Some(h) = self.device(device) else {
            return 0;
        };
        match self.shown() {
            Some(n) => h.read_watch_at(i, n, out),
            None => h.read_watch(i, out),
        }
    }

    /// Samples of probe `i` of a device up to what is heard, see
    /// [`Studio::look_at`]; false if there is nothing to see.
    pub fn read_probe(&self, device: u64, i: usize, out: &mut [f32]) -> bool {
        match self.device(device) {
            Some(h) => h.read_probe_at(i, self.shown(), out),
            None => {
                out.fill(0.0);
                false
            }
        }
    }

    /// The running device: probes, telemetry, compile info.
    pub fn device(&self, id: u64) -> Option<&Host> {
        self.devices.get(&id).map(|r| &r.host)
    }
    pub fn device_mut(&mut self, id: u64) -> Option<&mut Host> {
        self.devices.get_mut(&id).map(|r| &mut r.host)
    }
    /// Why the device's current patch doesn't compile, if it doesn't. The
    /// last good version keeps playing.
    pub fn error(&self, id: u64) -> Option<&str> {
        self.devices.get(&id)?.error.as_deref()
    }
}

fn read_tap(t: &Tap, head: Option<u32>, left: &mut [f32], right: &mut [f32]) {
    t.read(head.unwrap_or_else(|| t.head.load(Ordering::Acquire)), left, right);
}

/// Would both sound the same, as far as can be told without looking closely?
fn same_sound(a: &Project, b: &Project) -> bool {
    let tracks = |p: &Project| p.all_tracks().map(Arc::as_ptr).collect::<Vec<_>>();
    tracks(a) == tracks(b)
        && a.tempo == b.tempo
        && a.signature == b.signature
        && (a.loop_on, a.loop_range) == (b.loop_on, b.loop_range)
        && a.samples.same(&b.samples)
}

/// Mute and solo: per track, is it open, and which of its ways out are shut
/// all the same (see [`StripShared::shut`])? Soloing a track keeps everything
/// open that it is heard through, and soloing a bus everything that feeds it.
/// A track that feeds it only by a send is heard only there.
pub(crate) fn open(p: &Project) -> HashMap<u64, (bool, u32)> {
    let soloed = p.tracks.iter().any(|t| t.strip.solo);
    let bus = |id: Option<u64>| id.filter(|id| p.track(*id).is_some_and(|b| b.kind == TrackKind::Bus));
    let ways = |t: &Track| -> Vec<u64> {
        let sends = t.sends.iter().take(MAX_SENDS).map(|s| Some(s.to));
        std::iter::once(t.output).chain(sends).filter_map(bus).collect()
    };
    let outputs: HashMap<u64, Option<u64>> = p.tracks.iter().map(|t| (t.id, bus(t.output))).collect();
    // Soloed, or played into a soloed bus.
    let within = |t: &Track| {
        let (mut at, mut left) = (Some(t.id), p.tracks.len());
        while let Some(id) = at.filter(|_| left > 0) {
            if p.track(id).is_some_and(|t| t.strip.solo) {
                return true;
            }
            (at, left) = (outputs.get(&id).copied().flatten(), left - 1);
        }
        false
    };
    let mut whole: HashSet<u64> = HashSet::new();
    let mut next: Vec<u64> = p.tracks.iter().filter(|t| soloed && within(t)).map(|t| t.id).collect();
    while let Some(id) = next.pop() {
        if whole.insert(id) {
            next.extend(p.track(id).map(|t| ways(t)).unwrap_or_default());
        }
    }
    // Buses from which something gets to a soloed one.
    let mut toward: HashSet<u64> = p.tracks.iter().filter(|t| t.kind == TrackKind::Bus && t.strip.solo).map(|t| t.id).collect();
    while let Some(t) = p.tracks.iter().find(|t| {
        t.kind == TrackKind::Bus && !toward.contains(&t.id) && ways(t).iter().any(|w| toward.contains(w))
    }) {
        toward.insert(t.id);
    }
    let returns: HashSet<u64> = p.tracks.iter().flat_map(|t| &t.sends).map(|s| s.to).collect();
    let one = |t: &Track| {
        if t.strip.mute {
            return (false, 0);
        }
        if !soloed || t.id == MASTER || whole.contains(&t.id) {
            return (true, 0);
        }
        let shut = |to: Option<u64>, bit: u32| if to.is_some_and(|b| toward.contains(&b)) { 0 } else { bit };
        let main = shut(t.output, MAIN);
        let (mut bits, mut some) = (main, main == 0);
        for (i, s) in t.sends.iter().take(MAX_SENDS).enumerate() {
            let bit = shut(Some(s.to), 1 << i);
            (bits, some) = (bits | bit, some || bit == 0);
        }
        match some {
            true => (true, bits),
            false => (t.kind == TrackKind::Bus && returns.contains(&t.id), 0),
        }
    };
    p.all_tracks().map(|t| (t.id, one(t))).collect()
}

fn changed_samples(a: &SamplePool, b: &SamplePool) -> HashSet<String> {
    let mut out = HashSet::new();
    if a.same(b) {
        return out;
    }
    for (name, s) in b.iter() {
        if !a.get(name).is_some_and(|o| Arc::ptr_eq(o, s)) {
            out.insert(name.clone());
        }
    }
    out.extend(a.iter().filter(|(n, _)| b.get(n).is_none()).map(|(n, _)| n.clone()));
    out
}

fn uses_samples(p: &Patch, names: &HashSet<String>) -> bool {
    p.nodes.iter().any(|n| match &n.kind {
        NodeKind::Prim(Prim::Kernel(k)) => {
            k.config.sample.as_ref().is_some_and(|s| names.contains(s))
                || k.config.zones.iter().any(|z| names.contains(&z.sample))
        }
        NodeKind::Sub(c) => uses_samples(c, names),
        _ => false,
    })
}

fn score_changed(a: &Project, b: &Project) -> bool {
    if a.tempo != b.tempo || a.signature != b.signature || a.tracks.len() != b.tracks.len() {
        return true;
    }
    a.all_tracks().zip(b.all_tracks()).any(|(a, b)| {
        !Arc::ptr_eq(a, b)
            && (a.id != b.id
                || a.automation != b.automation
                || a.clips.len() != b.clips.len()
                || a.clips.iter().zip(&b.clips).any(|(x, y)| !Arc::ptr_eq(x, y))
                // Lanes hold parameter slots, which can change with a patch.
                || (!b.automation.is_empty()
                    && a.devices().map(|d| (d.id, Arc::as_ptr(&d.patch))).ne(b.devices().map(|d| (d.id, Arc::as_ptr(&d.patch))))))
    })
}

/// Which tracks send their sound where: per track, what it hears as (from,
/// send index). The master comes last and hears what goes nowhere else.
type Hears = Vec<Vec<(usize, Option<usize>)>>;

fn hears(tracks: &[&Arc<Track>], index: &HashMap<u64, usize>) -> Hears {
    let master = tracks.len() - 1;
    let mut hears = vec![Vec::new(); tracks.len()];
    for (i, t) in tracks.iter().enumerate().take(master) {
        let to = t.output.and_then(|o| index.get(&o).copied()).filter(|&o| tracks[o].kind == TrackKind::Bus);
        hears[to.unwrap_or(master)].push((i, None));
        for (k, s) in t.sends.iter().enumerate().take(MAX_SENDS) {
            if let Some(&b) = index.get(&s.to).filter(|&&b| tracks[b].kind == TrackKind::Bus && b != i) {
                hears[b].push((i, Some(k)));
            }
        }
    }
    hears
}

/// Would `device` hear itself if its side chain listened to the track `from`?
/// Such a side chain stays silent.
pub fn side_chain_loops(p: &Project, device: u64, from: u64) -> bool {
    let tracks: Vec<&Arc<Track>> = p.all_tracks().collect();
    let index: HashMap<u64, usize> = tracks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
    let on = tracks.iter().position(|t| t.devices().any(|d| d.id == device));
    let (Some(on), Some(&from)) = (on, index.get(&from)) else { return false };
    let hears = hears(&tracks, &index);
    let mut all: Vec<Vec<usize>> = hears.iter().map(|h| h.iter().map(|x| x.0).collect()).collect();
    for (i, sides) in side_chains(&tracks, &index, &hears).into_iter().enumerate() {
        all[i].extend(sides.into_iter().filter(|s| s.0 != device).map(|s| s.1));
    }
    from == tracks.len() - 1 || is_heard_by(&all, on, from)
}

/// (device, track it listens to) for every track, without those that would
/// close a loop: they give way, not the tracks that are heard.
fn side_chains(
    tracks: &[&Arc<Track>],
    index: &HashMap<u64, usize>,
    hears: &Hears,
) -> Vec<Vec<(u64, usize)>> {
    let mut all: Vec<Vec<usize>> = hears.iter().map(|h| h.iter().map(|x| x.0).collect()).collect();
    let mut out = vec![Vec::new(); tracks.len()];
    // The master hears everything, also what goes round in a ring that never
    // gets there.
    let master = tracks.len() - 1;
    for (i, t) in tracks.iter().enumerate() {
        for d in t.devices() {
            let from = d.sidechain.and_then(|s| index.get(&s).copied());
            if let Some(from) = from.filter(|&f| f != master && !is_heard_by(&all, i, f)) {
                all[i].push(from);
                out[i].push((d.id, from));
            }
        }
    }
    out
}

/// Does what `a` plays arrive at `b`, directly or through others?
fn is_heard_by(hears: &[Vec<usize>], a: usize, b: usize) -> bool {
    let (mut seen, mut next) = (vec![false; hears.len()], vec![b]);
    while let Some(i) = next.pop() {
        if i == a {
            return true;
        }
        if !std::mem::replace(&mut seen[i], true) {
            next.extend(&hears[i]);
        }
    }
    false
}
