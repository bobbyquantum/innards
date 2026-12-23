//! Is every factory schematic drawn properly?

mod support;

use std::collections::HashSet;

use innards_circuit::{Circuit, Part, PartKind, Pt, stock};
use support::{Bench, SR, peak, sine};

/// Corners of the area a part covers.
fn extent(p: &Part) -> [Pt; 2] {
    let [w, h] = p.kind.half_size();
    let (a, b) = (p.place([-w, -h]), p.place([w, h]));
    [
        [a[0].min(b[0]), a[1].min(b[1])],
        [a[0].max(b[0]), a[1].max(b[1])],
    ]
}

/// Do two areas share more than an edge?
fn overlap(a: [Pt; 2], b: [Pt; 2]) -> bool {
    (0..2).all(|k| a[0][k] < b[1][k] && b[0][k] < a[1][k])
}

/// Does a straight wire cross the inside of an area?
fn crosses(from: Pt, to: Pt, area: [Pt; 2]) -> bool {
    (0..2).all(|k| from[k].min(to[k]) < area[1][k] && from[k].max(to[k]) > area[0][k])
}

fn faults(c: &Circuit) -> Vec<String> {
    let mut faults = Vec::new();
    let netlist = innards_circuit::nets(c);
    faults.extend(netlist.warnings.iter().map(|w| w.message.clone()));

    let mut members = vec![0; netlist.count];
    for net in netlist.terminals.iter().flatten() {
        members[*net] += 1;
    }
    for (p, nets) in c.parts.iter().zip(&netlist.terminals) {
        if nets.iter().any(|n| members[*n] < 2) {
            faults.push(format!("{} has a loose end", p.label));
        }
    }
    for (i, a) in c.parts.iter().enumerate() {
        for b in &c.parts[..i] {
            if overlap(extent(a), extent(b)) {
                faults.push(format!("{} at {:?} lies on {} at {:?}", a.label, a.at, b.label, b.at));
            }
        }
    }
    for wire in &c.wires {
        for s in wire.points.windows(2) {
            if s[0] == s[1] || (s[0][0] != s[1][0] && s[0][1] != s[1][1]) {
                faults.push(format!("crooked wire {s:?}"));
            }
            for p in &c.parts {
                if crosses(s[0], s[1], extent(p)) {
                    faults.push(format!("wire {s:?} runs over {} at {:?}", p.label, p.at));
                }
            }
        }
    }
    let mut seen = HashSet::new();
    for p in c.parts.iter().filter(|p| !p.is_control()) {
        if !matches!(p.kind, PartKind::Ground | PartKind::Rail(_)) && !seen.insert(&p.label) {
            faults.push(format!("two parts are called {}", p.label));
        }
    }
    faults
}

#[test]
fn every_schematic_is_tidy() {
    let mut bad = Vec::new();
    for s in stock::all() {
        bad.extend(faults(&s.circuit).into_iter().map(|f| format!("{}: {f}", s.key)));
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

#[test]
fn every_schematic_is_complete() {
    let all = stock::all();
    let keys: HashSet<&str> = all.iter().map(|s| s.key).collect();
    assert_eq!(keys.len(), all.len(), "duplicate keys");
    assert!(all.len() >= 20);
    for s in &all {
        assert!(!s.title.is_empty() && !s.circuit.blurb.is_empty(), "{}", s.key);
        assert_eq!(s.circuit.name, s.title);
        let inputs = s.circuit.inputs();
        assert!(inputs.iter().any(|p| p.min < 0.0), "{}: no audio input", s.key);
        assert!(inputs.iter().any(|p| p.min >= 0.0), "{}: no pots", s.key);
        assert!(inputs.iter().all(|p| !p.name.is_empty()), "{}: nameless port", s.key);
        let names: HashSet<&str> = inputs.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names.len(), inputs.len(), "{}: ports share a name", s.key);
        assert!(!s.circuit.outputs().is_empty(), "{}: no output", s.key);
        assert!(stock::by_key(s.key).is_some());
    }
    assert!(stock::by_key("no such thing").is_none());
}

/// A full-scale signal in gives a sensible level out with the pots as they
/// come, and silence in gives silence.
#[test]
fn levels_are_sensible() {
    for s in stock::all() {
        let n = SR as usize;
        let x: Vec<f32> = if s.category == "Drum" {
            (0..n).map(|i| if i % 24_000 < 100 { 1.0 } else { 0.0 }).collect()
        } else {
            let (a, b) = (sine(220.0, 0.6, SR, n), sine(661.0, 0.4, SR, n));
            a.iter().zip(b).map(|(a, b)| a + b).collect()
        };
        let mut bench = Bench::stock(s.key, 2);
        // Every signal input gets it, however many there are.
        let signals = s.circuit.inputs().iter().filter(|p| p.min < 0.0).count();
        let loud = peak(&bench.run(&vec![x.as_slice(); signals], n)[0]);
        assert!((0.25..2.5).contains(&loud), "{}: full scale gives {loud}", s.key);
        let mut bench = Bench::stock(s.key, 2);
        let quiet = peak(&bench.run(&[], n)[0]);
        assert!(quiet < 2e-3, "{}: silence gives {quiet}", s.key);
    }
}

/// The checks above do notice things.
#[test]
fn untidiness_is_noticed() {
    let tidy = stock::by_key("rc-lowpass").unwrap().circuit;
    let spoil = |change: &dyn Fn(&mut Circuit)| {
        let mut c = tidy.clone();
        change(&mut c);
        faults(&c).join("; ")
    };
    let c1 = tidy.parts.iter().position(|p| p.label == "C1").unwrap();
    let r1 = tidy.parts.iter().position(|p| p.label == "R1").unwrap();
    assert!(spoil(&|c| c.parts[c1].at = c.parts[r1].at).contains("lies on"));
    assert!(spoil(&|c| c.parts[c1].at[0] += 1).contains("loose end"));
    assert!(spoil(&|c| c.wires[0].points[0][1] += 1).contains("crooked"));
    let [x, y] = tidy.parts[r1].at;
    let across = innards_circuit::Wire {
        points: vec![[x, y - 5], [x, y + 5]],
    };
    assert!(spoil(&|c| c.wires.push(across.clone())).contains("runs over R1"));
}
