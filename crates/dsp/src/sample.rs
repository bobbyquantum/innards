//! Recorded or generated audio, immutable once shared.

use std::io::{BufReader, BufWriter, Read, Seek, Write};
use std::path::Path;

use innards_host::fs::File;

use crate::words::{plain, plain_wav};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sample {
    pub name: String,
    pub sample_rate: f32,
    /// 1 or 2 channels of equal length.
    pub channels: Vec<Vec<f32>>,
    /// Note at which it sounds natural.
    pub root: f32,
    /// Loop region in frames.
    pub loop_points: Option<(usize, usize)>,
    /// Slice start positions in frames, ascending.
    pub slices: Vec<usize>,
    /// Tempo, if it is a rhythmic loop.
    pub bpm: Option<f32>,
}

/// Bytes of sound a WAV file can hold: its header counts with 32 bits. The
/// writer doesn't notice when it gets more, and the file is broken.
pub const MOST_WAV: u64 = u32::MAX as u64 - 4096;

impl Sample {
    pub fn mono(name: &str, sample_rate: f32, data: Vec<f32>) -> Self {
        Self {
            name: name.into(),
            sample_rate,
            channels: vec![data],
            root: 60.0,
            ..Default::default()
        }
    }
    pub fn stereo(name: &str, sample_rate: f32, l: Vec<f32>, r: Vec<f32>) -> Self {
        assert_eq!(l.len(), r.len());
        Self {
            name: name.into(),
            sample_rate,
            channels: vec![l, r],
            root: 60.0,
            ..Default::default()
        }
    }
    pub fn len(&self) -> usize {
        self.channels.first().map_or(0, |c| c.len())
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn seconds(&self) -> f32 {
        self.len() as f32 / self.sample_rate.max(1.0)
    }
    /// Left, or the mono channel.
    pub fn left(&self) -> &[f32] {
        self.channels.first().map_or(&[], |c| c)
    }
    /// Right, or the mono channel.
    pub fn right(&self) -> &[f32] {
        self.channels.get(1).or(self.channels.first()).map_or(&[], |c| c)
    }
    pub fn peak(&self) -> f32 {
        self.channels.iter().flatten().fold(0.0, |m, x| m.max(x.abs()))
    }

    /// (min, max) per column over a frame range, for waveform drawing.
    pub fn overview(&self, from: usize, to: usize, columns: usize) -> Vec<(f32, f32)> {
        let to = to.min(self.len());
        let from = from.min(to);
        let span = (to - from) as f64 / columns.max(1) as f64;
        (0..columns)
            .map(|c| {
                let a = from + (c as f64 * span) as usize;
                let b = (from + ((c + 1) as f64 * span) as usize).clamp(a + 1, to.max(a + 1));
                self.channels.iter().fold((0.0f32, 0.0f32), |acc, ch| {
                    ch[a.min(ch.len())..b.min(ch.len())]
                        .iter()
                        .fold(acc, |(lo, hi), &x| (lo.min(x), hi.max(x)))
                })
            })
            .collect()
    }

    pub fn load_wav(path: &Path) -> Result<Sample, String> {
        let mut s = Self::read_wav(BufReader::new(File::open(path).map_err(|e| plain(&e))?))?;
        s.name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(s)
    }

    /// A recording that is to go into a song, unless the song couldn't be
    /// saved with it.
    pub fn import_wav(path: &Path) -> Result<Sample, String> {
        let r = hound::WavReader::new(BufReader::new(File::open(path).map_err(|e| plain(&e))?)).map_err(plain_wav)?;
        if r.duration() as u64 * r.spec().channels.min(2) as u64 * 4 > MOST_WAV {
            return Err("it is too long for a song, which can hold about three hours in stereo at 48 kHz in one piece. Cut it in two".into());
        }
        Self::load_wav(path)
    }

    /// The same from anywhere; it has no name yet.
    pub fn read_wav(from: impl Read) -> Result<Sample, String> {
        let mut r = hound::WavReader::new(from).map_err(plain_wav)?;
        let spec = r.spec();
        let data: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => r
                .samples::<f32>()
                .collect::<Result<_, _>>()
                .map_err(plain_wav)?,
            hound::SampleFormat::Int => {
                let k = 1.0 / (1i64 << (spec.bits_per_sample - 1)) as f32;
                r.samples::<i32>()
                    .map(|s| s.map(|v| v as f32 * k))
                    .collect::<Result<_, _>>()
                    .map_err(plain_wav)?
            }
        };
        if spec.sample_rate == 0 {
            return Err("it has no sample rate".into());
        }
        let ch = spec.channels.max(1) as usize;
        // Half a frame at the end of a cut-off file doesn't count, and
        // samples that aren't numbers are silent.
        let frames = data.len() / ch;
        let channels = (0..ch.min(2))
            .map(|c| data[c.min(data.len())..].iter().step_by(ch).take(frames).map(|x| if x.is_finite() { *x } else { 0.0 }).collect())
            .collect::<Vec<Vec<f32>>>();
        Ok(Sample {
            sample_rate: spec.sample_rate as f32,
            channels,
            root: 60.0,
            ..Default::default()
        })
    }

    /// 32-bit float WAV.
    pub fn save_wav(&self, path: &Path) -> Result<(), String> {
        self.write_wav(BufWriter::new(File::create(path).map_err(|e| plain(&e))?))
    }

    pub fn write_wav(&self, to: impl Write + Seek) -> Result<(), String> {
        if self.len() as u64 * self.channels.len() as u64 * 4 > MOST_WAV {
            return Err("it is too long for a WAV file, which can have 4 GB".into());
        }
        let spec = hound::WavSpec {
            channels: self.channels.len().max(1) as u16,
            sample_rate: self.sample_rate as u32,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::new(to, spec).map_err(plain_wav)?;
        for i in 0..self.len() {
            for c in &self.channels {
                w.write_sample(c[i]).map_err(plain_wav)?;
            }
        }
        w.finalize().map_err(plain_wav)
    }
}
