//! Where does a song's processing time go?
//!
//! `cargo run --release -p innards-content --example profile -- ID [from_bar to_bar] [options]`
//! plays the range offline on one thread and counts CPU cycles and
//! instructions of that thread, which other programs hardly disturb.
//!
//! * no option: load per section, per buffer and per track
//! * `--devices`: every device's share
//! * `--steps [NAME]`: the costliest steps inside the devices (whose track or
//!   device name contains NAME)
//! * `--kernels`: the same summed over all devices by kind of step
//! * `--runs N`: play N times and keep the cheapest (default 2)
//!
//! `profile -- device NAME [PRESET] [--steps]` plays a chord on stock devices.
//!
//! `profile -- kernel KIND [MODE] [PORT=VALUE ...] [--seconds N]` runs a bare
//! kernel on noise with its other ports at their defaults, for N seconds (default 0.3), so that
//! there is time to look at it with `sample`.
//!
//! "% of a core" takes a core at 3.2 GHz, an M1 performance core at full
//! speed. "with 3 helpers" replays the track costs on four threads the way
//! the audio engine deals them out.

use std::collections::HashMap;

use innards_content::{factory, songs};
use innards_devices as devices;
use innards_dsp::{Config, MakeCtx, Rng, SamplePool};
use innards_engine::{Clock, CompileOptions, Event, Host};
use innards_song::{Project, Studio};

const CORE_HZ: f64 = 3.2e9;
const SR: f64 = 48_000.0;
const BUFFER: usize = 512;

#[cfg(target_os = "macos")]
fn counters() -> [u64; 2] {
    unsafe extern "C" {
        // What `/usr/bin/time -l` uses, per thread: instructions, cycles.
        fn thread_selfcounts(kind: i32, buf: *mut u64, len: usize) -> i32;
    }
    let mut x = [0u64; 2];
    // SAFETY: the call fills the 16 bytes we pass.
    unsafe { thread_selfcounts(1, x.as_mut_ptr(), 16) };
    x
}
#[cfg(not(target_os = "macos"))]
fn counters() -> [u64; 2] {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let ns = START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as f64;
    [(ns * CORE_HZ * 1e-9) as u64; 2]
}

fn cycles() -> u64 {
    counters()[1]
}
fn instructions() -> u64 {
    counters()[0]
}

/// What one look at the clock adds to a measured stretch.
fn overhead(clock: fn() -> u64) -> u64 {
    (0..2000).map(|_| { let a = clock(); clock() - a }).min().unwrap_or(0)
}

fn load(cycles: f64, frames: f64) -> f64 {
    cycles / (frames / SR * CORE_HZ) * 100.0
}

/// Longest time until all jobs are done when `threads` take them in `order`.
fn schedule(jobs: &[(Vec<usize>, u64)], order: &[usize], threads: usize) -> u64 {
    let mut free = vec![0u64; threads];
    let mut done = vec![0u64; jobs.len()];
    for &i in order {
        let (deps, cost) = &jobs[i];
        let t = free.iter_mut().min().expect("a thread");
        let start = deps.iter().map(|d| done[*d]).max().unwrap_or(0).max(*t);
        done[i] = start + cost;
        *t = done[i];
    }
    done.iter().copied().max().unwrap_or(0)
}

/// Percent of a core and what for.
type Costs = Vec<(f64, String)>;

/// Costs of one run through the song.
struct Take {
    /// Per buffer: total and with three helpers.
    buffers: Vec<(u64, u64)>,
    instructions: u64,
    tracks: HashMap<u64, u64>,
}

fn play(p: &Project, from: i64, frames: usize, mut each: impl FnMut(&mut innards_song::AudioSide)) -> Take {
    let mut p = p.clone();
    p.loop_on = false;
    let (mut studio, mut audio) = Studio::new(SR as f32, 0);
    studio.sync(&p);
    studio.seek(from);
    studio.play();
    audio.profile(cycles);
    each(&mut audio);
    let (mut l, mut r) = ([0.0; BUFFER], [0.0; BUFFER]);
    let mut take = Take { buffers: Vec::new(), instructions: 0, tracks: HashMap::new() };
    let start = instructions();
    for _ in 0..frames.div_ceil(BUFFER) {
        let c = cycles();
        audio.process(&mut l, &mut r);
        let all = cycles() - c;
        let jobs: Vec<_> = audio
            .jobs()
            .map(|(id, deps, cost)| {
                *take.tracks.entry(id).or_default() += cost;
                (deps.to_vec(), cost)
            })
            .collect();
        take.buffers.push((all, schedule(&jobs, audio.order(), 4)));
        studio.collect();
    }
    take.instructions = instructions() - start;
    each(&mut audio);
    take
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "device") {
        return device(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "kernel") {
        return kernel(&args[1..]);
    }
    let flag = |name: &str| args.iter().position(|a| a == name);
    let numbers: Vec<f64> = args.iter().skip(1).map_while(|a| a.parse().ok()).collect();
    let id = args.first().ok_or("usage: profile ID [from_bar to_bar] [--devices] [--steps [NAME]] [--runs N]")?;
    let s = songs::find(id).ok_or("no such song")?;
    let p = (s.build)();
    let bar = p.bar() as f64;
    let (from, to) = match numbers[..] {
        [a, b] => ((a * bar) as i64, (b * bar) as i64),
        _ => (0, p.end()),
    };
    let map = p.tempo_map();
    let frames = ((map.seconds(to as f64) - map.seconds(from as f64)) * SR) as usize;
    let runs = flag("--runs").and_then(|i| args.get(i + 1)?.parse().ok()).unwrap_or(2usize);

    if ["--steps", "--devices", "--kernels"].iter().any(|f| flag(f).is_some()) {
        let name = flag("--steps").and_then(|i| args.get(i + 1)).map_or("", |s| s).to_lowercase();
        let view = match () {
            _ if flag("--kernels").is_some() => View::Kernels,
            _ if flag("--steps").is_some() => View::Steps(&name),
            _ => View::Devices,
        };
        inside(&p, from, frames, view);
        return Ok(());
    }

    let mut best = play(&p, from, frames, |_| {});
    for _ in 1..runs {
        let t = play(&p, from, frames, |_| {});
        for (b, x) in best.buffers.iter_mut().zip(&t.buffers) {
            *b = (b.0.min(x.0), b.1.min(x.1));
        }
        best.instructions = best.instructions.min(t.instructions);
        for (id, c) in &mut best.tracks {
            *c = (*c).min(t.tracks[id]);
        }
    }
    let n = best.buffers.len();
    let total: u64 = best.buffers.iter().map(|b| b.0).sum();
    println!(
        "{id}: {:.1} s, {:.1} % of a core, {:.0} M instructions per second",
        frames as f64 / SR,
        load(total as f64, (n * BUFFER) as f64),
        best.instructions as f64 / (n * BUFFER) as f64 * SR / 1e6
    );
    let of = |x: u64| load(x as f64, BUFFER as f64);
    let mut one: Vec<f64> = best.buffers.iter().map(|b| of(b.0)).collect();
    let mut four: Vec<f64> = best.buffers.iter().map(|b| of(b.1)).collect();
    one.sort_by(f64::total_cmp);
    four.sort_by(f64::total_cmp);
    let q = |v: &[f64], x: f64| v[((v.len() - 1) as f64 * x) as usize];
    for (name, v) in [("one thread", &one), ("with 3 helpers", &four)] {
        println!("  {name:<15} median {:5.1} %   99 % of buffers below {:5.1} %   worst {:5.1} %", q(v, 0.5), q(v, 0.99), q(v, 1.0));
    }
    println!("  busiest stretches of 4 bars (one thread / with 3 helpers):");
    let per_bar = |k: usize| {
        let t = map.tick(map.seconds(from as f64) + (k * BUFFER) as f64 / SR);
        (t / bar / 4.0) as usize * 4
    };
    let mut parts: HashMap<usize, (u64, u64, usize)> = HashMap::new();
    for (k, b) in best.buffers.iter().enumerate() {
        let e = parts.entry(per_bar(k)).or_default();
        *e = (e.0 + b.0, e.1 + b.1, e.2 + BUFFER);
    }
    let mut parts: Vec<_> = parts.into_iter().map(|(b, x)| (b, load(x.0 as f64, x.2 as f64), load(x.1 as f64, x.2 as f64))).collect();
    parts.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (b, x, y) in parts.iter().take(6) {
        println!("    bars {b:>3}–{:<3} {x:6.1} % {y:6.1} %", b + 4);
    }
    let mut tracks: Vec<_> = p.all_tracks().map(|t| (load(best.tracks[&t.id] as f64, (n * BUFFER) as f64), &t.name)).collect();
    tracks.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (x, name) in tracks {
        println!("  {x:6.2} %  {name}");
    }
    Ok(())
}

enum View<'a> {
    Devices,
    Steps(&'a str),
    Kernels,
}

/// Profile the steps of every device.
fn inside(p: &Project, from: i64, frames: usize, view: View) {
    let extra = overhead(cycles);
    let mut found: Vec<(f64, String, Costs)> = Vec::new();
    let names: HashMap<u64, (String, String)> =
        p.all_tracks().flat_map(|t| t.devices().map(|d| (d.id, (t.name.clone(), d.name.clone())))).collect();
    play(p, from, frames, |audio| {
        found.clear();
        for (_, id, e) in audio.engines() {
            if let Some(c) = e.costs() {
                let (track, device) = &names[&id];
                let own: Vec<_> = c
                    .steps
                    .iter()
                    .zip(e.program().labels())
                    .map(|(x, l)| (load(x.saturating_sub(extra * c.runs) as f64, frames as f64), l.clone()))
                    .collect();
                let voices = c.voices as f64 / c.runs.max(1) as f64;
                let title = format!("{track} / {device} ({} steps, {voices:.1} voices, awake {:.0} %)", own.len(), c.runs as f64 * 64.0 / frames as f64 * 100.0);
                found.push((own.iter().map(|x| x.0).sum(), title, own));
            } else {
                e.profile(cycles);
            }
        }
    });
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    match view {
        View::Kernels => {
            let mut kinds: HashMap<&str, f64> = HashMap::new();
            for (x, l) in found.iter().flat_map(|f| &f.2) {
                *kinds.entry(l.rsplit(" [").next().unwrap_or(l).trim_end_matches(']')).or_default() += x;
            }
            let mut kinds: Vec<_> = kinds.into_iter().collect();
            kinds.sort_by(|a, b| b.1.total_cmp(&a.1));
            println!("{:6.2} %  everything", kinds.iter().map(|k| k.1).sum::<f64>());
            for (k, x) in kinds.iter().take(40) {
                println!("{x:6.2} %  {k}");
            }
        }
        View::Devices => {
            for (x, title, _) in &found {
                println!("{x:6.2} %  {title}");
            }
        }
        View::Steps(name) => {
            for (x, title, own) in found.iter_mut().filter(|f| f.1.to_lowercase().contains(name)) {
                println!("{x:6.2} %  {title}");
                own.sort_by(|a, b| b.0.total_cmp(&a.0));
                for (x, l) in own.iter().take(25) {
                    println!("      {x:6.3} %  {l}");
                }
            }
        }
    }
}

/// Four notes, or noise through an effect, on every preset of the stock
/// devices whose id contains the name.
fn device(args: &[String]) -> Result<(), String> {
    let name = args.first().ok_or("which device?")?;
    let steps = args.iter().any(|a| a == "--steps");
    let wanted = args.get(1).filter(|a| *a != "--steps");
    for def in devices::devices().filter(|d| d.id.contains(&name[..])) {
        let patch = devices::patch(def.id).ok_or("no patch")?;
        let mut names = Vec::new();
        factory::mentioned(&patch, &mut names);
        let mut samples = SamplePool::default();
        factory::make_all(&names).into_iter().for_each(|(n, s)| samples.insert(n, s));
        let default = devices::Preset { name: "(default)", ..Default::default() };
        let presets = [default].into_iter().chain((def.presets)());
        for pr in presets.filter(|p| wanted.is_none_or(|w| p.name.contains(&w[..]))) {
            let voice = pr.voice.or(patch.meta.voice).unwrap_or_default();
            let mut opts = CompileOptions::new(SR as f32, 1);
            opts.samples = samples.clone();
            let (host, mut e) = Host::new(&patch, opts, voice).map_err(|e| e.0)?;
            pr.params.iter().for_each(|(k, v)| { host.set_param(k, *v); });
            let mut rng = Rng::new(1);
            let noise: [f32; 64] = std::array::from_fn(|_| rng.bipolar() * 0.2);
            let effect = !patch.inputs.is_empty();
            if !effect {
                let keys: &[u8] = match () {
                    _ if patch.meta.category == "drums" => &[36, 38, 42, 46],
                    _ if voice.voices == 1 => &[40],
                    _ => &[48, 55, 60, 64],
                };
                keys.iter().for_each(|k| { host.send(Event::on(*k, 0.8)); });
            }
            if steps {
                e.profile(cycles);
            }
            let (mut l, mut r) = ([0.0; 64], [0.0; 64]);
            let ins: &[&[f32]] = if effect { &[&noise, &noise] } else { &[] };
            // The least busy tenth of a second of the first two.
            let mut cost = Vec::new();
            for _ in 0..20 {
                let c = cycles();
                (0..75).for_each(|_| e.process(&Clock::default(), ins, &[], &mut [&mut l, &mut r]));
                cost.push(load((cycles() - c) as f64, 75.0 * 64.0));
            }
            let worst = cost.iter().copied().fold(0.0, f64::max);
            cost.sort_by(f64::total_cmp);
            println!("{:<14} {:<26} {:6.2} %  (worst 0.1 s {worst:.2} %)", def.id, pr.name, cost[cost.len() / 2]);
            if let Some(c) = e.costs() {
                let extra = overhead(cycles);
                let mut own: Vec<_> = c.steps.iter().zip(e.program().labels()).collect();
                own.sort_by_key(|x| std::cmp::Reverse(*x.0));
                for (x, l) in own.iter().take(25) {
                    println!("      {:6.3} %  {l}", load(x.saturating_sub(extra * c.runs) as f64, 1500.0 * 64.0));
                }
            }
        }
    }
    Ok(())
}

/// Cycles and instructions per sample of a kernel by itself.
fn kernel(args: &[String]) -> Result<(), String> {
    let name = args.first().ok_or("which kernel?")?;
    let mode = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(0);
    let seconds = args.iter().position(|a| a == "--seconds").and_then(|i| args.get(i + 1)?.parse().ok()).unwrap_or(0.3);
    let set = |port: &str| {
        let value = |a: &String| a.split_once('=').filter(|(p, _)| *p == port).and_then(|(_, v)| v.parse().ok());
        args.iter().find_map(value)
    };
    let mut rng = Rng::new(1);
    let noise: [f32; 64] = std::array::from_fn(|_| rng.bipolar() * 0.2);
    let samples = SamplePool::default();
    for def in innards_dsp::kernel::registry().filter(|d| d.kind == name || name == "all") {
        let ctx = MakeCtx { sample_rate: SR as f32, lane: 0, seed: 1, samples: &samples };
        let mut k = (def.make)(&ctx, &Config { mode, ..Default::default() });
        let mut steady = 0;
        let ins: Vec<[f32; 64]> = def
            .inputs
            .iter()
            .enumerate()
            .map(|(i, p)| match p.name {
                _ if let Some(x) = set(p.name) => {
                    steady |= 1 << i;
                    [x; 64]
                }
                "in" | "left" | "right" => noise,
                "gate" => [1.0; 64],
                _ => {
                    steady |= 1 << i;
                    [p.default; 64]
                }
            })
            .collect();
        let ins: Vec<&[f32]> = ins.iter().map(|x| &x[..]).collect();
        let mut outs = vec![[0.0f32; 64]; def.outputs.len()];
        let mut best = [f64::MAX; 2];
        let start = std::time::Instant::now();
        while start.elapsed().as_secs_f64() < seconds {
            let before = counters();
            for _ in 0..200 {
                let mut o: [&mut [f32]; 8] = Default::default();
                o.iter_mut().zip(&mut outs).for_each(|(o, x)| *o = x);
                k.process_steady(steady, &ins, &mut o[..def.outputs.len()]);
            }
            let after = counters();
            for i in 0..2 {
                best[i] = best[i].min((after[i] - before[i]) as f64 / (200.0 * 64.0));
            }
        }
        println!("{:<14} {:7.1} cycles {:8.1} instructions per sample  {:5.2} %", def.kind, best[1], best[0], best[1] * SR / CORE_HZ * 100.0);
    }
    Ok(())
}
