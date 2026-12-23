//! The simulator as a citizen of the audio thread.

mod support;

use innards_circuit::model::{BjtKind, DiodeKind, Taper};
use innards_circuit::{Circuit, CircuitSim, Part, PartKind, Pt, Wire, stock};
use support::*;

/// A circuit from parts and wires, all upright.
fn build(parts: &[(&str, PartKind, Pt)], wires: &[&[Pt]]) -> Circuit {
    Circuit {
        parts: (1..)
            .zip(parts)
            .map(|(id, (label, kind, at))| Part {
                id,
                label: label.to_string(),
                kind: kind.clone(),
                at: *at,
                rot: 0,
                flip: false,
            })
            .collect(),
        wires: wires.iter().map(|w| Wire { points: w.to_vec() }).collect(),
        ..Default::default()
    }
}

fn volts_at(sim: &CircuitSim, c: &Circuit, label: &str, terminal: usize) -> f32 {
    let i = c.parts.iter().position(|p| p.label == label).unwrap();
    sim.net_voltages()[sim.netlist().terminals[i][terminal]]
}

/// Starting is silent: the circuit is at rest from the first sample.
#[test]
fn no_thump_at_the_start() {
    for s in stock::all() {
        for os in [1, 2] {
            let mut b = Bench::stock(s.key, os);
            let y = b.run(&[], 4_800);
            let loudest = y.iter().map(|y| peak(y)).fold(0.0, f32::max);
            assert!(loudest < 2e-3, "{} at {os}x thumps: {loudest}", s.key);
        }
    }
}

#[test]
fn reset_repeats_exactly() {
    let x = noise(4_800);
    for s in stock::all() {
        let mut b = Bench::stock(s.key, 2);
        let first = b.run(&[&x], 4_800);
        b.sim.reset();
        let again = b.run(&[&x], 4_800);
        let worst = first.iter().zip(&again).flat_map(|(a, b)| a.iter().zip(b))
            .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(worst < 1e-3 * (1.0 + peak(&first[0])), "{}: differs by {worst}", s.key);
    }
}

/// Two oversampling factors must agree about what the circuit does.
#[test]
fn oversampling_changes_little() {
    for key in ["tone-stack", "overdrive", "transistor-ladder", "triode-preamp", "kick"] {
        let audio = |os| {
            let mut b = Bench::stock(key, os);
            let n = 24_000;
            let x = if key == "kick" { hits(SR, n, &[0.02], 0.005) } else { sine(200.0, 0.5, SR, n) };
            (b.run(&[&x], n).swap_remove(0), b.sim.latency())
        };
        let ((a, la), (b, lb)) = (audio(2), audio(4));
        let n = 20_000;
        let (a, b) = (&a[la..la + n], &b[lb..lb + n]);
        let gap = rms(&a.iter().zip(b).map(|(a, b)| a - b).collect::<Vec<_>>()) / rms(b);
        println!("{key}: 2x and 4x differ by {:.1} dB, latency {la} and {lb}", db(gap));
        assert!(gap < 0.05, "{key}: {gap}");
        assert_eq!(Bench::stock(key, 1).sim.latency(), 0);
    }
}

/// What folds back into the audio band when clipping a high note.
#[test]
fn oversampling_tames_aliasing() {
    let alias = |os| {
        let mut b = Bench::stock("diode-clipper", os);
        b.set("Drive", 1.0);
        let hz = 5_013.0;
        let y = b.tone(hz, 1.0, 0.1, 0.5);
        // The 9th harmonic at 45117 Hz lands on 2883 Hz.
        db(level_at(&y, 2_883.0, SR) / level_at(&y, hz, SR))
    };
    let levels = [1, 2, 4].map(alias);
    println!("alias of the 9th harmonic: {levels:.1?} dB at 1x, 2x, 4x");
    assert!(levels[1] < levels[0] - 15.0 && levels[1] < -60.0);
}

#[test]
fn block_size_does_not_matter() {
    let x = sine(150.0, 0.8, SR, 3_000);
    let mut whole = Bench::stock("fuzz-silicon", 2);
    let mut a = vec![0.0; x.len()];
    whole.sim.process(&[&x], &mut [&mut a]);
    let b = Bench::stock("fuzz-silicon", 2).run(&[&x], x.len()).swap_remove(0);
    assert_eq!(a, b);
}

/// A pot swept by a stepped controller must not crackle.
#[test]
fn pots_move_without_zipper() {
    let n = SR as usize;
    // Silence with DC standing on the pots of these would expose clicks.
    for key in ["transistor-ladder", "ota-filter", "overdrive", "valve-preamp"] {
        let mut b = Bench::stock(key, 2);
        let ports = b.circuit.inputs();
        let x = sine(100.0, 0.3, SR, n);
        let rows: Vec<Vec<f32>> = ports
            .iter()
            .map(|p| {
                if p.min < 0.0 {
                    return x.clone();
                }
                (0..n).map(|i| 0.5 + 0.3 * sine_at(2.0 * (i / 64 * 64) as f32 / SR)).collect()
            })
            .collect();
        let refs: Vec<&[f32]> = rows.iter().map(|r| r.as_slice()).collect();
        let y = &b.run_ports(&refs, n)[0][n / 4..];
        // Clicks are broadband: look at what is left above 8 kHz.
        let hiss = |y: &[f32]| {
            let mut d = y.to_vec();
            for _ in 0..4 {
                d = d.windows(2).map(|w| 0.5 * (w[1] - w[0])).collect();
            }
            rms(&d)
        };
        let ratio = db(hiss(y) / rms(y));
        println!("{key}: {ratio:.1} dB of fizz while turning every knob");
        assert!(ratio < -62.0, "{key}: {ratio}");
    }
}

fn sine_at(turns: f32) -> f32 {
    (std::f32::consts::TAU * turns).sin()
}

/// The cutoff wobbled at 1 kHz stays finite and does modulate.
#[test]
fn cutoffs_can_be_driven_at_audio_rate() {
    let n = SR as usize / 2;
    for key in ["transistor-ladder", "diode-ladder", "screaming-filter", "ota-filter", "state-variable"] {
        let mut b = Bench::stock(key, 2);
        let ports = b.circuit.inputs();
        let rows: Vec<Vec<f32>> = ports
            .iter()
            .map(|p| match p.name.as_str() {
                "In" => sine(3_000.0, 0.5, SR, n),
                "Cutoff" => sine(1_000.0, 0.4, SR, n).iter().map(|v| 0.5 + v).collect(),
                _ => vec![0.2; n],
            })
            .collect();
        let refs: Vec<&[f32]> = rows.iter().map(|r| r.as_slice()).collect();
        let y = &b.run_ports(&refs, n)[0][n / 2..];
        let side = level_at(y, 2_000.0, SR) / level_at(y, 3_000.0, SR);
        assert!(peak(y) < 5.0 && side > 0.05, "{key}: {} {side}", peak(y));
        assert_eq!(b.sim.newton_stats().recoveries, 0);
    }
}

/// Swapping in an edited circuit keeps the charge on the capacitors.
#[test]
fn edits_carry_the_state_over() {
    for key in ["transistor-ladder", "valve-preamp", "kick", "lc-resonator"] {
        let circuit = stock::by_key(key).unwrap().circuit;
        let n = 9_600;
        let x = if key == "kick" { hits(SR, 2 * n, &[0.02], 0.01) } else { sine(120.0, 0.5, SR, 2 * n) };
        let mut whole = Bench::new(circuit.clone(), SR, 2);
        let want = whole.run(&[&x], 2 * n).swap_remove(0);

        let mut old = Bench::new(circuit.clone(), SR, 2);
        old.run(&[&x[..n]], n);
        let mut new = Bench::new(circuit, SR, 2);
        new.sim.copy_state_from(&old.sim);
        let got = new.run(&[&x[n..]], n).swap_remove(0);
        let gap = got.iter().zip(&want[n..]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        println!("{key}: {:.1} dB off after changing over", db(gap / peak(&want)));
        assert!(gap < 0.01 * peak(&want), "{key}: {gap}");
    }
}

/// Edits of every kind while it plays: no blow-ups, no big thumps.
#[test]
fn any_part_can_be_edited_while_playing() {
    for key in ["overdrive", "transistor-ladder", "triode-preamp"] {
        let circuit = stock::by_key(key).unwrap().circuit;
        let x = sine(150.0, 0.3, SR, 960);
        let mut old = Bench::new(circuit.clone(), SR, 2);
        old.run(&[&x], 960);
        for i in 0..circuit.parts.len() {
            let mut edited = circuit.clone();
            match &mut edited.parts[i].kind {
                PartKind::Resistor(v) | PartKind::Capacitor(v) => *v *= 3.0,
                PartKind::Input { .. } | PartKind::Output { .. } => continue,
                _ => drop(edited.parts.remove(i)),
            }
            let mut new = Bench::new(edited, SR, 2);
            new.sim.copy_state_from(&old.sim);
            let y = new.run(&[&x], 960);
            assert!(y[0].iter().all(|v| v.is_finite()), "{key}: part {i}");
            // The op-amp behind the ladder reaches 30 at its rails.
            assert!(peak(&y[0]) < 35.0, "{key} without part {i}: {}", peak(&y[0]));
        }
    }
}

/// Dividers, junction drops and Kirchhoff, as the UI shows them.
#[test]
fn probes_tell_the_truth() {
    let c = build(
        &[
            ("V", PartKind::Rail(9.0), [0, -1]),
            ("R1", PartKind::Resistor(1e3), [2, 0]),
            ("R2", PartKind::Resistor(2e3), [6, 0]),
            ("G", PartKind::Ground, [8, 1]),
            ("Rd", PartKind::Resistor(1e4), [2, 4]),
            ("D", PartKind::Diode(DiodeKind::Silicon), [6, 4]),
        ],
        &[&[[0, 0], [0, 4]], &[[8, 0], [8, 4]]],
    );
    let sim = CircuitSim::new(&c, SR, 1).unwrap();
    assert!((volts_at(&sim, &c, "R2", 0) - 6.0).abs() < 1e-3);
    assert!((sim.part_currents()[1] - 3e-3).abs() < 1e-6);
    // 0.85 mA through a diode of 2.52 nA and n·VT = 45 mV: about 0.58 V.
    let drop = volts_at(&sim, &c, "D", 0);
    assert!((0.56..0.60).contains(&drop), "{drop}");
    // The supply delivers what the two branches take.
    let amps = sim.part_currents();
    assert!((amps[0] - amps[1] - amps[4]).abs() < 1e-7, "{amps:?}");

    // Kirchhoff on every net of every factory circuit, while playing.
    for s in stock::all() {
        let mut b = Bench::stock(s.key, 2);
        b.run(&[&sine(200.0, 0.5, SR, 1_920)], 1_920);
        let netlist = b.sim.netlist().clone();
        let amps = b.sim.terminal_currents();
        let (mut sum, mut size) = (vec![0.0f32; netlist.count], vec![0.0f32; netlist.count]);
        for (net, i) in netlist.terminals.iter().flatten().zip(amps) {
            sum[*net] += i;
            size[*net] += i.abs();
        }
        for net in 1..netlist.count {
            assert!(sum[net].abs() < 1e-3 * size[net] + 1e-8, "{}: net {net} leaks {}", s.key, sum[net]);
        }
        assert!(b.sim.net_peaks().iter().zip(b.sim.net_voltages()).all(|(p, v)| *p >= v.abs() - 1e-6));
    }
}

/// Two cross-coupled transistors start by themselves and keep time.
#[test]
fn an_astable_multivibrator_runs() {
    let npn = PartKind::Npn(BjtKind::Silicon);
    let (rc, rb, cap) = (1e3, 47e3, 22e-9);
    // Collectors at (11, 8) and (31, 8), bases at (8, 10) and (28, 10).
    let c = build(
        &[
            ("Q1", npn.clone(), [10, 10]),
            ("Q2", npn, [30, 10]),
            ("G1", PartKind::Ground, [11, 13]),
            ("G2", PartKind::Ground, [31, 13]),
            ("Rc1", PartKind::Resistor(rc), [13, 8]),
            ("Rc2", PartKind::Resistor(rc), [33, 8]),
            ("Rb1", PartKind::Resistor(rb), [6, 10]),
            ("Rb2", PartKind::Resistor(rb), [26, 10]),
            ("C1", PartKind::Capacitor(cap), [20, 6]),
            ("C2", PartKind::Capacitor(cap), [20, 20]),
            ("V1", PartKind::Rail(5.0), [15, 7]),
            ("V2", PartKind::Rail(5.0), [35, 7]),
            ("V3", PartKind::Rail(5.0), [4, 9]),
            ("V4", PartKind::Rail(5.0), [24, 9]),
            ("Out", PartKind::Output { gain: 0.2, ac: true }, [33, 4]),
        ],
        &[
            // C1 from the first collector to the second base.
            &[[11, 8], [11, 6], [18, 6]],
            &[[22, 6], [28, 6], [28, 10]],
            // C2 from the second collector to the first base.
            &[[31, 8], [31, 4]],
            &[[31, 4], [40, 4], [40, 20], [22, 20]],
            &[[18, 20], [8, 20], [8, 10]],
        ],
    );
    let mut b = Bench::new(c, SR, 2);
    let y = b.run(&[], SR as usize).swap_remove(0);
    let y = &y[24_000..];
    let (got, want) = (pitch(y, SR), 1.0 / (2.0 * 0.693 * 47e3 * 22e-9));
    println!("multivibrator: {got:.0} Hz, textbook {want:.0} Hz, {:?}", b.sim.newton_stats());
    assert!(peak(y) > 0.3, "it doesn't run: {}", peak(y));
    assert!((got / want - 1.0).abs() < 0.12);
}

/// A comparator with hysteresis flips at its thresholds and stays put.
#[test]
fn a_trigger_flips_and_holds() {
    let c = build(
        &[
            ("In", PartKind::Input { volts: 5.0, ohms: 100.0 }, [-2, 0]),
            ("R1", PartKind::Resistor(1e4), [2, 0]),
            ("U", PartKind::OpAmp { rail: 5.0 }, [9, -1]),
            ("R2", PartKind::Resistor(3e4), [8, 4]),
            ("G", PartKind::Ground, [6, -1]),
            ("Out", PartKind::Output { gain: 1.0, ac: false }, [16, -1]),
        ],
        &[&[[4, 0], [6, 0]], &[[4, 0], [4, 4], [6, 4]], &[[10, 4], [12, 4], [12, -1], [14, -1]]],
    );
    let mut b = Bench::new(c, SR, 1);
    // Thresholds at ±5/3 V, that is ±0.33 at the input.
    let steps = [0.0, 0.6, 0.0, 0.25, -0.25, -0.6, -0.25, 0.25, 0.6];
    let mut got = Vec::new();
    for level in steps {
        let y = b.run(&[&[level; 480]], 480).swap_remove(0);
        assert!(peak(&y[240..]) > 4.5, "undecided at {level}: {}", y[479]);
        assert!(y[240..].windows(2).all(|w| (w[0] - w[1]).abs() < 1e-3), "restless at {level}");
        got.push(y[479].signum());
    }
    assert_eq!(got[1..], [1.0, 1.0, 1.0, 1.0, -1.0, -1.0, -1.0, 1.0]);
}

/// Half-drawn circuits run; hopeless ones say why.
#[test]
fn half_drawn_circuits_keep_running() {
    let pot = PartKind::Pot { ohms: 1e5, taper: Taper::Log, set: 0.5 };
    let c = build(
        &[
            ("In", PartKind::Input { volts: 1.0, ohms: 100.0 }, [0, 0]),
            ("C", PartKind::Capacitor(1e-6), [20, 0]),
            ("Q", PartKind::Npn(BjtKind::Silicon), [30, 0]),
            ("P", pot, [40, 0]),
            ("U", PartKind::OpAmp { rail: 9.0 }, [50, 0]),
            ("L", PartKind::Inductor(1.0), [60, 0]),
            ("T", PartKind::Transformer { ratio: 2.0 }, [70, 0]),
            ("Out", PartKind::Output { gain: 1.0, ac: true }, [55, 0]),
        ],
        &[],
    );
    let mut b = Bench::new(c, SR, 2);
    let y = b.run(&[&noise(4_800)], 4_800);
    assert!(y[0].iter().all(|v| v.is_finite()));
    assert!(!b.sim.netlist().warnings.is_empty());
    let mut b = Bench::new(Circuit::default(), SR, 2);
    assert!(b.run(&[], 100).is_empty());
}

/// Speed, for the record; only meaningful with `--release`.
#[test]
fn fast_enough() {
    if cfg!(debug_assertions) {
        return;
    }
    for (key, limit) in [("diode-clipper", 1.5), ("transistor-ladder", 8.0)] {
        let mut b = Bench::stock(key, 2);
        let x = sine(110.0, 0.7, SR, 4_800);
        let mut best = f64::MAX;
        for _ in 0..40 {
            let start = std::time::Instant::now();
            b.run(&[&x], x.len());
            best = best.min(start.elapsed().as_secs_f64() * 1e3);
        }
        println!("{key}: {best:.2}% of a core at 48 kHz, 2x (target {limit}%)");
        // Twice the target, for slower and busier machines.
        assert!(best < 2.0 * limit, "{key}: {best}%");
    }
}
