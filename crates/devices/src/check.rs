//! The acceptance test every stock device goes through, preset by preset.

use std::collections::HashSet;
use std::time::Duration;

use innards_dsp::SamplePool;
use innards_dsp::testkit::rms;
use innards_engine::{Clock, CompileOptions, Event, Host, NodeKind, ParamSpec, Patch, Prim, Timed, VoiceMode};

use crate::{DeviceDef, Preset};

const SR: f32 = 48_000.0;

/// What a preset measured.
#[derive(Clone, Debug)]
pub struct Report {
    pub device: String,
    pub preset: String,
    pub rms_db: f32,
    pub peak_db: f32,
    /// Percent of one core while playing (the least busy second, so that
    /// other work on the machine doesn't count).
    pub cpu: f32,
    pub latency: usize,
    pub problems: Vec<String>,
}

/// Percent of one core a device may need, of a Mac with Apple silicon. Nobody
/// knows which computer the tests run on elsewhere, and who else is using it.
const CPU_LIMIT: f32 = if cfg!(target_os = "macos") { 12.0 } else { 40.0 };

/// Check one family. Use from its test module:
/// `check::check(DEVICES, &pool)`; prints a table and panics on problems.
pub fn check(family: &[DeviceDef], samples: &SamplePool) {
    let mut bad = 0;
    for d in family {
        let p = (d.build)();
        let faults = structure(&p, &(d.presets)());
        for f in &faults {
            println!("  ✗ {}: {f}", d.id);
        }
        bad += faults.len();
        let mut presets = vec![Preset { name: "(default)", ..Default::default() }];
        presets.extend((d.presets)());
        for pr in presets {
            let mut r = measure(d.id, &p, &pr, samples);
            // Other programs can make a device look slow, never fast.
            for _ in 0..3 {
                if r.cpu <= CPU_LIMIT {
                    break;
                }
                let again = measure(d.id, &p, &pr, samples);
                if again.cpu < r.cpu {
                    r = again;
                }
            }
            println!(
                "{:<14} {:<26} rms {:>6.1} dB  peak {:>6.1} dB  cpu {:>5.2}%  latency {}",
                r.device, r.preset, r.rms_db, r.peak_db, r.cpu, r.latency
            );
            for f in &r.problems {
                println!("  ✗ {f}");
            }
            bad += r.problems.len();
        }
    }
    assert_eq!(bad, 0, "{bad} problems, see above");
}

/// Every knob of a patch, once.
pub(crate) fn params(p: &Patch, out: &mut Vec<ParamSpec>) {
    for n in &p.nodes {
        match &n.kind {
            NodeKind::Prim(Prim::Param(s)) if !out.iter().any(|o| o.name == s.name) => out.push(s.clone()),
            NodeKind::Sub(c) => params(c, out),
            _ => {}
        }
    }
}

/// Faceplate and preset data that refers to things that don't exist.
pub fn structure(p: &Patch, presets: &[Preset]) -> Vec<String> {
    let mut specs = Vec::new();
    params(p, &mut specs);
    let mut bad = Vec::new();
    let mut shown = HashSet::new();
    for s in &p.meta.sections {
        for name in &s.params {
            if !specs.iter().any(|k| k.name == *name) {
                bad.push(format!("section `{}` shows missing knob `{name}`", s.title));
            }
            shown.insert(name.clone());
        }
        if let Some(src) = &s.source
            && innards_engine::find_by_labels(p, src).is_none()
        {
            bad.push(format!("section `{}` looks at missing node `{src}`", s.title));
        }
    }
    for k in &specs {
        if !shown.contains(&k.name) {
            bad.push(format!("knob `{}` is in no section", k.name));
        }
        if k.doc.is_empty() {
            bad.push(format!("knob `{}` has no description", k.name));
        }
        if !(k.min..=k.max).contains(&k.default) {
            bad.push(format!("knob `{}` starts out of range", k.name));
        }
    }
    if p.meta.blurb.is_empty() || p.meta.category.is_empty() {
        bad.push("no category or blurb".into());
    }
    for pr in presets {
        for (name, v) in &pr.params {
            match specs.iter().find(|k| k.name == *name) {
                None => bad.push(format!("preset `{}` sets missing knob `{name}`", pr.name)),
                Some(k) if !(k.min..=k.max).contains(v) => {
                    bad.push(format!("preset `{}`: {name} = {v} is outside {}..{}", pr.name, k.min, k.max))
                }
                _ => {}
            }
        }
    }
    bad
}

/// Play a preset for three seconds (a chord, or test material through an
/// effect), then listen to the release.
pub fn measure(id: &str, p: &Patch, preset: &Preset, samples: &SamplePool) -> Report {
    let mut r = Report {
        device: id.into(),
        preset: preset.name.into(),
        rms_db: -200.0,
        peak_db: -200.0,
        cpu: 0.0,
        latency: 0,
        problems: Vec::new(),
    };
    let voice: VoiceMode = preset.voice.or(p.meta.voice).unwrap_or_default();
    let mut opts = CompileOptions::new(SR, 1);
    opts.samples = samples.clone();
    let (host, mut e) = match Host::new(p, opts, voice) {
        Ok(x) => x,
        Err(e) => {
            r.problems.push(format!("does not compile: {}", e.0));
            return r;
        }
    };
    for (k, v) in &preset.params {
        host.set_param(k, *v);
    }
    r.latency = host.latency();
    let effect = !p.inputs.is_empty();
    let drums = p.meta.category == "drums";
    let keys: &[u8] = if drums {
        &[36, 38, 42, 46]
    } else if voice.voices == 1 {
        &[40]
    } else {
        &[48, 55, 60, 64]
    };
    const N: usize = 480;
    let (mut left, mut right) = (Vec::new(), Vec::new());
    // The same second is played three times; each slice of it counts as its
    // quickest run, so that a busy machine disturbs the figure less.
    const SLICE: usize = 5;
    prefer_fast_cores();
    let mut busy = [Duration::MAX; 100 / SLICE];
    let mut started = thread_time();
    for step in 0..500 {
        let at = step * N;
        let mut evs: Vec<Timed> = Vec::new();
        if !effect {
            // Strike three times so that short sounds measure fairly too.
            if step % 100 == 0 && step < 300 {
                evs.extend(keys.iter().map(|k| Timed { frame: 0, event: Event::on(*k, 0.8) }));
            }
            if step % 100 == 90 && step < 300 {
                evs.extend(keys.iter().map(|k| Timed { frame: 0, event: Event::off(*k) }));
            }
        }
        let (il, ir) = if step < 300 { material(at, N) } else { (vec![0.0; N], vec![0.0; N]) };
        let ins: [&[f32]; 4] = [&il, &ir, &il, &ir];
        let ins = &ins[..p.inputs.len().min(4)];
        let (mut l, mut rr) = (vec![0.0; N], vec![0.0; N]);
        let clock = Clock { bpm: 120.0, beat: at as f64 / SR as f64 * 2.0, playing: true };
        if step % SLICE == 0 {
            started = thread_time();
        }
        e.process(&clock, ins, &evs, &mut [&mut l, &mut rr]);
        if step % SLICE == SLICE - 1 && step < 300 {
            let b = &mut busy[step % 100 / SLICE];
            *b = (*b).min(thread_time() - started);
        }
        left.extend(l);
        right.extend(rr);
    }
    r.cpu = busy.iter().sum::<Duration>().as_secs_f32() * 100.0;
    let body = 300 * N;
    let all = || left.iter().chain(&right);
    if !all().all(|x| x.is_finite()) {
        r.problems.push("produced NaN or infinity".into());
        return r;
    }
    let db = |x: f32| 20.0 * x.max(1e-10).log10();
    r.rms_db = db(((rms(&left[..body]).powi(2) + rms(&right[..body]).powi(2)) / 2.0).sqrt());
    r.peak_db = db(all().fold(0.0, |m, x| m.max(x.abs())));
    let quiet = if drums { -34.0 } else { -28.0 };
    if r.rms_db < quiet {
        r.problems.push(format!("too quiet: {:.1} dB RMS", r.rms_db));
    }
    if r.rms_db > -7.0 {
        r.problems.push(format!("too loud: {:.1} dB RMS", r.rms_db));
    }
    if r.peak_db > 3.0 {
        r.problems.push(format!("peaks at {:.1} dB", r.peak_db));
    }
    for (side, x) in [("left", &left), ("right", &right)] {
        let mean = x[..body].iter().sum::<f32>() / body as f32;
        if mean.abs() > 0.02 {
            r.problems.push(format!("{side} has a DC offset of {mean:.3}"));
        }
    }
    if r.cpu > CPU_LIMIT {
        r.problems.push(format!("needs {:.1}% of a core", r.cpu));
    }
    r
}

/// Ask for the cores an audio thread would run on.
fn prefer_fast_cores() {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, priority: i32) -> i32;
        }
        const USER_INTERACTIVE: u32 = 0x21;
        // SAFETY: takes plain numbers; an unknown class is refused.
        unsafe { pthread_set_qos_class_self_np(USER_INTERACTIVE, 0) };
    }
}

/// Processor time spent by this thread, which unlike the wall clock doesn't
/// run while other programs have the core.
#[cfg(unix)]
fn thread_time() -> Duration {
    #[repr(C)]
    struct Timespec {
        sec: i64,
        nsec: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: i32, out: *mut Timespec) -> i32;
    }
    const THREAD: i32 = if cfg!(target_os = "macos") { 16 } else { 3 };
    let mut t = Timespec { sec: 0, nsec: 0 };
    // SAFETY: a valid clock id and a pointer to a live struct of the layout
    // 64-bit Unix systems use.
    unsafe { clock_gettime(THREAD, &mut t) };
    Duration::new(t.sec as u64, t.nsec as u32)
}

#[cfg(not(unix))]
fn thread_time() -> Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}

/// A plucked chord progression over a kick: tones, transients, some width.
fn material(at: usize, n: usize) -> (Vec<f32>, Vec<f32>) {
    let mut out = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in at..at + n {
        let t = i as f32 / SR;
        let beat = (t * 2.0).fract() / 2.0;
        let kick = 0.5 * (-beat * 14.0).exp() * (std::f32::consts::TAU * (50.0 * beat + 6.0 * (1.0 - (-beat * 40.0).exp()))).sin();
        let mut c = [0.0f32; 2];
        for (k, f) in [220.0f32, 277.2, 329.6, 440.0].iter().enumerate() {
            let env = 0.09 * (-beat * 5.0).exp() + 0.03;
            for h in 1..=6 {
                let x = (std::f32::consts::TAU * f * h as f32 * t).sin() / h as f32;
                c[k % 2] += env * x;
                c[1 - k % 2] += env * 0.6 * x;
            }
        }
        out.0.push(kick + c[0]);
        out.1.push(kick + c[1]);
    }
    out
}
