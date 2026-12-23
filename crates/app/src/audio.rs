//! Sound card and MIDI.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_queue::ArrayQueue;
use innards_engine::Event;
use innards_song::{AudioSide, LiveSender, MAX_FRAMES, Studio};

/// The running output stream.
pub struct Speakers {
    _stream: cpal::Stream,
    pub device: String,
    /// Set by the driver when the device went away.
    failed: Arc<AtomicBool>,
}

impl Speakers {
    /// Open the default output and create a studio at its sample rate.
    pub fn open() -> Result<(Studio, Speakers)> {
        let device = cpal::default_host().default_output_device().context("no audio output device")?;
        let supported = device.default_output_config()?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            bail!("the output device wants {:?} samples", supported.sample_format());
        }
        let config = supported.config();
        let channels = config.channels as usize;
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let (studio, mut audio) = Studio::new(config.sample_rate as f32, (cores / 2).saturating_sub(1).min(5));
        audio.go_live();
        let (mut l, mut r) = (vec![0.0f32; MAX_FRAMES], vec![0.0f32; MAX_FRAMES]);
        let failed = Arc::new(AtomicBool::new(false));
        let flag = failed.clone();
        let stream = device.build_output_stream(
            config,
            move |data: &mut [f32], _| play(&mut audio, data, channels, &mut l, &mut r),
            move |e| {
                eprintln!("audio: {e}");
                flag.store(true, Ordering::Relaxed);
            },
            None,
        )?;
        stream.play()?;
        let device = device.description().map_or("default output".into(), |d| d.name().to_string());
        Ok((studio, Speakers { _stream: stream, device, failed }))
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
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
    queue: Arc<ArrayQueue<f32>>,
    pub take: Vec<f32>,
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
        let queue = Arc::new(ArrayQueue::new(sample_rate as usize * 4));
        let q = queue.clone();
        let stream = device.build_input_stream(
            config,
            move |data: &[f32], _| {
                for f in data.chunks_exact(channels) {
                    let _ = q.push(f.iter().sum::<f32>() / channels as f32);
                }
            },
            |e| eprintln!("audio input: {e}"),
            None,
        )?;
        stream.play()?;
        Ok(Microphone { _stream: stream, sample_rate, queue, take: Vec::new() })
    }

    /// Move what arrived into [`Self::take`]; call every frame.
    pub fn collect(&mut self) {
        while let Some(x) = self.queue.pop() {
            self.take.push(x);
        }
    }
}

/// Connections to every MIDI input present when opened.
pub struct Midi {
    _ports: Vec<midir::MidiInputConnection<()>>,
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
                move |_, msg, _| {
                    if let Some(ev) = parse(msg) {
                        live.send(ev);
                    }
                },
                (),
            );
            if let Ok(c) = conn {
                out._ports.push(c);
                out.names.push(name);
            }
        }
        out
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
    fn midi_messages() {
        assert_eq!(parse(&[0x93, 60, 127]), Some(Event::on(60, 1.0)));
        assert_eq!(parse(&[0x90, 60, 0]), Some(Event::off(60)));
        assert_eq!(parse(&[0xe0, 0, 64]), Some(Event::Bend(0.0)));
        assert_eq!(parse(&[0xf8]), None);
    }
}
