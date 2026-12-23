//! Audio device + MIDI setup shared by `play` and the editor.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use innards_engine::{CompileOptions, Event, EventSender, Host, Patch};

pub const VOICES: usize = 8;

pub struct Audio {
    _stream: cpal::Stream,
    _midi: Option<midir::MidiInputConnection<()>>,
    load: Arc<AtomicU32>,
    pub sample_rate: u32,
    pub channels: usize,
    pub device: String,
    pub midi_port: Option<String>,
}

impl Audio {
    /// Fraction of the audio callback's time budget spent in DSP (smoothed).
    pub fn dsp_load(&self) -> f32 {
        f32::from_bits(self.load.load(Ordering::Relaxed))
    }
}

pub fn start(patch: &Patch, with_midi: bool) -> Result<(Host, Audio)> {
    let audio = cpal::default_host();
    let device = audio
        .default_output_device()
        .context("no default audio output device")?;
    let supported = device.default_output_config()?;
    if supported.sample_format() != cpal::SampleFormat::F32 {
        bail!(
            "output device wants {:?} samples; only f32 is supported so far",
            supported.sample_format()
        );
    }
    let config = supported.config();
    let channels = config.channels as usize;
    let sr = config.sample_rate;

    let (host, mut engine) = Host::new(
        patch,
        CompileOptions {
            sample_rate: sr as f32,
            voices: VOICES,
        },
    )
    .map_err(|e| anyhow!(e))?;

    let load = Arc::new(AtomicU32::new(0));
    let load_cb = load.clone();
    let mut smoothed = 0.0f32;
    let stream = device.build_output_stream(
        config,
        move |data: &mut [f32], _| {
            let t = Instant::now();
            engine.process(data, channels);
            let budget = (data.len() / channels) as f32 / sr as f32;
            let used = t.elapsed().as_secs_f32() / budget;
            smoothed += (used - smoothed) * 0.05;
            load_cb.store(smoothed.to_bits(), Ordering::Relaxed);
        },
        |e| eprintln!("audio error: {e}"),
        None,
    )?;
    stream.play()?;
    let name = device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| "default device".into());

    let (midi, midi_port) = if with_midi {
        match connect_midi(host.sender()) {
            Some((c, n)) => (Some(c), Some(n)),
            None => (None, None),
        }
    } else {
        (None, None)
    };

    Ok((
        host,
        Audio {
            _stream: stream,
            _midi: midi,
            load,
            sample_rate: sr,
            channels,
            device: name,
            midi_port,
        },
    ))
}

fn connect_midi(sender: EventSender) -> Option<(midir::MidiInputConnection<()>, String)> {
    let input = midir::MidiInput::new("innards").ok()?;
    let port = input.ports().into_iter().next()?;
    let name = input.port_name(&port).unwrap_or_default();
    let conn = input
        .connect(
            &port,
            "innards-in",
            move |_, msg, _| {
                let ev = match msg {
                    [s, n, v] if s & 0xf0 == 0x90 => Event::NoteOn {
                        note: *n,
                        velocity: *v as f32 / 127.0,
                    },
                    [s, n, _] if s & 0xf0 == 0x80 => Event::NoteOff { note: *n },
                    [s, 123, _] if s & 0xf0 == 0xb0 => Event::AllNotesOff,
                    _ => return,
                };
                sender.send(ev);
            },
            (),
        )
        .ok()?;
    Some((conn, name))
}
