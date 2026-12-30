//! Offline bounce through the same rig that plays live.

use std::io::BufWriter;
use std::path::{Path, PathBuf};

use innards_dsp::words::{plain, plain_wav};
use innards_host::fs::{self, File};
use innards_host::time::Instant;

use crate::model::{MASTER, Project, Tick};
use crate::rig::AudioSide;
use crate::studio::Studio;

#[derive(Clone, Debug)]
pub struct RenderOptions {
    pub sample_rate: f32,
    /// Range in ticks; `None` = whole song. If somebody has set its end
    /// ([`Project::ends_at`]), there is no tail after that.
    pub range: Option<(Tick, Tick)>,
    /// Longest tail after the end, in seconds; stops earlier once silent, and
    /// fades out if something still sounds then.
    pub tail: f32,
    /// Also collect every track's post-fader output.
    pub stems: bool,
    /// In a browser there are none for this.
    pub helpers: usize,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self { sample_rate: 48_000.0, range: None, tail: 6.0, stems: false, helpers: 3 }
    }
}

/// A song in memory.
#[derive(Default)]
pub struct Rendered {
    pub sample_rate: f32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    /// (track id, left, right), as long as the mix and in time with it.
    pub stems: Vec<(u64, Vec<f32>, Vec<f32>)>,
    /// Devices whose patch failed to compile: (device id, why).
    pub errors: Vec<(u64, String)>,
    /// Wall-clock seconds spent.
    pub took: f32,
}

/// What a piece of rendered sound belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Mix,
    /// The track with this id.
    Stem(u64),
}

/// How [`render_into`] went.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// Length of every part.
    pub frames: usize,
    /// `progress` asked to stop before the end.
    pub stopped: bool,
    pub errors: Vec<(u64, String)>,
    pub took: f32,
}

/// Seconds in which a tail without end fades out.
const MOST_FADE: f32 = 4.0;
/// And one that is cut off in the middle of the music.
const NO_CLICK: f32 = 0.02;

/// Render a project into memory. `progress` receives 0..=1 and may return
/// `false` to stop early.
pub fn render(p: &Project, o: &RenderOptions, progress: impl FnMut(f32) -> bool) -> Rendered {
    let stems = if o.stems { p.tracks.iter().map(|t| (t.id, Vec::new(), Vec::new())).collect() } else { Vec::new() };
    let mut out = Rendered { sample_rate: o.sample_rate, stems, ..Default::default() };
    let done = render_into(p, o, progress, |part, l, r| {
        out.add(part, l, r);
        Ok(())
    });
    // Memory never refuses.
    let done = done.unwrap_or_default();
    (out.errors, out.took) = (done.errors, done.took);
    out
}

/// One part of the render on its way out.
struct Lane {
    part: Part,
    /// Frames still to be left out at the start, since it comes late.
    late: usize,
    /// Rendered and not yet passed on.
    wait: [Vec<f32>; 2],
    sent: usize,
}

impl Lane {
    fn push(&mut self, x: Option<[&[f32]; 2]>, n: usize) {
        let skip = self.late.min(n);
        self.late -= skip;
        for (c, w) in self.wait.iter_mut().enumerate() {
            match x {
                Some(x) => w.extend_from_slice(&x[c][skip..n]),
                None => w.resize(w.len() + n - skip, 0.0),
            }
        }
    }

    /// Pass on everything before frame `to`.
    fn send(&mut self, to: usize, sink: &mut Sink) -> Result<(), String> {
        let n = to.saturating_sub(self.sent);
        if n == 0 {
            return Ok(());
        }
        let [l, r] = &mut self.wait;
        for x in [&mut *l, &mut *r] {
            x.resize(x.len().max(n), 0.0);
        }
        sink(self.part, &l[..n], &r[..n])?;
        l.drain(..n);
        r.drain(..n);
        self.sent += n;
        Ok(())
    }

    /// Fade out towards frame `end` over `n` frames.
    fn fade(&mut self, end: usize, n: usize) {
        for x in &mut self.wait {
            for (i, y) in x.iter_mut().enumerate() {
                let left = end.saturating_sub(self.sent + i + 1);
                *y *= (left as f32 / n.max(1) as f32).min(1.0);
            }
        }
    }
}

type Sink<'a> = dyn FnMut(Part, &[f32], &[f32]) -> Result<(), String> + 'a;

/// Render a project piece by piece: `sink` gets all parts in turns, each from
/// its start to its end, and nothing is kept longer than needed. An error of
/// `sink` ends it.
pub fn render_into(
    p: &Project,
    o: &RenderOptions,
    mut progress: impl FnMut(f32) -> bool,
    mut sink: impl FnMut(Part, &[f32], &[f32]) -> Result<(), String>,
) -> Result<Outcome, String> {
    let mut r = Rendering::new(p, o);
    loop {
        if let Some(done) = r.go_on(&mut progress, &mut sink)? {
            return Ok(done);
        }
    }
}

/// Frames rendered in one go.
const N: usize = 512;

/// [`render_into`] in small steps, for whoever has other things to do in
/// between.
pub struct Rendering {
    studio: Studio,
    audio: AudioSide,
    lanes: Vec<Lane>,
    sample_rate: f64,
    /// Frames of the song itself, of everything, and to be left out first.
    body: usize,
    total: usize,
    skip: usize,
    /// If it sounds until the very end it fades out there. Nobody knows until
    /// then, so this much waits.
    fade: usize,
    at: usize,
    quiet: usize,
    /// So much silence is the end: more than between any two echoes.
    pause: usize,
    stopped: bool,
    done: Outcome,
    started: Instant,
}

impl Rendering {
    pub fn new(p: &Project, o: &RenderOptions) -> Self {
        let started = Instant::now();
        let mut p = p.clone();
        p.loop_on = false;
        let (mut studio, audio) = Studio::new(o.sample_rate, if innards_host::WEB { 0 } else { o.helpers });
        studio.sync(&p);
        let errors = p
            .all_tracks()
            .flat_map(|t| t.devices())
            .filter_map(|d| studio.error(d.id).map(|e| (d.id, e.to_string())))
            .collect();

        let (from, to) = o.range.unwrap_or((0, p.finish()));
        let map = p.tempo_map();
        let sr = o.sample_rate as f64;
        let body = ((map.seconds(to as f64) - map.seconds(from as f64)).max(0.0) * sr).ceil() as usize;
        // Time to ring out: after the end, or before one that somebody has set.
        let set = o.range.is_none() && p.ends_at.is_some();
        let tail = if set { 0 } else { (o.tail.max(0.0) as f64 * sr) as usize };
        let ring = if set { (map.seconds(to as f64) - map.seconds(p.end() as f64)).max(NO_CLICK as f64 * 2.0) as f32 } else { o.tail };
        let skip = studio.latency();
        let doze = p.all_tracks().flat_map(|t| t.devices()).filter_map(|d| studio.device(d.id)).map(|h| h.info().doze);
        let pause = (doze.fold(0.5, f32::max).min(10.0) as f64 * sr) as usize;
        let total = body + tail + skip;
        let fade = (((ring * 0.5).min(MOST_FADE) * o.sample_rate) as usize).min(total - skip);

        let lane = |part, late| Lane { part, late, wait: Default::default(), sent: 0 };
        let mut lanes = vec![lane(Part::Mix, skip)];
        if o.stems {
            lanes.extend(p.tracks.iter().map(|t| lane(Part::Stem(t.id), studio.track_latency(t.id))));
        }
        studio.seek(from);
        studio.play();
        let done = Outcome { errors, ..Default::default() };
        Self { studio, audio, lanes, sample_rate: sr, body, total, skip, fade, at: 0, quiet: 0, pause, stopped: false, done, started }
    }

    /// Render the next piece. When there is none left, tells how it went.
    pub fn go_on(
        &mut self,
        mut progress: impl FnMut(f32) -> bool,
        mut sink: impl FnMut(Part, &[f32], &[f32]) -> Result<(), String>,
    ) -> Result<Option<Outcome>, String> {
        if self.at < self.total && self.piece(&mut progress, &mut sink)? {
            return Ok(None);
        }
        self.done.frames = if self.done.stopped { self.at.saturating_sub(self.skip) } else { self.end() };
        // Whatever had its end before needs none.
        let fades = self.at >= self.total && (self.quiet as f64) < 0.05 * self.sample_rate;
        for lane in &mut self.lanes {
            if fades {
                lane.fade(self.done.frames, self.fade);
            }
            lane.send(self.done.frames, &mut sink)?;
        }
        progress(1.0);
        self.done.took = self.started.elapsed().as_secs_f32();
        Ok(Some(std::mem::take(&mut self.done)))
    }

    /// Where it ends if nothing more is heard.
    fn end(&self) -> usize {
        let made = self.at.saturating_sub(self.skip);
        let heard = self.at.saturating_sub(self.quiet + self.skip);
        (heard + (0.5 * self.sample_rate) as usize).max(self.body).min(made)
    }

    /// Returns false if it was the last one.
    fn piece(&mut self, progress: &mut impl FnMut(f32) -> bool, sink: &mut Sink) -> Result<bool, String> {
        // Stop the transport exactly at the end, so nothing after a partial
        // range plays into the tail.
        if self.at >= self.body && !self.stopped {
            self.studio.stop();
            self.stopped = true;
        }
        let (mut l, mut r) = ([0.0f32; N], [0.0f32; N]);
        let n = if self.at < self.body { N.min(self.body - self.at) } else { N.min(self.total - self.at) };
        self.audio.process(&mut l[..n], &mut r[..n]);
        // As it comes from the master, before what a sound card can't play is
        // cut off: that is how anybody can tell that it is too loud.
        if let Some(x) = self.audio.track_output(MASTER) {
            for (to, from) in [&mut l, &mut r].into_iter().zip(x) {
                to[..n].iter_mut().zip(from).for_each(|(y, x)| *y = if x.is_nan() { 0.0 } else { *x });
            }
        }
        self.at += n;
        let sure = self.total - self.skip - self.fade;
        for lane in &mut self.lanes {
            match lane.part {
                Part::Mix => lane.push(Some([&l, &r]), n),
                Part::Stem(id) => lane.push(self.audio.track_output(id), n),
            }
        }
        let loud = l[..n].iter().chain(&r[..n]).any(|x| x.abs() > 2e-5);
        self.quiet = if loud { 0 } else { self.quiet + n };
        // Silence at the end is held back: either an echo ends it, or nothing
        // of it is wanted but a moment.
        let to = self.at.saturating_sub(self.skip).min(sure).min(self.end());
        for lane in &mut self.lanes {
            lane.send(to, sink)?;
        }
        if self.at > self.body + self.skip && self.quiet > self.pause {
            return Ok(false);
        }
        if self.at.is_multiple_of(N * 64) && !progress(self.at as f32 / self.total as f32) {
            self.done.stopped = true;
            return Ok(false);
        }
        self.studio.collect();
        Ok(true)
    }
}

impl Rendered {
    /// Append a piece of a part.
    pub fn add(&mut self, part: Part, l: &[f32], r: &[f32]) {
        let (left, right) = match part {
            Part::Mix => (&mut self.left, &mut self.right),
            Part::Stem(id) => match self.stems.iter_mut().find(|s| s.0 == id) {
                Some((_, left, right)) => (left, right),
                None => return,
            },
        };
        left.extend_from_slice(l);
        right.extend_from_slice(r);
    }

    /// Loudest sample; above 1 a file can't hold it.
    pub fn peak(&self) -> f32 {
        self.left.iter().chain(&self.right).fold(0.0, |m, x| m.max(x.abs()))
    }

    pub fn seconds(&self) -> f32 {
        self.left.len() as f32 / self.sample_rate
    }

    /// 24-bit stereo WAV. Louder than 1 it is cut off there.
    pub fn save_wav(&self, path: &Path) -> Result<(), String> {
        crate::file::replace(path, |tmp| {
            let mut w = Wav::create(tmp, self.sample_rate, false)?;
            w.write(&self.left, &self.right)?;
            w.finish()
        })
    }
}

/// A stereo WAV file being written, with 24 bits or in floating point.
struct Wav(hound::WavWriter<BufWriter<File>>);

impl Wav {
    fn create(path: &Path, sample_rate: f32, float: bool) -> Result<Self, String> {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: sample_rate as u32,
            bits_per_sample: if float { 32 } else { 24 },
            sample_format: if float { hound::SampleFormat::Float } else { hound::SampleFormat::Int },
        };
        let file = File::create(path).map_err(|e| plain(&e))?;
        hound::WavWriter::new(BufWriter::new(file), spec).map(Self).map_err(plain_wav)
    }

    fn write(&mut self, left: &[f32], right: &[f32]) -> Result<(), String> {
        let float = self.0.spec().sample_format == hound::SampleFormat::Float;
        if (self.0.duration() as u64 + left.len() as u64) * if float { 8 } else { 6 } > innards_dsp::MOST_WAV {
            return Err("the song is too long for a WAV file, which can have 4 GB".into());
        }
        for x in left.iter().zip(right).flat_map(|(l, r)| [l, r]) {
            let put = if float { self.0.write_sample(*x) } else { self.0.write_sample((x.clamp(-1.0, 1.0) * 8_388_607.0) as i32) };
            put.map_err(plain_wav)?;
        }
        Ok(())
    }

    fn finish(self) -> Result<(), String> {
        self.0.finalize().map_err(plain_wav)
    }
}

/// Audio files that appear all at once when they are finished, or not at all:
/// until then they have other names, and dropping this removes them.
pub struct Files {
    parts: Vec<(Part, Wav)>,
    /// Where the files are now, and where they go.
    mix: (PathBuf, PathBuf),
    stems: Option<(PathBuf, PathBuf)>,
    /// Loudest sample of the mix so far; above 1 a file can't hold it.
    pub peak: f32,
}

impl Files {
    /// The mix goes to the file `mix`, and one file per track to the folder
    /// `stems`. Those are in floating point: a track may well be louder than
    /// 1 while the master holds the mix down.
    pub fn create(p: &Project, sample_rate: f32, mix: &Path, stems: Option<&Path>) -> Result<Self, String> {
        let aside = |path: &Path| {
            let mut name = path.as_os_str().to_owned();
            name.push(format!(".{}.tmp", innards_host::process_id()));
            PathBuf::from(name)
        };
        let both = |path: &Path| (aside(path), path.to_path_buf());
        let mut f = Self { parts: Vec::new(), mix: both(mix), stems: stems.map(both), peak: 0.0 };
        f.parts.push((Part::Mix, Wav::create(&f.mix.0, sample_rate, false)?));
        if let Some((dir, _)) = &f.stems {
            fs::create_dir_all(dir).map_err(|e| plain(&e))?;
            for (i, t) in p.tracks.iter().enumerate() {
                let mut name = innards_host::file_name(&t.name);
                name.truncate(name.floor_char_boundary(100));
                let wav = Wav::create(&dir.join(format!("{:02} {name}.wav", i + 1)), sample_rate, true)?;
                f.parts.push((Part::Stem(t.id), wav));
            }
        }
        Ok(f)
    }

    /// Append a piece of a part.
    pub fn add(&mut self, part: Part, l: &[f32], r: &[f32]) -> Result<(), String> {
        if part == Part::Mix {
            self.peak = l.iter().chain(r).fold(self.peak, |m, x| m.max(x.abs()));
        }
        match self.parts.iter_mut().find(|x| x.0 == part) {
            Some((_, wav)) => wav.write(l, r),
            None => Ok(()),
        }
    }

    /// Put the finished files where they belong, in place of older ones.
    pub fn finish(mut self) -> Result<(), String> {
        for (_, wav) in self.parts.drain(..) {
            wav.finish()?;
        }
        let put = |from: &Path, to: &Path| fs::settle(from).and_then(|_| fs::rename(from, to));
        let all = || {
            if let Some((from, to)) = &self.stems {
                fs::create_dir_all(to)?;
                for file in fs::read_dir(from)? {
                    let file = file?;
                    put(&file.path(), &to.join(file.file_name()))?;
                }
            }
            put(&self.mix.0, &self.mix.1)
        };
        all().map_err(|e: std::io::Error| plain(&e))
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        self.parts.clear();
        let _ = fs::remove_file(&self.mix.0);
        if let Some((dir, _)) = &self.stems {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::model::*;

    /// Two tracks with a second of sound each.
    fn song() -> Project {
        let mut p = Project::new("t", 120.0);
        for i in 0..2 {
            let name = format!("take {i}");
            p.samples.insert(name.clone(), Arc::new(innards_dsp::Sample::mono(&name, 48_000.0, vec![0.25; 48_000])));
            let t = p.add_track("a/b", TrackKind::Audio, 0.0);
            let id = p.fresh_id();
            let content = Content::Audio(AudioClip { sample: name, ..Default::default() });
            p.track_mut(t).unwrap().clips.push(Arc::new(Clip { id, len: 2 * PPQ, content, ..Default::default() }));
        }
        p
    }

    fn all(dir: &Path) -> Vec<String> {
        fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
                out.push(e.strip_prefix(root).unwrap().display().to_string().replace('\\', "/"));
                if e.is_dir() {
                    walk(&e, root, out);
                }
            }
        }
        let mut v = Vec::new();
        walk(dir, dir, &mut v);
        v.sort();
        v
    }

    #[test]
    fn files_appear_when_they_are_finished_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("innards-bounce-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (p, wav, stems) = (song(), dir.join("x.wav"), dir.join("x.stems"));
        let o = RenderOptions { stems: true, helpers: 0, tail: 0.5, ..Default::default() };
        let export = |on: bool| {
            let mut f = Files::create(&p, o.sample_rate, &wav, Some(&stems)).unwrap();
            let r = render_into(&p, &o, |_| on, |part, l, r| f.add(part, l, r)).unwrap();
            // While it is made, nothing has its final name.
            assert!(!wav.exists() || !on);
            if r.stopped { None } else { f.finish().ok().map(|_| r) }
        };
        assert!(export(false).is_none());
        assert_eq!(all(&dir), Vec::<String>::new());
        let r = export(true).unwrap();
        let names = ["x.stems", "x.stems/01 a-b.wav", "x.stems/02 a-b.wav", "x.wav"];
        assert_eq!(all(&dir), names);
        // The same as in memory, and stopping another one leaves it alone.
        let whole = render(&p, &o, |_| true);
        assert_eq!(whole.left.len(), r.frames);
        assert!(export(false).is_none());
        assert_eq!(all(&dir), names);
        let read = |name: &str| innards_dsp::Sample::load_wav(&dir.join(name)).unwrap();
        for (name, x) in [("x.wav", &whole.left), ("x.stems/02 a-b.wav", &whole.stems[1].1)] {
            let s = read(name);
            assert_eq!(s.len(), x.len(), "{name}");
            assert!(s.left().iter().zip(x).all(|(a, b)| (a - b).abs() < 1e-5), "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stems_do_not_pile_up_in_memory() {
        let p = song();
        let o = RenderOptions { stems: true, helpers: 0, tail: 0.0, ..Default::default() };
        let (mut most, mut sum) = (0, 0);
        let r = render_into(&p, &o, |_| true, |part, l, _| {
            most = most.max(l.len());
            sum += if part == Part::Mix { 0 } else { l.len() };
            Ok(())
        });
        assert_eq!(sum, 2 * r.unwrap().frames);
        assert!(most <= 512, "{most} frames at once");
        // A full disk ends it.
        assert!(render_into(&p, &o, |_| true, |_, _, _| Err("full".into())).is_err());
    }

    /// A hit in the song's last moment, through an echo that repeats it
    /// `every` so many seconds.
    fn echoed(every: f32) -> Project {
        let mut p = Project::new("t", 120.0);
        let mut b = innards_engine::PatchBuilder::new("echo");
        let [l, r] = ["left", "right"].map(|n| b.input(n));
        let time = b.konst(every);
        for (n, x) in [("left", l), ("right", r)] {
            let y = b.kernel(n, "delay", Default::default(), &[("in", x), ("time", time)]).first();
            let y = b.add(x, y);
            b.output(n, y);
        }
        let echo = b.build();
        p.samples.insert("hit", Arc::new(innards_dsp::Sample::mono("hit", 48_000.0, vec![0.5; 2400])));
        for _ in 0..2 {
            let t = p.add_track("a", TrackKind::Audio, 0.0);
            p.add_insert(t, &echo);
            let id = p.fresh_id();
            let content = Content::Audio(AudioClip { sample: "hit".into(), ..Default::default() });
            p.track_mut(t).unwrap().clips.push(Arc::new(Clip { id, start: 0, len: PPQ / 10, content, ..Default::default() }));
        }
        p
    }

    #[test]
    fn slow_echoes_are_waited_for_and_silence_is_not_kept() {
        let r = render(&echoed(2.0), &RenderOptions { tail: 30.0, stems: true, ..Default::default() }, |_| true);
        assert!(r.left[2 * 48_000 + 1000] > 0.5, "the echo is there");
        // Half a second more than the echo, for all parts.
        assert!(r.left.len().abs_diff((2.55 * 48_000.0) as usize) < 1024, "{}", r.left.len());
        assert!(r.stems.iter().all(|s| s.1.len() == r.left.len()));
        // Nothing fades where the tail may last no longer.
        let r = render(&echoed(2.0), &RenderOptions { tail: 2.2, ..Default::default() }, |_| true);
        assert!(r.left[2 * 48_000 + 2000] > 0.9 * r.left[2000]);
    }

    #[test]
    fn what_is_too_loud_is_told_and_whole_in_the_stems() {
        let mut p = echoed(0.5);
        for t in [p.tracks[0].id, p.tracks[1].id] {
            p.track_mut(t).unwrap().strip.gain_db = 12.0;
        }
        let dir = std::env::temp_dir().join(format!("innards-loud-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (wav, stems) = (dir.join("x.wav"), dir.join("x.stems"));
        let o = RenderOptions { stems: true, helpers: 0, ..Default::default() };
        let mut f = Files::create(&p, o.sample_rate, &wav, Some(&stems)).unwrap();
        render_into(&p, &o, |_| true, |part, l, r| f.add(part, l, r)).unwrap();
        assert!((f.peak - 4.0).abs() < 0.1, "{}", f.peak);
        f.finish().unwrap();
        let most = |p: &Path| innards_dsp::Sample::load_wav(p).unwrap().left().iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!((most(&stems.join("01 a.wav")) - 2.0).abs() < 0.05);
        assert!(most(&wav) <= 1.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Where somebody has set the end it is, to the sample, and what still
    /// sounds there has faded out.
    #[test]
    fn a_song_ends_where_it_is_told_to() {
        let mut p = echoed(2.0);
        let last = p.end();
        let map = p.tempo_map();
        let long = |t: Tick| (map.seconds(t as f64) * 48_000.0).ceil() as usize;
        let make = |p: &Project| render(p, &RenderOptions { tail: 30.0, stems: true, ..Default::default() }, |_| true);
        let loud = |x: &[f32]| x.iter().fold(0.0f32, |m, y| m.max(y.abs()));
        for ends in [last + 4 * crate::PPQ, last + 90 * crate::PPQ, last / 2] {
            p.ends_at = Some(ends);
            let r = make(&p);
            assert_eq!(r.left.len(), long(ends));
            assert!(r.stems.iter().all(|s| s.1.len() == long(ends)));
            assert!(loud(&r.left[long(ends) - 8..]) < 0.02, "a click at {ends}");
        }
        // A part of the song goes by its own end.
        let o = RenderOptions { tail: 0.0, range: Some((0, last)), ..Default::default() };
        assert_eq!(render(&p, &o, |_| true).left.len(), long(last));
    }
}
