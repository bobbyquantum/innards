//! Sound card and MIDI.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use anyhow::{Context, Result, bail};
use cpal::ErrorKind;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_queue::ArrayQueue;
use innards_engine::Event;
use innards_song::{AudioSide, LiveSender, MAX_FRAMES, Studio};

/// The running output stream.
pub struct Speakers {
    _stream: cpal::Stream,
    pub device: String,
    news: Arc<AtomicU8>,
}

/// What the driver had to say about the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// Nothing that matters. That includes dropouts: the next buffer is fine.
    None,
    /// The sound goes on, through another device.
    Moved,
    /// No more sound will come out of this stream.
    Gone,
}

impl News {
    fn of(e: ErrorKind) -> Self {
        match e {
            ErrorKind::Xrun | ErrorKind::RealtimeDenied => News::None,
            ErrorKind::DeviceChanged => News::Moved,
            _ => News::Gone,
        }
    }
}

/// Is there anything to play through?
pub fn has_output() -> bool {
    cpal::default_host().default_output_device().is_some()
}

fn name_of(d: &cpal::Device) -> String {
    d.description().map_or("default output".into(), |d| d.name().to_string())
}

impl Speakers {
    /// Open the default output and create a studio at its sample rate.
    pub fn open() -> Result<(Studio, Speakers)> {
        Self::start(None)
    }

    /// Like [`Speakers::open`], but nothing can be heard. Tells for each
    /// buffer what part of its time the music took.
    pub fn silent() -> Result<(Studio, Speakers, Arc<ArrayQueue<f32>>)> {
        let took = Arc::new(ArrayQueue::new(1 << 16));
        let (studio, speakers) = Self::start(Some(took.clone()))?;
        Ok((studio, speakers, took))
    }

    fn start(silent: Option<Arc<ArrayQueue<f32>>>) -> Result<(Studio, Speakers)> {
        let device = cpal::default_host().default_output_device().context("no audio output device")?;
        let supported = device.default_output_config()?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            bail!("the output device wants {:?} samples", supported.sample_format());
        }
        let config = supported.config();
        let (channels, sample_rate) = (config.channels as usize, config.sample_rate as f32);
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let (studio, mut audio) = Studio::new(config.sample_rate as f32, (cores / 2).saturating_sub(1).min(5));
        audio.go_live();
        let (mut l, mut r) = (vec![0.0f32; MAX_FRAMES], vec![0.0f32; MAX_FRAMES]);
        let news = Arc::new(AtomicU8::new(News::None as u8));
        let flag = news.clone();
        let stream = device.build_output_stream(
            config,
            move |data: &mut [f32], info| {
                let t = info.timestamp();
                audio.set_clock(seconds(t.callback), seconds(t.playback));
                let began = std::time::Instant::now();
                play(&mut audio, data, channels, &mut l, &mut r);
                if let Some(took) = &silent {
                    let time = data.len() as f32 / channels as f32 / sample_rate;
                    let _ = took.push(began.elapsed().as_secs_f32() / time);
                    data.fill(0.0);
                }
            },
            // Called on the audio thread for some errors: no printing.
            move |e| {
                flag.fetch_max(News::of(e.kind()) as u8, Ordering::Relaxed);
            },
            None,
        )?;
        stream.play()?;
        Ok((studio, Speakers { _stream: stream, device: name_of(&device), news }))
    }

    /// What happened since the last call.
    pub fn news(&mut self) -> News {
        match self.news.swap(News::None as u8, Ordering::Relaxed) {
            n if n == News::Gone as u8 => News::Gone,
            n if n == News::Moved as u8 => {
                self.device = cpal::default_host().default_output_device().map_or(String::new(), |d| name_of(&d));
                News::Moved
            }
            _ => News::None,
        }
    }
}

/// Output and input share this clock.
fn seconds(t: cpal::StreamInstant) -> f64 {
    t.as_nanos() as f64 * 1e-9
}

fn play(audio: &mut AudioSide, data: &mut [f32], channels: usize, l: &mut [f32], r: &mut [f32]) {
    for out in data.chunks_mut(MAX_FRAMES * channels) {
        let n = out.len() / channels;
        audio.process(&mut l[..n], &mut r[..n]);
        for (i, f) in out.chunks_exact_mut(channels).enumerate() {
            match f {
                [m] => *m = (l[i] + r[i]) * 0.5,
                [a, b, rest @ ..] => {
                    (*a, *b) = (l[i], r[i]);
                    rest.fill(0.0);
                }
                [] => {}
            }
        }
    }
}

/// Records the default input while it exists.
pub struct Microphone {
    _stream: cpal::Stream,
    pub sample_rate: f32,
    queue: Arc<ArrayQueue<[f32; 2]>>,
    /// When the first frame was in the air (f64 bits); NaN = not yet.
    first: Arc<AtomicU64>,
    take: Vec<[f32; 2]>,
}

impl Microphone {
    pub fn open() -> Result<Microphone> {
        let device = cpal::default_host().default_input_device().context("no audio input device")?;
        let supported = device.default_input_config()?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            bail!("the input device delivers {:?} samples", supported.sample_format());
        }
        let config = supported.config();
        let (channels, sample_rate) = (config.channels as usize, config.sample_rate as f32);
        // Enough for the interface to be busy with something else for a while.
        let queue = Arc::new(ArrayQueue::new(sample_rate as usize * 20));
        let q = queue.clone();
        let first = Arc::new(AtomicU64::new(f64::NAN.to_bits()));
        let start = first.clone();
        let stream = device.build_input_stream(
            config,
            move |data: &[f32], info| {
                if f64::from_bits(start.load(Ordering::Relaxed)).is_nan() {
                    start.store(seconds(info.timestamp().capture).to_bits(), Ordering::Relaxed);
                }
                for f in data.chunks_exact(channels) {
                    let _ = q.push(fold(f));
                }
            },
            |e| eprintln!("audio input: {e}"),
            None,
        )?;
        stream.play()?;
        Ok(Microphone { _stream: stream, sample_rate, queue, first, take: Vec::new() })
    }

    /// Stop and hand over what was recorded.
    pub fn finish(mut self) -> Heard {
        self.collect();
        let first = Some(f64::from_bits(self.first.load(Ordering::Relaxed))).filter(|t| !t.is_nan());
        Heard { sample_rate: self.sample_rate, frames: std::mem::take(&mut self.take), first }
    }

    /// Put what arrived in store; call every frame.
    pub fn collect(&mut self) {
        while let Some(x) = self.queue.pop() {
            self.take.push(x);
        }
    }
}

/// What a microphone heard.
pub struct Heard {
    pub sample_rate: f32,
    pub frames: Vec<[f32; 2]>,
    /// When the first frame was in the air, on the clock of the output.
    pub first: Option<f64>,
}

impl Heard {
    /// Left and right, or only one of them if nothing was plugged into the
    /// other.
    pub fn channels(&self) -> Vec<Vec<f32>> {
        let peak = |c: usize| self.frames.iter().fold(0.0f32, |m, f| m.max(f[c].abs()));
        let (l, r) = (peak(0), peak(1));
        let side = |c: usize| self.frames.iter().map(|f| f[c]).collect();
        // −40 dB: no more than noise and crosstalk.
        match () {
            _ if r <= l * 0.01 => vec![side(0)],
            _ if l <= r * 0.01 => vec![side(1)],
            _ if self.frames.iter().all(|f| f[0] == f[1]) => vec![side(0)],
            _ => vec![side(0), side(1)],
        }
    }
}

/// All inputs of a device as two: odd ones left, even ones right. They aren't
/// made quieter for being many, since mostly one of them is in use.
fn fold(f: &[f32]) -> [f32; 2] {
    match f {
        [x] => [*x; 2],
        _ => [0, 1].map(|c| f.iter().skip(c).step_by(2).sum()),
    }
}

/// Connections to every MIDI input present when opened.
pub struct Midi {
    _ports: Vec<midir::MidiInputConnection<Pedal>>,
    pub names: Vec<String>,
}

impl Midi {
    pub fn open(live: LiveSender) -> Midi {
        let mut out = Midi { _ports: Vec::new(), names: Vec::new() };
        let ports = midir::MidiInput::new("innards").map(|m| m.ports()).unwrap_or_default();
        for port in ports {
            let Ok(input) = midir::MidiInput::new("innards") else { continue };
            let name = input.port_name(&port).unwrap_or_default();
            let live = live.clone();
            let conn = input.connect(
                &port,
                "innards-in",
                move |_, msg, pedal: &mut Pedal| {
                    pedal.follow(msg, |ev| {
                        live.send(ev);
                    });
                },
                Pedal::default(),
            );
            if let Ok(c) = conn {
                out._ports.push(c);
                out.names.push(name);
            }
        }
        out
    }
}

/// The sustain pedal: while it is down, keys that are let go sound on.
#[derive(Default)]
struct Pedal {
    down: bool,
    /// Keys let go meanwhile, one bit each.
    waiting: u128,
}

impl Pedal {
    fn follow(&mut self, msg: &[u8], mut send: impl FnMut(Event)) {
        if let [s, 64, v] = *msg
            && s & 0xf0 == 0xb0
        {
            self.down = v >= 64;
            if !self.down {
                let keys = std::mem::take(&mut self.waiting);
                (0..128).filter(|k| keys >> k & 1 == 1).for_each(|k| send(Event::off(k)));
            }
            return;
        }
        let Some(ev) = parse(msg) else { return };
        match ev {
            Event::NoteOff { key } if self.down => {
                self.waiting |= 1 << (key & 127);
                return;
            }
            Event::NoteOn { key, .. } => self.waiting &= !(1 << (key & 127)),
            Event::AllNotesOff => self.waiting = 0,
            _ => {}
        }
        send(ev);
    }
}

fn parse(msg: &[u8]) -> Option<Event> {
    let unit = |v: u8| v as f32 / 127.0;
    Some(match *msg {
        [s, k, 0] if s & 0xf0 == 0x90 => Event::off(k),
        [s, k, v] if s & 0xf0 == 0x90 => Event::on(k, unit(v)),
        [s, k, _] if s & 0xf0 == 0x80 => Event::off(k),
        [s, 1, v] if s & 0xf0 == 0xb0 => Event::ModWheel(unit(v)),
        [s, 120 | 123, _] if s & 0xf0 == 0xb0 => Event::AllNotesOff,
        [s, v] if s & 0xf0 == 0xd0 => Event::Pressure(unit(v)),
        [s, lo, hi] if s & 0xf0 == 0xe0 => {
            let v = (hi as i32) << 7 | lo as i32;
            Event::Bend((v - 8192) as f32 / 8192.0 * 2.0)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropouts_do_not_stop_the_music() {
        assert_eq!(News::of(ErrorKind::Xrun), News::None);
        assert_eq!(News::of(ErrorKind::DeviceChanged), News::Moved);
        assert_eq!(News::of(ErrorKind::StreamInvalidated), News::Gone);
        assert_eq!(News::of(ErrorKind::DeviceNotAvailable), News::Gone);
    }

    #[test]
    fn one_microphone_on_a_big_interface_is_mono_and_not_quiet() {
        let heard = |f: &dyn Fn(usize) -> Vec<f32>| Heard {
            sample_rate: 48_000.0,
            frames: (0..100).map(|i| fold(&f(i))).collect(),
            first: None,
        };
        let x = |i: usize| (i as f32).sin() * 0.5;
        let one = heard(&|i| (0..8).map(|c| if c == 1 { x(i) } else { 0.0 }).collect());
        assert_eq!(one.channels(), [(0..100).map(x).collect::<Vec<_>>()]);
        assert_eq!(heard(&|i| vec![x(i)]).channels().len(), 1);
        assert_eq!(heard(&|i| vec![x(i), x(i + 1)]).channels().len(), 2);
    }

    #[test]
    fn midi_messages() {
        assert_eq!(parse(&[0x93, 60, 127]), Some(Event::on(60, 1.0)));
        assert_eq!(parse(&[0x90, 60, 0]), Some(Event::off(60)));
        assert_eq!(parse(&[0xe0, 0, 64]), Some(Event::Bend(0.0)));
        assert_eq!(parse(&[0xf8]), None);
    }

    #[test]
    fn the_pedal_holds_notes() {
        let (mut p, mut out) = (Pedal::default(), Vec::new());
        let mut send = |m: &[u8]| {
            p.follow(m, |e| out.push(e));
            std::mem::take(&mut out)
        };
        send(&[0x90, 60, 100]);
        assert_eq!(send(&[0xb0, 64, 127]), []);
        send(&[0x90, 64, 100]);
        assert_eq!(send(&[0x80, 60, 0]), []);
        assert_eq!(send(&[0x90, 64, 0]), []);
        // Struck again and held: this one isn't let go by the pedal.
        assert_eq!(send(&[0x90, 64, 127]), [Event::on(64, 1.0)]);
        assert_eq!(send(&[0xb0, 64, 0]), [Event::off(60)]);
        assert_eq!(send(&[0x80, 64, 0]), [Event::off(64)]);
    }
}
