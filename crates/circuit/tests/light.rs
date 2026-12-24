//! The light-controlled resistor, and the low-pass gate built around it.

mod support;

use innards_circuit::model::DiodeKind;
use innards_circuit::{Circuit, CircuitSim, Part, PartKind, Wire};
use support::*;

/// A circuit from parts and the nets their terminals belong to.
fn wired(parts: &[(&str, PartKind, &[i32])]) -> Circuit {
    let mut c = Circuit::default();
    for (id, (label, kind, nets)) in (1..).zip(parts) {
        let part = Part { id, label: label.to_string(), kind: kind.clone(), at: [id as i32 * 20, 0], rot: 0, flip: false };
        // Every terminal has a column to itself, every net a row.
        for (t, (at, net)) in (0..).zip(part.terminal_points().iter().zip(*nets)) {
            let x = if at[0] < part.at[0] { part.at[0] - 5 - t } else { part.at[0] + 5 + t };
            let row = 100 + 2 * net;
            c.wires.push(Wire { points: vec![*at, [x, at[1]], [x, row], [-100, row]] });
        }
        c.parts.push(part);
    }
    c
}

const CELL: PartKind = PartKind::Opto { dark: 10e6, lit: 1e3, fall: 0.2 };
/// In series with the photoresistor, ohms.
const LOAD: f64 = 10e3;

/// The first input drives its value times 10 mA through the light; the
/// output is the voltage of the photoresistor, fed with 1 V behind [`LOAD`].
fn bench(cell: PartKind, sr: f32, os: u32) -> Bench {
    Bench::new(driven(PartKind::Input { volts: 1.0, ohms: 100.0 }, cell), sr, os)
}

fn driven(by: PartKind, cell: PartKind) -> Circuit {
    use PartKind::*;
    wired(&[
        ("Light", by, &[1]),
        ("U", OpAmp { rail: 12.0 }, &[1, 2, 3]),
        ("Sense", Resistor(100.0), &[2, 0]),
        ("LD", cell, &[3, 2, 4, 0]),
        ("Load", Resistor(LOAD), &[5, 4]),
        ("One", Rail(1.0), &[5]),
        ("Ground", Ground, &[0]),
        ("Out", Output { gain: 1.0, ac: false }, &[4]),
    ])
}

fn ohms(v: f32) -> f64 {
    LOAD * v as f64 / (1.0 - v as f64)
}

/// Run with steady light and return the resistance over time.
fn shine(b: &mut Bench, light: f32, seconds: f32) -> Vec<f64> {
    // The op-amp's offset would leave a glimmer.
    let light = if light == 0.0 { -0.01 } else { light };
    let n = (seconds * b.sr) as usize;
    b.run(&[&vec![light; n]], n)[0].iter().map(|v| ohms(*v)).collect()
}

fn near(a: f64, b: f64, by: f64) -> bool {
    (a / b - 1.0).abs() < by
}

#[test]
fn resistance_follows_the_light_by_a_power_law() {
    let mut b = bench(CELL, SR, 2);
    // It takes long for the last trace to go.
    let dark = *shine(&mut b, 0.0, 15.0).last().unwrap();
    assert!(near(dark, 10e6, 0.02), "{dark} ohms in the dark");
    for light in [0.001f32, 0.01, 0.1, 1.0, 4.0] {
        let is = *shine(&mut b, light, 1.0).last().unwrap();
        // The op-amp's offset adds 2 uA.
        let theory = 1.0 / (1e-7 + (1e-3 - 1e-7) * (light as f64 + 2e-4).powf(0.75));
        println!("{light} x 10 mA: {is:.0} ohms, theory {theory:.0}");
        assert!(near(is, theory, 0.02), "{light}: {is} ohms, theory {theory}");
    }
}

/// The times promised where the part is described, whatever the rates.
#[test]
fn it_wakes_and_fades_alike_at_every_rate() {
    for sr in [44_100.0, 48_000.0, 96_000.0] {
        for os in [1, 2, 4] {
            let mut b = bench(CELL, sr, os);
            let when = |r: &[f64], there: &dyn Fn(f64) -> bool| r.iter().position(|r| there(*r)).unwrap() as f64 / sr as f64;
            shine(&mut b, 0.0, 3.0);
            let up = when(&shine(&mut b, 1.0, 1.0), &|r| r < 1e3 / 0.9);
            let r = shine(&mut b, 0.0, 2.5);
            // Without what still conducts in the dark.
            let to = |ohms: f64| when(&r, &|r| 1.0 / r - 1e-7 < 1.0 / ohms);
            let times = [to(1e4), to(1e5), to(1e6)];
            println!("{sr} x{os}: up {:.2} ms, 10x {:.1} ms, 100x {:.1} ms, 1000x {:.1} ms", up * 1e3, times[0] * 1e3, times[1] * 1e3, times[2] * 1e3);
            // Filters for oversampling are a tenth of a millisecond late.
            assert!((up - 0.003).abs() < 0.0002, "{sr} x{os}: up in {up} s");
            assert!((times[1] - 0.2).abs() < 0.001, "{sr} x{os}: down in {} s", times[1]);
            // lit * (1 + t / T)^3, so tenfold steps take longer and longer.
            let t = 0.2 / (100f64.cbrt() - 1.0);
            assert!((times[0] - t * (10f64.cbrt() - 1.0)).abs() < 0.001 && (times[2] - 9.0 * t).abs() < 0.004, "{times:?}");
        }
    }
}

/// `fall` means the same for quick and slow parts; more light works faster.
#[test]
fn slow_and_quick_ones() {
    for fall in [0.01f64, 0.05, 1.0] {
        let mut b = bench(PartKind::Opto { dark: 1e9, lit: 1e3, fall }, SR, 1);
        shine(&mut b, 1.0, 1.0);
        let r = shine(&mut b, 0.0, 1.5 * fall as f32);
        let is = r.iter().position(|r| *r > 1e5).unwrap() as f64 / SR as f64;
        assert!(near(is, fall, 0.01), "{is} s instead of {fall}");
    }
    let rise = |light: f32| {
        let mut b = bench(CELL, SR, 1);
        let r = shine(&mut b, light, 0.5);
        let end = 1.1 * r.last().unwrap();
        r.iter().position(|r| *r < end).unwrap()
    };
    assert!(rise(0.01) > rise(0.1) && rise(0.1) > rise(1.0) && rise(1.0) > rise(4.0));
}

/// Another circuit in its place, or the bench's twin, must not fall dark.
#[test]
fn the_light_is_remembered_when_state_is_handed_on() {
    let lit = |b: &mut Bench| {
        shine(b, 1.0, 0.2);
        shine(b, 0.0, 0.1);
    };
    let mut b = bench(CELL, SR, 2);
    lit(&mut b);
    let mut copy = bench(CELL, SR, 2);
    copy.sim.copy_state_from(&b.sim);
    let mut twin = bench(CELL, SR, 2);
    let state: Vec<f32> = b.sim.state().collect();
    assert_eq!(state.len(), b.sim.state_len());
    twin.sim.set_state(&state);
    let is = shine(&mut b, 0.0, 0.1);
    for other in [&mut copy, &mut twin] {
        let r = shine(other, 0.0, 0.1);
        // Filters for oversampling start afresh.
        assert!(r.iter().zip(&is).skip(100).all(|(a, b)| near(*a, *b, 1e-3)), "{} instead of {}", r[100], is[100]);
    }
    b.sim.reset();
    let r = shine(&mut b, 0.0, 0.01);
    assert!(r.iter().all(|r| *r > 0.5e6), "reset puts the light out: {}", r[0]);
}

/// Light that is on from the start has been on for ever.
#[test]
fn it_starts_settled() {
    let c = driven(PartKind::Rail(0.5), CELL);
    let r = Bench::new(c, SR, 2).run(&[], 4_800);
    let theory = 1.0 / (1e-7 + (1e-3 - 1e-7) * 0.5f64.powf(0.75));
    assert!(r[0].iter().all(|v| near(ohms(*v), theory, 0.01)), "{} instead of {theory}", ohms(r[0][0]));
}

/// A light that is switched by its own photoresistor has no resting state at
/// all, and files contain what they like.
#[test]
fn hopeless_ones_stay_finite() {
    use PartKind::*;
    let dog = |cell: PartKind| {
        wired(&[
            ("In", Input { volts: 5.0, ohms: 1e3 }, &[4]),
            ("B", Rail(9.0), &[1]),
            ("R", Resistor(1e3), &[1, 2]),
            ("LD", cell, &[2, 0, 2, 0]),
            ("R2", Resistor(1e3), &[4, 2]),
            ("D", Diode(DiodeKind::Silicon), &[2, 4]),
            ("G", Ground, &[0]),
            ("Out", Output { gain: 1.0, ac: true }, &[2]),
        ])
    };
    let odd = [0.0, -5.0, f64::NAN, f64::INFINITY, 1e-300, 1e300, 1.0];
    for a in odd {
        for b in odd {
            for f in odd {
                let c = dog(Opto { dark: a, lit: b, fall: f });
                let Ok(sim) = CircuitSim::new(&c, SR, 2) else { continue };
                drop(sim);
                let mut b = Bench::new(c, SR, 2);
                let y = b.run(&[&noise(480)], 480);
                assert!(y[0].iter().all(|v| v.is_finite() && v.abs() < 100.0), "{a} {f}");
            }
        }
    }
}

/// Levels of a low and a high tone going through the gate together.
struct Rings {
    y: Vec<f32>,
}

const LOW: f32 = 110.0;
const HIGH: f32 = 3520.0;

impl Rings {
    fn new(b: &mut Bench, control: &[f32]) -> Rings {
        let n = control.len();
        let x: Vec<f32> = sine(LOW, 0.3, SR, n).iter().zip(sine(HIGH, 0.3, SR, n)).map(|(a, b)| a + b).collect();
        Rings { y: b.run(&[&x, control], n).swap_remove(0) }
    }
    /// Decibels of both at this second.
    fn at(&self, t: f32) -> (f32, f32) {
        let from = (t * SR) as usize;
        // Whole periods of both.
        let w = &self.y[from..from + 1_309];
        (db(level_at(w, LOW, SR) / 0.3), db(level_at(w, HIGH, SR) / 0.3))
    }
}

/// Struck by a pulse of 5 ms the gate opens at once and rings down: quieter
/// and darker together, fast at first and then with a long tail.
#[test]
fn a_struck_gate_gets_darker_as_it_gets_quieter() {
    for gate in [0.0, 0.5, 1.0] {
        let mut b = Bench::stock("low-pass-gate", 2);
        b.set("Gate", gate).set("Open", 0.0);
        let r = Rings::new(&mut b, &hits(SR, (1.5 * SR) as usize, &[0.1], 0.005));
        println!("gate {gate}: {:?}", b.sim.newton_stats());
        let levels: Vec<(f32, f32)> = [0.105, 0.15, 0.2, 0.3, 0.5, 0.8, 1.2].iter().map(|t| r.at(*t)).collect();
        println!("  {levels:.1?}");
        let open = levels[0];
        assert!(open.0 > -4.0 && open.1 > -4.5, "gate {gate} opens: {open:?}");
        for w in levels.windows(2) {
            assert!(w[1].0 < w[0].0 + 0.1 && w[1].1 < w[0].1, "gate {gate} rings down: {w:?}");
        }
        // A pure volume control treats both alike, the others do not.
        let dark = |l: (f32, f32)| l.0 - l.1;
        let gone = dark(levels[3]) - dark(open);
        assert!(if gate == 1.0 { gone < 8.0 } else { gone > 25.0 }, "gate {gate}: {gone} dB darker");
        // The last 0.4 s take less away than the 0.3 s before.
        assert!(levels[4].0 - levels[5].0 > levels[5].0 - levels[6].0, "gate {gate} has a tail");
    }
}

/// A tone through the gate at several steady lights.
#[test]
fn more_light_opens_the_gate() {
    let tones = [50.0, 200.0, 1_000.0, 5_000.0, 15_000.0];
    for gate in [0.0, 0.5, 1.0] {
        let mut last = [-200.0f32; 5];
        for open in [0.0, 0.1, 0.2, 0.4, 0.7, 1.0] {
            let mut b = Bench::stock("low-pass-gate", 2);
            b.set("Gate", gate).set("Open", open);
            b.run(&[], 24_000);
            let is = tones.map(|hz| db(level_at(&b.tone(hz, 0.3, 0.4, 0.2), hz, SR) / 0.3));
            println!("gate {gate} open {open}: {is:.1?}");
            for k in 0..5 {
                // The corner of the filter may ring a little.
                assert!(is[k] > last[k] - 1.5 && is[k] < 2.0, "gate {gate}, open {open}: {is:?} after {last:?}");
            }
            last = is;
        }
        assert!(last.iter().all(|l| *l > -4.0), "gate {gate} opens all the way: {last:?}");
    }
}

/// Control signals as fast and as loud as they come, with every knob
/// position, neither break the gate nor cost it its balance.
#[test]
fn furious_control_is_survived() {
    let n = 24_000;
    for hz in [30.0, 997.0, 9_000.0, 23_000.0] {
        for (gate, open) in [(0.0, 0.0), (0.5, 0.3), (1.0, 1.0)] {
            for os in [1, 2, 4] {
                let mut b = Bench::stock("low-pass-gate", os);
                b.set("Gate", gate).set("Open", open);
                let square: Vec<f32> = sine(hz, 1.0, SR, n).iter().map(|v| v.signum()).collect();
                let y = b.run(&[&sine(440.0, 1.0, SR, n), &square], n).swap_remove(0);
                let s = b.sim.newton_stats();
                assert!(y.iter().all(|v| v.is_finite()) && peak(&y) < 2.5, "{hz} Hz, gate {gate}: {}", peak(&y));
                assert!(s.recoveries == 0 && s.unconverged * 1_000 < s.steps, "{hz} Hz, gate {gate}, x{os}: {s:?}");
            }
        }
    }
}

/// Several lights on one string, dark and lit by turns: the nodes between
/// them hang on nothing but the diodes.
#[test]
fn lights_on_a_string_are_solved_easily() {
    use PartKind::*;
    let c = wired(&[
        ("In", Input { volts: 5.0, ohms: 1e3 }, &[1]),
        ("U", OpAmp { rail: 12.0 }, &[1, 2, 3]),
        ("LD1", CELL, &[3, 4, 6, 0]),
        ("LD2", CELL, &[4, 5, 6, 0]),
        ("LD3", CELL, &[5, 2, 6, 0]),
        ("Sense", Resistor(470.0), &[2, 0]),
        ("Load", Resistor(LOAD), &[1, 6]),
        ("G", Ground, &[0]),
        ("Out", Output { gain: 1.0, ac: true }, &[6]),
    ]);
    let mut b = Bench::new(c, SR, 2);
    b.run(&[&sine(97.0, 0.7, SR, 48_000)], 48_000);
    let s = b.sim.newton_stats();
    assert!(s.unconverged == 0 && s.recoveries == 0 && s.average() < 1.3, "{s:?}");
}
