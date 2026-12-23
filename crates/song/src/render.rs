//! Offline bounce through the same rig that plays live.

use std::path::Path;

use crate::model::{Project, Tick};
use crate::studio::Studio;

#[derive(Clone, Debug)]
pub struct RenderOptions {
    pub sample_rate: f32,
    /// Range in ticks; `None` = whole song.
    pub range: Option<(Tick, Tick)>,
    /// Longest tail after the end, in seconds; stops earlier once silent, and
    /// fades out if something still sounds then.
    pub tail: f32,
    /// Also collect every track's post-fader output.
    pub stems: bool,
    pub helpers: usize,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self { sample_rate: 48_000.0, range: None, tail: 6.0, stems: false, helpers: 3 }
    }
}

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

/// Seconds in which a tail without end fades out.
const MOST_FADE: f32 = 4.0;

/// Render a project. `progress` receives 0..=1 and may return `false` to
/// stop early.
pub fn render(p: &Project, o: &RenderOptions, mut progress: impl FnMut(f32) -> bool) -> Rendered {
    let started = std::time::Instant::now();
    let mut p = p.clone();
    p.loop_on = false;
    let (mut studio, mut audio) = Studio::new(o.sample_rate, o.helpers);
    studio.sync(&p);
    let errors = p
        .all_tracks()
        .flat_map(|t| t.devices())
        .filter_map(|d| studio.error(d.id).map(|e| (d.id, e.to_string())))
        .collect();

    let (from, to) = o.range.unwrap_or((0, p.end()));
    let map = p.tempo_map();
    let sr = o.sample_rate as f64;
    let body = ((map.seconds(to as f64) - map.seconds(from as f64)).max(0.0) * sr).ceil() as usize;
    let tail = (o.tail.max(0.0) as f64 * sr) as usize;
    let skip = studio.latency();
    let total = body + tail + skip;

    studio.seek(from);
    studio.play();
    let mut out = Rendered {
        sample_rate: o.sample_rate,
        left: Vec::with_capacity(total),
        right: Vec::with_capacity(total),
        stems: if o.stems { p.tracks.iter().map(|t| (t.id, Vec::new(), Vec::new())).collect() } else { Vec::new() },
        errors,
        took: 0.0,
    };
    const N: usize = 512;
    let (mut l, mut r) = ([0.0f32; N], [0.0f32; N]);
    let (mut at, mut quiet, mut stopped) = (0usize, 0usize, false);
    while at < total {
        // Stop the transport exactly at the end, so nothing after a partial
        // range plays into the tail.
        if at >= body && !stopped {
            studio.stop();
            stopped = true;
        }
        let n = if at < body { N.min(body - at) } else { N.min(total - at) };
        audio.process(&mut l[..n], &mut r[..n]);
        out.left.extend_from_slice(&l[..n]);
        out.right.extend_from_slice(&r[..n]);
        for (id, sl, sr) in &mut out.stems {
            if let Some([a, b]) = audio.track_output(*id) {
                sl.extend_from_slice(&a[..n]);
                sr.extend_from_slice(&b[..n]);
            }
        }
        at += n;
        let loud = l[..n].iter().chain(&r[..n]).any(|x| x.abs() > 2e-5);
        quiet = if loud { 0 } else { quiet + n };
        if at > body + skip && quiet as f64 > 0.5 * sr {
            break;
        }
        if at.is_multiple_of(N * 64) && !progress(at as f32 / total as f32) {
            break;
        }
        studio.collect();
    }
    out.left.drain(..skip.min(out.left.len()));
    out.right.drain(..skip.min(out.right.len()));
    for (id, l, r) in &mut out.stems {
        for x in [l, r] {
            x.drain(..studio.track_latency(*id).min(x.len()));
            x.resize(out.left.len(), 0.0);
        }
    }
    if at >= total {
        out.fade((o.tail * 0.5).min(MOST_FADE));
    }
    progress(1.0);
    out.took = started.elapsed().as_secs_f32();
    out
}

impl Rendered {
    fn fade(&mut self, seconds: f32) {
        let stems = self.stems.iter_mut().flat_map(|(_, l, r)| [l, r]);
        for x in [&mut self.left, &mut self.right].into_iter().chain(stems) {
            let n = ((seconds * self.sample_rate) as usize).min(x.len());
            for (i, y) in x.iter_mut().rev().take(n).enumerate() {
                *y *= i as f32 / n as f32;
            }
        }
    }

    /// Loudest sample; above 1 a file can't hold it.
    pub fn peak(&self) -> f32 {
        self.left.iter().chain(&self.right).fold(0.0, |m, x| m.max(x.abs()))
    }

    pub fn seconds(&self) -> f32 {
        self.left.len() as f32 / self.sample_rate
    }

    /// 24-bit stereo WAV.
    pub fn save_wav(&self, path: &Path) -> Result<(), String> {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: self.sample_rate as u32,
            bits_per_sample: 24,
            sample_format: hound::SampleFormat::Int,
        };
        let write = |tmp: &Path| {
            let mut w = hound::WavWriter::create(tmp, spec)?;
            for (l, r) in self.left.iter().zip(&self.right) {
                for x in [l, r] {
                    w.write_sample((x.clamp(-1.0, 1.0) * 8_388_607.0) as i32)?;
                }
            }
            w.finalize()
        };
        crate::file::replace(path, |tmp| write(tmp).map_err(|e: hound::Error| e.to_string()))
    }
}
