mod audio;
mod demo;
mod gfx;
mod ui;

use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use innards_engine::library::{Library, Variant, demo_instrument};
use innards_engine::{CompileOptions, Event, Host, ParamRegistry, compile};

use audio::VOICES;
const REWIRE_EVERY: f64 = 4.8; // two bars

const USAGE: &str = "\
innards — modular synth where every device is an open patch

USAGE:
  innards [edit] [patch.ron]
        Open the patch editor (default: patch.ron in the current folder, or
        the demo synth if it doesn't exist yet).
  innards snapshot <out.png> [patch.ron] [--open voice/carrier] [--size 2880x1800]
        Render the editor to an image without opening a window.
  innards play   [--seconds N] [--rewire] [--demo]
        Play through the default output device. Uses the first MIDI input
        if there is one, otherwise (or with --demo) a looping arpeggio.
  innards render <out.wav> [--seconds N] [--rewire]
        Render the demo arpeggio offline and report CPU cost.
  innards dump
        Show the device hierarchy and the compiled program.

  --rewire  hot-swap between two differently-wired FM voices every 4.8 s
            (state carries over, so phases and envelopes don't reset)
";

struct Args {
    cmd: String,
    path: Option<String>,
    path2: Option<String>,
    seconds: Option<f64>,
    rewire: bool,
    demo: bool,
    open: Option<String>,
    size: (u32, u32),
}

fn parse_args() -> Result<Args> {
    let mut it = std::env::args().skip(1);
    let mut cmd = it.next().unwrap_or_else(|| "edit".into());
    let mut a = Args {
        cmd: String::new(),
        path: None,
        path2: None,
        seconds: None,
        rewire: false,
        demo: false,
        open: None,
        size: (2880, 1800),
    };
    if cmd.ends_with(".ron") {
        a.path = Some(cmd);
        cmd = "edit".into();
    }
    a.cmd = cmd;
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--seconds" => {
                a.seconds = Some(
                    it.next()
                        .context("--seconds needs a value")?
                        .parse()
                        .context("--seconds must be a number")?,
                )
            }
            "--rewire" => a.rewire = true,
            "--demo" => a.demo = true,
            "--open" => a.open = Some(it.next().context("--open needs a path")?),
            "--size" => {
                let v = it.next().context("--size needs WxH")?;
                let (w, h) = v.split_once('x').context("--size needs WxH")?;
                a.size = (w.parse()?, h.parse()?);
            }
            s if !s.starts_with("--") && a.path.is_none() => a.path = Some(s.into()),
            s if !s.starts_with("--") && a.path2.is_none() => a.path2 = Some(s.into()),
            s => bail!("unknown argument `{s}`\n\n{USAGE}"),
        }
    }
    Ok(a)
}

fn main() -> Result<()> {
    let args = parse_args()?;
    match args.cmd.as_str() {
        "play" => play(&args),
        "render" => render(&args),
        "dump" => dump(),
        "edit" => ui::run(args.path.unwrap_or_else(|| "patch.ron".into()).into()),
        "snapshot" => {
            let out = args.path.as_deref().context("snapshot needs an output .png")?;
            ui::snapshot(
                args.path2.unwrap_or_else(|| "patch.ron".into()).into(),
                std::path::Path::new(out),
                args.open.as_deref(),
                args.size,
                2.0,
            )
        }
        _ => {
            print!("{USAGE}");
            Ok(())
        }
    }
}

/// Alternates between the two wirings of the same instrument.
struct Rewirer {
    lib: Library,
    current: Variant,
}

impl Rewirer {
    fn new() -> Self {
        Self {
            lib: Library::new(),
            current: Variant::Classic,
        }
    }
    fn patch(&self) -> std::sync::Arc<innards_engine::Patch> {
        demo_instrument(&self.lib, self.current)
    }
    fn toggle(&mut self, host: &mut Host) -> Result<()> {
        self.current = match self.current {
            Variant::Classic => Variant::Feedback,
            Variant::Feedback => Variant::Classic,
        };
        let t = Instant::now();
        let carried = host.load(&self.patch()).map_err(|e| anyhow!(e))?;
        eprintln!(
            "rewired → {:?}  (compiled in {:.2} ms, {} state values carried over)",
            self.current,
            t.elapsed().as_secs_f64() * 1e3,
            carried
        );
        Ok(())
    }
}

fn render(args: &Args) -> Result<()> {
    let path = args.path.as_deref().context("render needs an output path")?;
    let seconds = args.seconds.unwrap_or(20.0);
    let sr = 48_000u32;
    let mut rewirer = Rewirer::new();
    let (mut host, mut engine) = Host::new(
        &rewirer.patch(),
        CompileOptions {
            sample_rate: sr as f32,
            voices: VOICES,
        },
    )
    .map_err(|e| anyhow!(e))?;

    let total = (seconds * sr as f64) as usize;
    let tail = 1.5; // let the last notes ring out
    let mut events = demo::looped()
        .take_while(|s| s.time < seconds - tail)
        .peekable();
    let mut buf = vec![0.0f32; total * 2];
    let mut pos = 0usize;
    let mut next_rewire = REWIRE_EVERY;
    let mut dsp_time = Duration::ZERO;
    let mut max_voices = 0;
    let mut stopped = false;

    while pos < total {
        let now = pos as f64 / sr as f64;
        while let Some(s) = events.next_if(|s| s.time <= now) {
            host.send(s.event);
        }
        if !stopped && now >= seconds - tail {
            host.send(Event::AllNotesOff);
            stopped = true;
        }
        if args.rewire && now >= next_rewire {
            rewirer.toggle(&mut host)?;
            next_rewire += REWIRE_EVERY;
        }
        // run up to the next event (sample-accurate), at most 256 frames
        let mut end = (pos + 256).min(total);
        if let Some(s) = events.peek() {
            end = end.min(((s.time * sr as f64).ceil() as usize).max(pos + 1));
        }
        let t = Instant::now();
        engine.process(&mut buf[pos * 2..end * 2], 2);
        dsp_time += t.elapsed();
        max_voices = max_voices.max(engine.active_voices());
        host.collect_garbage();
        pos = end;
    }

    let peak = buf.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let rms = (buf.iter().map(|x| x * x).sum::<f32>() / buf.len() as f32).sqrt();
    if buf.iter().any(|x| !x.is_finite()) {
        bail!("render produced NaN/inf");
    }

    let mut w = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 2,
            sample_rate: sr,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )?;
    for s in &buf {
        w.write_sample(*s)?;
    }
    w.finalize()?;

    let p = engine.program();
    let rt = dsp_time.as_secs_f64() / seconds;
    println!("wrote {path}: {seconds:.1} s, peak {peak:.3}, rms {rms:.3}");
    println!(
        "program: {} instructions, {} voices allocated, up to {} sounding",
        p.num_instructions(),
        p.voices(),
        max_voices
    );
    println!(
        "dsp: {:.1} ms for {:.1} s of audio = {:.2}% of one core ({:.0}x real time)",
        dsp_time.as_secs_f64() * 1e3,
        seconds,
        rt * 100.0,
        1.0 / rt
    );
    Ok(())
}

fn play(args: &Args) -> Result<()> {
    let mut rewirer = Rewirer::new();
    let (mut host, audio) = audio::start(&rewirer.patch(), !args.demo)?;
    eprintln!(
        "playing on {} at {} Hz, {} ch — Ctrl-C to stop",
        audio.device, audio.sample_rate, audio.channels
    );
    if let Some(m) = &audio.midi_port {
        eprintln!("MIDI input: {m}");
    }
    let use_demo = args.demo || audio.midi_port.is_none();
    if use_demo {
        eprintln!("playing the demo arpeggio");
    }

    let start = Instant::now();
    let mut events = demo::looped().peekable();
    let mut next_rewire = REWIRE_EVERY;
    loop {
        let now = start.elapsed().as_secs_f64();
        if args.seconds.is_some_and(|s| now >= s) {
            break;
        }
        if use_demo {
            while let Some(s) = events.next_if(|s| s.time <= now) {
                host.send(s.event);
            }
        }
        if args.rewire && now >= next_rewire {
            rewirer.toggle(&mut host)?;
            next_rewire += REWIRE_EVERY;
        }
        host.collect_garbage();
        std::thread::sleep(Duration::from_millis(2));
    }
    host.send(Event::AllNotesOff);
    std::thread::sleep(Duration::from_millis(600));
    Ok(())
}

fn dump() -> Result<()> {
    let lib = Library::new();
    for variant in [Variant::Classic, Variant::Feedback] {
        let patch = demo_instrument(&lib, variant);
        println!("==== {variant:?} ====\n");
        print!("{}", patch.tree());
        let mut reg = ParamRegistry::default();
        let p = compile(
            &patch,
            &CompileOptions {
                sample_rate: 48_000.0,
                voices: VOICES,
            },
            &mut reg,
        )
        .map_err(|e| anyhow!(e))?;
        let mut params: Vec<_> = reg.names().collect();
        params.sort();
        println!("\nparams: {}", params.join(", "));
        println!(
            "compiled: {} instructions, {} stateful nodes\n",
            p.num_instructions(),
            p.state_layout().len()
        );
        for line in p.listing() {
            println!("  {line}");
        }
        println!();
    }
    Ok(())
}
