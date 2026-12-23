use innards_dsp::SamplePool;
use innards_dsp::testkit::{peak, rms, sine};

use super::DEVICES;
use super::bench::*;
use crate::check;

fn list(v: &[f32]) -> String {
    v.iter().map(|x| format!("{x:6.1}")).collect::<Vec<_>>().join(" ")
}

const OCTAVES: [f32; 9] = [44.0, 88.0, 177.0, 354.0, 707.0, 1414.0, 2828.0, 5657.0, 11314.0];

/// Energy in the octaves around 62, 125 … 8k Hz, dB relative to the sum.
fn octaves(y: &[f32]) -> Vec<f32> {
    let total = band(y, 20.0, 20_000.0);
    OCTAVES.windows(2).map(|w| band(y, w[0], w[1]) - total).collect()
}

/// A figure or two about one take.
fn describe(y: &[f32]) -> String {
    format!("{:6.1} LUFS  peak {:5.1}  crest {:4.1}  octaves {}", lufs(y), db(peak(y)), db(peak(y)) - db(rms(y)), list(&octaves(y)))
}

/// Everything there is to know about an amplifier, for the person tuning it.
#[test]
#[ignore = "prints, doesn't judge"]
fn bench_amps() {
    let di = riff();
    let four: Vec<Pluck> = [48.0, 55.0, 60.0, 64.0].iter().map(|k| pluck(0.0, *k, 0.9)).collect();
    println!("four-note chord: rms {:.1}", db(rms(&guitar(1.0, &four))));
    println!("guitar          {}", describe(&di));
    let chord = guitar(1.5, &power_chord(0.0, 40.0, 1.4));
    let mutes = guitar(1.6, &chugs(8, 40.0));
    println!("mutes           {}", describe(&mutes));
    for id in ["crunchamp", "highgain"] {
        println!("== {id}");
        println!("chord           {}", describe(&play(id, &[], &chord)));
        println!("mutes           {}", describe(&play(id, &[], &mutes)));
        for knob in ["gain", "master", "input"] {
            for v in if knob == "input" { [-12.0, -6.0, 0.0, 6.0, 12.0] } else { [0.0, 2.5, 5.0, 7.5, 10.0] } {
                let y = play(id, &[(knob, v), ("room", 0.0)], &di);
                let s = sine(220.0, 0.2, SR, frames(1.0));
                let t = play(id, &[(knob, v), ("room", 0.0), ("speaker", 1.0)], &s);
                println!("{knob:>7} {v:5.1}  {}  harm {}", describe(&y), list(&harmonics(&t[frames(0.4)..], 220.0, 7)[1..]));
            }
        }
        let at = [40.0, 60.0, 80.0, 110.0, 160.0, 250.0, 400.0, 600.0, 900.0, 1400.0, 2000.0, 3000.0, 4000.0, 5000.0, 6500.0, 8000.0, 10000.0];
        println!("  Hz {}", list(&at));
        println!("  dB {}", list(&response(id, &[("room", 0.0), ("gain", 2.0), ("master", 2.0)], 0.002, &at)));
    }
}

#[test]
fn every_device_passes() {
    check::check(DEVICES, &SamplePool::default());
}

#[test]
#[ignore = "prints, doesn't judge"]
fn bench_cpu() {
    let x = riff();
    for d in DEVICES {
        let mut r = Rig::new(d.id, &[]);
        let two: Vec<f32> = (0..3).map(|_| cpu(&mut r, &x)).collect();
        println!("{:<12} {two:5.2?} %", d.id);
    }
}

#[test]
#[ignore = "prints, doesn't judge"]
fn bench_kernels() {
    use innards_dsp::Config;
    use innards_engine::PatchBuilder;
    let x = riff();
    for k in ["dcblock", "delay", "eqband", "eq8", "room", "gate", "spring", "follow", "comp", "tremolo", "lfo", "osc", "slew", "instep", "svf"] {
        let mut b = PatchBuilder::new("t");
        let (l, r) = (b.input("left"), b.input("right"));
        let d = innards_dsp::KernelSpec::new(k).def().unwrap();
        let mut out = b.add(l, r);
        for n in 0..10 {
            let mut w = vec![(d.inputs[0].name, l)];
            if d.inputs.get(1).is_some_and(|p| p.name == "right") {
                w.push(("right", r));
            }
            let c = b.kernel(&format!("k{n}"), k, Config::default(), &w);
            out = b.add(out, c.first());
        }
        b.output("left", out);
        b.output("right", out);
        let (host, engine) = innards_engine::Host::new(&b.build(), innards_engine::CompileOptions::new(SR, 1), Default::default()).unwrap();
        let mut r = Rig::from(host, engine);
        println!("{k:<10} {:.3} %", cpu(&mut r, &x) / 10.0);
    }
}
