//! Nothing a user or a broken neighbour does may stop the sound for good:
//! outputs stay finite and bounded, and the circuit comes back afterwards.

mod support;

use innards_circuit::{Circuit, CircuitSim, Part, PartKind, Wire, stock};
use support::*;

/// No circuit in the library gets louder than this from a sane input, not
/// even with parts missing: supplies and output gains see to that.
const LOUD: f32 = 100.0;

fn assert_sound(y: &[Vec<f32>], limit: f32, what: &str) {
    for o in y {
        assert!(o.iter().all(|v| v.is_finite()), "{what}: not finite");
        assert!(peak(o) < limit, "{what}: peak {}", peak(o));
    }
}

/// `x` on every audio input.
fn feed(b: &mut Bench, x: &[f32]) -> Vec<Vec<f32>> {
    let audio = b.circuit.inputs().iter().filter(|p| p.min < 0.0).count();
    b.run(&vec![x; audio], x.len())
}

/// Something for everybody: tone, noise, clicks.
fn mixture(sr: f32, n: usize) -> Vec<f32> {
    let clicks = |i: usize| if i % 1_111 < 40 { 0.8 } else { 0.0 };
    let tone = sine(220.0, 0.5, sr, n);
    tone.iter().zip(noise(n)).enumerate().map(|(i, (t, r))| t + 0.2 * r + clicks(i)).collect()
}

#[test]
fn every_rate_and_corner_of_the_panel() {
    for s in stock::all() {
        for sr in [22_050.0, 44_100.0, 96_000.0, 192_000.0] {
            for os in [1, 2, 4] {
                let n = (sr * 0.03) as usize;
                let x = mixture(sr, n);
                let mut b = Bench::new(s.circuit.clone(), sr, os);
                for knobs in [0.0, 1.0, 0.0] {
                    let y = feed(b.set_all(knobs), &x);
                    assert_sound(&y, LOUD, &format!("{} at {sr} x{os}, knobs {knobs}", s.key));
                }
                assert_eq!(b.sim.newton_stats().recoveries, 0, "{} at {sr} x{os}", s.key);
            }
        }
    }
}

#[test]
fn each_knob_at_each_end() {
    let x = mixture(SR, 1_440);
    for s in stock::all() {
        let mut b = Bench::new(s.circuit.clone(), SR, 2);
        for pot in b.pots() {
            let was = b.at(&pot);
            for v in [0.0, 1.0, was] {
                let y = feed(b.set(&pot, v), &x);
                assert_sound(&y, LOUD, &format!("{}, {pot} at {v}", s.key));
            }
        }
        let stats = b.sim.newton_stats();
        assert!(stats.recoveries == 0 && stats.unconverged * 500 < stats.steps, "{}: {stats:?}", s.key);
    }
}

/// Garbage on every port, pots included, then normal service.
#[test]
fn garbage_in_sound_out() {
    let garbage = [
        f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, f32::MIN, 1e30, -1e30, 1e6, -1e6,
        f32::MIN_POSITIVE, 1e-45, -0.0, 0.0, 100.0, -100.0,
    ];
    for s in stock::all() {
        let mut b = Bench::new(s.circuit.clone(), SR, 2);
        let ports = b.circuit.inputs().len();
        let mut seed = 1u32;
        for stretch in [1, 7, 150] {
            let mess: Vec<Vec<f32>> = (0..ports)
                .map(|_| {
                    let mut pick = 0;
                    (0..2_400)
                        .map(|i| {
                            if i % stretch == 0 {
                                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                                pick = (seed >> 16) as usize % garbage.len();
                            }
                            garbage[pick]
                        })
                        .collect()
                })
                .collect();
            let refs: Vec<&[f32]> = mess.iter().map(Vec::as_slice).collect();
            let y = b.run_ports(&refs, 2_400);
            assert_sound(&y, 1.001e4, &format!("{}, garbage", s.key));
        }
        // Three seconds later nobody can tell.
        let x = mixture(SR, 3 * SR as usize);
        let after = feed(&mut b, &x);
        let mut fresh = Bench::new(s.circuit.clone(), SR, 2);
        let clean = feed(&mut fresh, &x);
        let tail = x.len() - 24_000;
        for (a, c) in after.iter().zip(&clean) {
            let off = db(rms(&a[tail..])) - db(rms(&c[tail..]));
            println!("{}: {off:.2} dB off after garbage, {:?}", s.key, b.sim.newton_stats());
            assert!(off.abs() < 1.0, "{}: {off} dB off after garbage", s.key);
        }
    }
}

/// Mismatched buffers are the caller's mistake, but never a panic.
#[test]
fn missing_and_short_buffers() {
    for s in stock::all() {
        let mut b = Bench::new(s.circuit.clone(), SR, 2);
        b.sim.process(&[], &mut []);
        let mut y = [1.0f32; 100];
        b.sim.process(&[], &mut [&mut y]);
        assert!(y.iter().all(|v| v.is_finite()));
        b.sim.process(&[&[0.5; 10]], &mut [&mut y]);
        assert!(y.iter().all(|v| v.is_finite()));
        let (mut a, mut c, mut d, mut e) = ([1.0f32; 9], [1.0f32; 9], [1.0f32; 9], [1.0f32; 9]);
        let none: [&[f32]; 12] = [&[]; 12];
        b.sim.process(&none, &mut [&mut a, &mut c, &mut d, &mut e]);
        assert!(e.iter().all(|v| *v == 0.0));
    }
}

/// Every edit a user might make by accident: any part pulled out, any value
/// off by a thousand. It has to keep playing, with bounded work per step.
#[test]
fn any_part_missing_or_wrong() {
    let x = sine(200.0, 0.5, SR, 960);
    let (mut variants, mut steps, mut lost) = (0, 0, 0);
    for s in stock::all() {
        for i in 0..s.circuit.parts.len() {
            for what in ["without", "1000 times", "a thousandth of"] {
                let Some(c) = spoil(&s.circuit, i, what) else { continue };
                let label = format!("{}, {what} {}", s.key, s.circuit.parts[i].label);
                let mut b = Bench::new(c, SR, 2);
                let y = feed(&mut b, &x);
                assert_sound(&y, LOUD, &label);
                let stats = b.sim.newton_stats();
                assert!(stats.worst < 400, "{label}: {stats:?}");
                variants += 1;
                steps += stats.steps;
                lost += stats.unconverged + stats.recoveries;
            }
        }
    }
    println!("{variants} spoilt circuits, {lost} of {steps} steps given up on");
    assert!(lost * 1_000 < steps);
}

fn spoil(c: &Circuit, part: usize, what: &str) -> Option<Circuit> {
    let mut c = c.clone();
    let factor = match what {
        "without" => {
            c.parts.remove(part);
            return Some(c);
        }
        "1000 times" => 1e3,
        _ => 1e-3,
    };
    match &mut c.parts[part].kind {
        PartKind::Resistor(v) | PartKind::Capacitor(v) | PartKind::Inductor(v) => *v *= factor,
        _ => return None,
    }
    Some(c)
}

/// Values no part ever had.
#[test]
fn absurd_values() {
    let x = sine(200.0, 0.5, SR, 960);
    for s in stock::all() {
        for v in [0.0, -1e3, f64::NAN, f64::INFINITY, 1e300, 1e-300] {
            let mut c = s.circuit.clone();
            for p in &mut c.parts {
                if let PartKind::Resistor(w) | PartKind::Capacitor(w) | PartKind::Inductor(w) = &mut p.kind {
                    *w = v;
                }
            }
            // Refusing is fine, as long as it says so.
            if let Ok(mut sim) = innards_circuit::CircuitSim::new(&c, SR, 2) {
                let mut y = vec![0.0; x.len()];
                sim.process(&[&x], &mut [&mut y]);
                assert_sound(&[y], 1.001e4, &format!("{} with all values {v}", s.key));
            }
        }
    }
}

/// Files come from strangers: a circuit that nobody could draw is refused
/// before it takes the memory it asks for.
#[test]
fn a_monstrous_circuit_is_refused_at_once() {
    let part = |id: u32, kind: PartKind, at| Part { id, label: String::new(), kind, at, rot: 0, flip: false };
    let many = |n: u32, kind: &PartKind, apart: i32| Circuit {
        parts: (0..n).map(|i| part(i + 1, kind.clone(), [i as i32 * apart, 0])).collect(),
        ..Default::default()
    };
    let r = PartKind::Resistor(1e3);
    let amp = PartKind::OpAmp { rail: 9.0 };
    let c = PartKind::Capacitor(1e-6);
    for (what, circuit) in [
        ("nets", many(40_000, &r, 10)),
        ("nets within the number of parts", many(1_400, &r, 10)),
        ("amplifiers on one spot", many(1_400, &amp, 0)),
        ("capacitors on one spot", many(1_400, &c, 0)),
        ("corners", Circuit { wires: vec![Wire { points: (0..100_000).map(|i| [i, i % 2]).collect() }], ..Default::default() }),
    ] {
        let start = std::time::Instant::now();
        let error = CircuitSim::new(&circuit, SR, 1).err().unwrap_or_default();
        assert!(error.contains("too large"), "{what}: {error}");
        assert!(start.elapsed().as_secs_f32() < 1.0, "{what} took {:?}", start.elapsed());
    }
    // What is large, but can be drawn, still runs.
    assert!(CircuitSim::new(&many(300, &c, 0), SR, 1).is_ok());
}

/// Another circuit in the same place starts at rest, not with the charges of
/// parts that happen to have the same numbers.
#[test]
fn a_circuit_in_the_place_of_another_does_not_take_its_charges() {
    let of = |key: &str| stock::by_key(key).unwrap().circuit;
    let (old, new) = (of("triode-preamp"), of("inverter-drive"));
    let was = CircuitSim::new(&old, SR, 1).unwrap();
    let burst = |c: &Circuit| {
        let mut b = Bench::new(c.clone(), SR, 1);
        b.sim.copy_state_from(&was);
        peak(&feed(&mut b, &vec![0.0; 4_800])[0])
    };
    let fresh = new.renumbered_after(&old);
    assert!(burst(&new) > 5.0, "the trap is gone: {}", burst(&new));
    assert!(burst(&fresh) < 0.2, "{}", burst(&fresh));
    let names = |c: &Circuit| c.inputs().iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&fresh), names(&new));
    assert!(fresh.parts.iter().all(|p| old.part(p.id).is_none()));
}

#[test]
fn a_new_part_gets_a_number_even_after_the_highest() {
    let mut c = stock::all()[0].circuit.clone();
    c.parts[0].id = u32::MAX;
    let id = c.fresh_id();
    assert!(c.part(id).is_none() && id > 0);
}
