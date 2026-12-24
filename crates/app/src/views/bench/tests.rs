use std::path::Path;

use innards_circuit::stock;
use innards_ui::{Headless, Vec2, vec2};

use super::*;
use crate::{Place, Shell, fixture};

/// The clipper of the fixture on the bench, playing.
struct Table {
    shell: Shell,
    h: Headless,
    site: Site,
}

impl Table {
    fn new(w: u32, h: u32, scale: f32) -> Self {
        let mut desk = Desk::offline();
        desk.open(fixture::song(), None);
        let fx = desk.p.tracks[0].inserts[0].clone();
        let node = fx.patch.nodes.iter().find(|n| n.label == "board left").expect("board").id;
        let site = Site { device: fx.id, path: vec![], node };
        desk.dive(Place::Patch { device: fx.id, path: vec![] });
        desk.dive(Place::Circuit { device: fx.id, path: vec![], node });
        let mut t = Self { shell: Shell::new(desk), h: Headless::new(w, h, scale).expect("headless"), site };
        t.run(40);
        t
    }

    fn load(&mut self, key: &str) {
        let new = Arc::new(tidy(&stock::by_key(key).expect("stock").circuit).renumbered_after(&self.circuit()));
        let Site { device, path, node } = self.site.clone();
        self.shell.desk.rewire("Load", device, &path, |p| {
            for n in node::siblings(p, node).into_iter().chain([node]) {
                node::replace(p, n, &new, Put::Another);
            }
        });
        let o = self.shell.views.bench.open.as_mut().expect("open");
        o.refit = true;
        o.picked = Picked::default();
        self.run(3);
        let o = self.shell.views.bench.open.as_mut().expect("open");
        o.probes = o.first_probes();
        self.run(2);
    }

    fn run(&mut self, frames: usize) -> &mut Self {
        for _ in 0..frames {
            self.shell.desk.run(1.0 / 60.0);
            self.h.frame(&mut self.shell);
        }
        self
    }

    fn circuit(&self) -> Arc<Circuit> {
        self.site.circuit(&self.shell.desk).expect("circuit").0
    }
    fn open(&self) -> &Open {
        self.shell.views.bench.open.as_ref().expect("open")
    }
    fn at(&self, name: &str) -> Vec2 {
        self.h.find(name).unwrap_or_else(|| panic!("no {name}")).center()
    }
    fn id(&self, label: &str) -> u32 {
        self.circuit().parts.iter().find(|p| p.label == label).map(|p| p.id).expect(label)
    }
    fn kind(&self, label: &str) -> PartKind {
        self.circuit().part(self.id(label)).map(|p| p.kind.clone()).expect(label)
    }
    /// As the card and the menu do it.
    fn set_kind(&mut self, label: &str, kind: PartKind) {
        let id = self.id(label);
        let bench = &mut self.shell.views.bench;
        let mut o = bench.open.take().expect("open");
        bench.set_kind(&mut self.shell.desk, &mut o, id, kind, false);
        bench.open = Some(o);
        self.run(2);
    }
    fn picture(&mut self, name: &str) {
        if let Ok(dir) = std::env::var("SHEETS") {
            self.h.screenshot(Path::new(&format!("{dir}/{name}.png"))).expect("written");
        }
    }
}

/// Which terminals hang together, by part and terminal.
fn together(c: &Circuit, a: (u32, usize), b: (u32, usize)) -> bool {
    let n = innards_circuit::nets(c);
    let net = |(id, t): (u32, usize)| c.parts.iter().position(|p| p.id == id).map(|i| n.terminals[i][t]);
    net(a) == net(b)
}

#[test]
fn parts_move_with_their_wires_in_one_step() {
    let mut t = Table::new(1200, 760, 1.0);
    let before = t.circuit();
    let from = t.at("part-R1");
    t.h.drag_hold(from, from + vec2(0.0, 60.0));
    t.run(2).picture("mid-move");
    let mid = t.circuit();
    assert_ne!(mid, before);
    t.h.release(innards_ui::MouseButton::Primary);
    t.run(2);
    let (r, d) = (t.id("R1"), t.id("D1"));
    let after = t.circuit();
    assert_ne!(after.part(r).map(|p| p.at), before.part(r).map(|p| p.at));
    assert_eq!(together(&after, (r, 1), (d, 0)), together(&before, (r, 1), (d, 0)));
    assert_eq!(innards_circuit::nets(&after).count, innards_circuit::nets(&before).count);
    t.h.key("cmd+z");
    t.run(2);
    assert_eq!(*t.circuit(), *before);
    // Esc in the middle leaves no trace.
    t.h.drag_hold(from, from + vec2(30.0, 60.0));
    t.run(1);
    t.h.key("escape");
    t.run(1);
    t.h.release(innards_ui::MouseButton::Primary);
    t.run(2);
    assert_eq!(*t.circuit(), *before);
    assert!(matches!(t.shell.desk.place(), Place::Circuit { .. }));
}

#[test]
fn both_boards_change_unless_told_otherwise() {
    let mut t = Table::new(1200, 760, 1.0);
    let twins = |t: &Table| node::siblings(t.site.patch(&t.shell.desk).expect("patch"), t.site.node).len();
    assert_eq!(twins(&t), 1);
    let p = t.at("part-R1");
    t.h.click(p).key("t");
    t.run(2);
    assert_eq!(twins(&t), 1);
    t.shell.views.bench.both = false;
    t.h.key("backspace");
    t.run(2);
    assert_eq!(twins(&t), 0);
    assert!(t.circuit().parts.iter().all(|p| p.label != "R1"));
}

#[test]
fn values_step_drag_and_type() {
    let mut t = Table::new(1200, 760, 1.0);
    assert_eq!(t.kind("R1"), PartKind::Resistor(1e3));
    let at = t.at("value-R1");
    t.h.move_to(at);
    t.run(1);
    t.h.scroll(0.0, 24.0);
    t.run(2);
    assert_eq!(t.kind("R1"), PartKind::Resistor(1.2e3));
    t.h.key("cmd+z");
    t.run(2);
    t.h.drag(at, at - vec2(0.0, 40.0));
    t.run(2);
    assert_eq!(t.kind("R1"), PartKind::Resistor(2.2e3));
    t.h.key("cmd+z");
    t.run(2);
    assert_eq!(t.kind("R1"), PartKind::Resistor(1e3));
    let at = t.at("value-R1");
    t.h.double_click(at);
    t.run(2);
    t.h.key("cmd+a").type_text("4k7");
    t.run(1).picture("typing");
    t.h.key("enter");
    t.run(2);
    assert_eq!(t.kind("R1"), PartKind::Resistor(4.7e3));
    // Nonsense changes nothing and says so.
    let at = t.at("value-R1");
    t.h.double_click(at);
    t.run(2);
    t.h.key("cmd+a").type_text("much").key("enter");
    t.run(2);
    assert_eq!(t.kind("R1"), PartKind::Resistor(4.7e3));
}

#[test]
fn pots_turn_the_knob_of_the_device() {
    let mut t = Table::new(1200, 760, 1.0);
    let knob = |t: &Table| t.shell.desk.p.device(t.site.device).and_then(|d| d.1.params.get("level").copied());
    let before = knob(&t);
    let at = t.at("wiper-Level");
    t.h.drag(at, at + vec2(0.0, -30.0));
    t.run(2);
    let after = knob(&t);
    assert_ne!(before, after);
    assert_eq!(*t.circuit(), *t.open().opened, "the circuit stays as it is");
    let moved = t.at("wiper-Level");
    assert!(moved.y < at.y, "the arrow follows: {moved:?} {at:?}");
    t.h.key("cmd+z");
    t.run(2);
    assert_eq!(knob(&t), before);
}

#[test]
fn an_edit_in_silence_keeps_the_test_tone() {
    let mut t = Table::new(1200, 800, 1.0);
    t.shell.desk.stop();
    t.run(240);
    assert!(!t.open().lab.hears_song());
    t.load("tone-stack");
    t.run(60);
    assert!(!t.open().lab.hears_song(), "pots are no song");
}

#[test]
fn pots_without_a_knob_get_one() {
    let mut t = Table::new(1200, 760, 1.0);
    t.load("tone-stack");
    let free = |t: &Table| t.open().sources.iter().filter(|s| **s == Source::Free).count();
    assert!(free(&t) > 0);
    let label = t.circuit().inputs().into_iter().zip(&t.open().sources).find(|(p, s)| p.min >= 0.0 && **s == Source::Free);
    let label = label.map(|(p, _)| p.name).expect("a free pot");
    let set = |t: &Table| schematic::turn(&t.kind(&label));
    let (before, at) = (set(&t), t.at(&format!("wiper-{label}")));
    t.h.drag(at, at + vec2(0.0, 25.0));
    t.run(2);
    assert_ne!(set(&t), before);
    t.shell.desk.undo();
    t.run(2);
    assert_eq!(set(&t), before);
    let n = free(&t);
    let text = if n == 1 { "Put its knob on the front".to_string() } else { format!("Put its {n} knobs on the front") };
    let button = t.h.find(&text).map(|r| r.center());
    match button {
        Some(b) => t.h.click(b),
        None => panic!("no button {text}"),
    };
    t.run(2);
    assert_eq!(free(&t), 0);
}

#[test]
fn wires_are_drawn_from_pin_to_pin() {
    let mut t = Table::new(1200, 760, 1.0);
    let (r, c) = (t.id("R1"), t.id("C1"));
    let before = t.circuit();
    assert!(!together(&before, (r, 0), (c, 1)));
    let (a, b) = (t.at(&format!("pin-{r}-0")), t.at(&format!("pin-{c}-1")));
    t.h.drag_hold(a, b);
    t.run(2).picture("mid-wire");
    t.h.release(innards_ui::MouseButton::Primary);
    t.run(2);
    assert!(together(&t.circuit(), (r, 0), (c, 1)));
    t.h.key("cmd+z");
    t.run(2);
    assert_eq!(*t.circuit(), *before);
    // The wire tool goes from click to click.
    t.h.key("w");
    t.run(1);
    t.h.click(a);
    t.run(1);
    t.h.click(b);
    t.run(2);
    assert!(together(&t.circuit(), (r, 0), (c, 1)));
    t.h.key("escape");
    t.run(1);
    assert_eq!(t.shell.views.bench.tool, Tool::Select);
}

#[test]
fn parts_come_out_of_the_drawer() {
    let mut t = Table::new(1200, 760, 1.0);
    let n = t.circuit().parts.len();
    let stage = t.h.find("stage").expect("stage");
    let free = stage.at(0.5, 0.06);
    t.h.click_on("part Capacitor");
    t.run(1);
    t.h.move_to(free).key("t");
    t.run(1).picture("placing");
    t.h.click(free);
    t.run(2);
    assert_eq!(t.circuit().parts.len(), n + 1);
    assert_eq!(t.circuit().parts.last().map(|p| p.label.clone()).as_deref(), Some("C2"));
    // Drag it straight out.
    let from = t.at("part Diode");
    t.h.drag(from, stage.at(0.4, 0.92));
    t.run(2);
    assert_eq!(t.circuit().parts.len(), n + 2);
    assert!(t.shell.views.bench.placing.is_none());
    // Taken, but put away again.
    t.h.click_on("part NPN");
    t.run(1);
    t.h.key("escape");
    t.run(1);
    assert!(t.shell.views.bench.placing.is_none());
    assert_eq!(t.circuit().parts.len(), n + 2);
}

#[test]
fn copies_go_beside_and_can_be_undone() {
    let mut t = Table::new(1200, 760, 1.0);
    let n = t.circuit().parts.len();
    t.h.key("cmd+a").key("cmd+c").key("cmd+v");
    t.run(3);
    assert_eq!(t.circuit().parts.len(), 2 * n);
    assert_eq!(t.open().picked.parts.len(), n, "the copies are selected");
    t.h.key("cmd+z");
    t.run(2);
    assert_eq!(t.circuit().parts.len(), n);
    let p = t.at("part-D1");
    t.h.click(p).key("cmd+d");
    t.run(3);
    assert_eq!(t.circuit().parts.len(), n + 1);
    t.h.key("cmd+x");
    t.run(3);
    assert_eq!(t.circuit().parts.len(), n);
}

#[test]
fn wires_can_be_pinned_moved_and_deleted() {
    let mut t = Table::new(1200, 760, 1.0);
    assert_eq!(t.open().probes.len(), 2);
    let o = t.open();
    let net = o.board.nets.terminals[o.board.circuit.parts.iter().position(|p| p.label == "D1").expect("D1")][0];
    let long = o.board.branches.iter().filter(|b| b.net == net).max_by(|a, b| a.len.total_cmp(&b.len)).expect("wire");
    let mid = long.points[0].lerp(long.points[1], 0.5);
    let stage = t.h.find("stage").expect("stage");
    let at = o.canvas.transform(stage).apply(mid);
    t.h.click(at);
    t.run(2);
    assert_eq!(t.open().probes.len(), 3);
    assert_eq!(t.open().probes[2].net(&t.open().board), Some(net));
    let before = t.circuit();
    t.h.drag_hold(at, at + vec2(0.0, -40.0));
    t.run(2).picture("wire-moved");
    t.h.release(innards_ui::MouseButton::Primary);
    t.run(2);
    assert_ne!(*t.circuit(), *before);
    assert_eq!(innards_circuit::nets(&t.circuit()).count, innards_circuit::nets(&before).count);
    t.h.key("cmd+z");
    t.run(2);
    t.h.click(at);
    t.run(2);
    assert_eq!(t.open().probes.len(), 2, "a second click takes the pin off");
    t.h.key("backspace");
    t.run(2);
    assert!(t.circuit().wires.len() < before.wires.len());
    assert_eq!(t.open().probes.len(), 2);
}

#[test]
fn stock_circuits_replace_and_revert() {
    let mut t = Table::new(1200, 760, 1.0);
    let before = t.circuit();
    t.h.click_on("Stock circuits");
    t.run(20).picture("gallery");
    t.h.click_on("stock rc-highpass");
    t.run(4);
    assert_eq!(t.circuit().name, stock::by_key("rc-highpass").expect("stock").circuit.name);
    assert!(!t.shell.views.bench.gallery.open);
    t.h.click_on("Revert");
    t.run(3);
    assert_eq!(*t.circuit(), *before);
}

#[test]
fn escape_lets_go_before_it_leads_up() {
    let mut t = Table::new(1200, 760, 1.0);
    let p = t.at("part-R1");
    t.h.click(p);
    t.run(2);
    t.h.key("escape");
    t.run(2);
    assert!(t.open().picked.is_empty());
    assert!(matches!(t.shell.desk.place(), Place::Circuit { .. }));
    t.h.key("escape");
    t.run(2);
    assert!(matches!(t.shell.desk.place(), Place::Patch { .. }));
}

/// Things may disappear under the bench at any time.
#[test]
fn nothing_breaks_when_the_ground_gives_way() {
    let mut t = Table::new(1200, 760, 1.0);
    t.shell.desk.toggle_play();
    for key in ["tone-stack", "fuzz-silicon", "triode-preamp"] {
        t.load(key);
        let p = t.at("part-R1");
        t.h.drag_hold(p, p + vec2(20.0, 20.0));
        t.run(1);
        t.shell.desk.undo();
        t.shell.desk.undo();
        t.run(2);
        t.h.release(innards_ui::MouseButton::Primary);
        t.run(2);
    }
    // All parts gone: an empty board, silent, with a way out.
    t.h.key("cmd+a").key("backspace");
    t.run(4).picture("empty");
    assert!(t.circuit().parts.is_empty());
    let track = t.shell.desk.p.tracks[0].id;
    t.shell.desk.edit("Remove track", |p| p.remove_track(track));
    t.run(3);
}

/// A broken circuit says what is wrong and works again after undo.
#[test]
fn broken_circuits_explain_themselves() {
    let mut t = Table::new(1200, 760, 1.0);
    let ground = t.circuit().parts.iter().filter(|p| matches!(p.kind, PartKind::Ground)).map(|p| p.id).collect();
    let picked = Picked { parts: ground, wires: vec![] };
    let new = Arc::new(edit::delete(&tidy(&t.circuit()), &picked));
    let Site { device, path, node } = t.site.clone();
    t.shell.desk.rewire("Delete", device, &path, |p| node::replace(p, node, &new, Put::Edited));
    t.run(4).picture("no-ground");
    assert!(t.open().board.nets.warnings.iter().any(|w| w.message.contains("round")));
    t.shell.desk.undo();
    t.run(4);
    assert!(t.open().board.nets.warnings.is_empty());
    assert!(t.open().lab.take.is_some());
}

/// Every stock circuit works on the bench: it is solved, it sounds, its
/// labels are there, and each of its parts can be explained.
#[test]
fn every_stock_circuit_lives_on_the_bench() {
    let mut t = Table::new(1440, 900, 1.0);
    for s in stock::all() {
        t.load(s.key);
        t.run(12);
        let o = t.open();
        assert!(o.lab.broken.is_none(), "{}: {:?}", s.key, o.lab.broken);
        assert!(o.lab.take.is_some(), "{} was not measured", s.key);
        assert!(o.board.nets.warnings.is_empty(), "{}: {:?}", s.key, o.board.nets.warnings);
        assert!(!o.probes.is_empty(), "{} has nothing to look at", s.key);
        assert!(o.lab.now.volts.iter().all(|v| v.is_finite()), "{}", s.key);
    }
}

/// `cargo test -p innards bench_cost -- --ignored --nocapture`
#[test]
#[ignore]
fn bench_cost() {
    let mut t = Table::new(1440, 900, 2.0);
    t.shell.desk.toggle_play();
    let stock = stock::all();
    let largest = stock.iter().max_by_key(|s| s.circuit.parts.len()).expect("stock").key;
    for key in ["diode-clipper", largest] {
        t.load(key);
        t.run(60);
        let mut spent = Vec::new();
        for _ in 0..200 {
            t.shell.desk.run(1.0 / 60.0);
            let start = std::time::Instant::now();
            t.h.frame(&mut t.shell);
            spent.push(start.elapsed().as_secs_f64() * 1e3);
        }
        spent.sort_by(f64::total_cmp);
        println!("{key}: median {:.2} ms, 95 % {:.2} ms", spent[100], spent[190]);
    }
}

/// `SHEETS=dir ONLY=fuzz cargo test -p innards bench_pictures -- --ignored`
#[test]
#[ignore]
fn bench_pictures() {
    let only = std::env::var("ONLY").unwrap_or_default();
    let size = std::env::var("SIZE").unwrap_or("1440x900".into());
    let (w, h) = size.split_once('x').map(|(w, h)| (w.parse().unwrap_or(1440), h.parse().unwrap_or(900))).unwrap_or((1440, 900));
    let mut t = Table::new(w, h, 2.0);
    t.shell.desk.toggle_play();
    for s in stock::all().iter().filter(|s| only.split(',').any(|o| s.key.contains(o))) {
        t.load(s.key);
        let point = std::env::var("POINT").ok().and_then(|p| t.h.find(&p));
        if let Some(p) = point {
            t.h.click(p.center());
        }
        t.run(60);
        t.picture(&format!("bench-{}", s.key));
    }
}

#[test]
fn a_circuit_is_named_where_its_name_stands() {
    let mut t = Table::new(1440, 900, 1.0);
    let was = t.circuit();
    t.h.click_on("about the circuit");
    t.run(20);
    t.h.click_on("circuit name");
    t.h.key("cmd+a").type_text("Warm fuzz");
    t.run(5);
    t.h.click_on("circuit text");
    t.h.key("cmd+a").type_text("Two diodes and a hope.");
    t.run(5);
    t.h.click_on("Close");
    t.run(20);
    assert_eq!((t.circuit().name.as_str(), t.circuit().blurb.as_str()), ("Warm fuzz", "Two diodes and a hope."));
    assert_eq!(t.circuit().parts, was.parts);
    t.shell.desk.undo();
    assert_eq!(t.circuit().name, was.name);
}

/// An undone taper or valve is gone from the bench too, and the next edit
/// doesn't bring it back.
#[test]
fn what_was_undone_stays_undone() {
    use innards_circuit::model::{Taper, TriodeKind};
    let mut t = Table::new(1200, 760, 1.0);
    t.load("triode-preamp");
    for label in ["V1", "Level"] {
        let was = t.kind(label);
        let new = match &was {
            PartKind::Triode(TriodeKind::HighMu) => PartKind::Triode(TriodeKind::MediumMu),
            PartKind::Triode(_) => PartKind::Triode(TriodeKind::HighMu),
            PartKind::Pot { ohms, taper, set } => {
                PartKind::Pot { ohms: *ohms, set: *set, taper: if *taper == Taper::Linear { Taper::Log } else { Taper::Linear } }
            }
            k => panic!("{k:?}"),
        };
        let print = t.open().print;
        t.set_kind(label, new.clone());
        assert_eq!(t.kind(label), new);
        assert_ne!(t.open().print, print, "{label}: measured anew");
        t.shell.desk.undo();
        t.run(2);
        let shown = |t: &Table| t.open().board.circuit.part(t.id(label)).map(|p| p.kind.clone());
        assert_eq!(shown(&t), Some(was.clone()));
        t.set_kind("R1", PartKind::Resistor(123.0));
        assert_eq!(t.kind(label), was);
        t.shell.desk.undo();
        t.run(2);
    }
    // The name isn't part of the picture, but of the circuit.
    let was = t.circuit().name.clone();
    let mut new = (*t.circuit()).clone();
    new.name = "Another".into();
    let Site { device, path, node } = t.site.clone();
    t.shell.desk.rewire("Rename", device, &path, |p| node::replace(p, node, &Arc::new(new), Put::Edited));
    t.run(2);
    t.shell.desk.undo();
    t.run(2);
    t.set_kind("R1", PartKind::Resistor(123.0));
    assert_eq!(t.circuit().name, was);
}

/// Esc takes back what the hand did just now, and only that.
#[test]
fn escape_undoes_nothing_when_nothing_happened() {
    let mut t = Table::new(1200, 760, 1.0);
    t.set_kind("R1", PartKind::Resistor(100e6));
    let before = t.circuit();
    // Already as large as it gets.
    let at = t.at("value-R1");
    t.h.drag_hold(at, at - vec2(0.0, 60.0));
    t.run(2);
    assert_eq!(*t.circuit(), *before);
    t.h.key("escape");
    t.run(1);
    t.h.release(innards_ui::MouseButton::Primary);
    t.run(2);
    assert_eq!(*t.circuit(), *before);
    // There and back again is a step of its own, which goes.
    let steps = t.shell.desk.can_undo().map(String::from);
    let at = t.at("part-R1");
    t.h.drag_hold(at, at + vec2(0.0, 60.0));
    t.run(1);
    assert_ne!(*t.circuit(), *before);
    t.h.move_to(at);
    t.run(1);
    t.h.key("escape");
    t.run(1);
    t.h.release(innards_ui::MouseButton::Primary);
    t.run(2);
    assert_eq!(*t.circuit(), *before);
    assert_eq!(t.shell.desk.can_undo().map(String::from), steps);
}

/// A knob in another part of the device has the name already, and one of
/// long ago left its setting behind.
#[test]
fn a_new_knob_is_a_new_knob() {
    use innards_engine::{NodeKind, ParamSpec, Patch, Prim};
    let mut t = Table::new(1200, 760, 1.0);
    t.load("tone-stack");
    let device = t.site.device;
    let (part, stem) = t.circuit().inputs().into_iter().zip(&t.open().sources).find(|(p, s)| p.min >= 0.0 && **s == Source::Free).map(|(p, _)| (p.part, p.name.to_lowercase())).expect("a free pot");
    let mut inner = Patch { name: "group".into(), ..Default::default() };
    inner.add_node(stem.clone(), NodeKind::Prim(Prim::Param(ParamSpec::new(&stem, 1000.0, 20.0, 20e3))), [0.0; 2]);
    t.shell.desk.edit("Group", |p| {
        let d = p.device_mut(device).expect("device");
        Arc::make_mut(&mut d.patch).add_node("group".into(), NodeKind::Sub(Arc::new(inner)), [0.0; 2]);
        d.params.insert(format!("{stem} 2"), 0.9);
    });
    t.run(2);
    let site = t.site.clone();
    node::add_knobs(&mut t.shell.desk, &site, &[site.node], &[part]);
    t.run(2);
    let name = format!("{stem} 2");
    assert!(matches!(t.open().source(part), Some(Source::Knob { name: n, .. }) if *n == name), "{:?}", t.open().source(part));
    assert_eq!(t.shell.desk.p.device(device).and_then(|d| d.1.params.get(&name).copied()), None);
}

/// Pots moved by a signal are measured where they are, not at zero.
#[test]
fn the_response_knows_where_the_pots_are() {
    use innards_engine::{NodeKind, Port, Prim};
    let mut t = Table::new(1200, 760, 1.0);
    let port = t.circuit().inputs().iter().position(|p| p.name == "Level").expect("level");
    let Site { device, path, node } = t.site.clone();
    t.shell.desk.stop();
    t.shell.views.bench.scope.mode = scope::Mode::Response;
    let mut curve = |level: f32| {
        t.shell.desk.rewire("Constant", device, &path, |p| {
            p.edges.retain(|e| e.to != Port { node, port });
            let c = p.add_node("fixed".into(), NodeKind::Prim(Prim::Const(level)), [0.0; 2]);
            p.connect(Port { node: c, port: 0 }, Port { node, port }).expect("fits");
        });
        t.run(240);
        assert!(!t.open().lab.hears_song());
        let (_, db) = t.open().lab.response.clone().expect("a curve");
        db[0][db[0].len() / 40]
    };
    let (low, high) = (curve(0.1), curve(0.9));
    assert!(high > low + 6.0 && high > -40.0, "{low} dB and {high} dB");
}

/// The light-controlled resistor has three values and says what it does.
#[test]
fn a_light_controlled_resistor_comes_out_of_the_drawer_with_three_values() {
    let mut t = Table::new(1200, 760, 1.0);
    let stage = t.h.find("stage").expect("stage");
    let from = t.at("part Opto");
    t.h.drag(from, stage.at(0.4, 0.92));
    t.run(3);
    assert_eq!(t.kind("LD1"), PartKind::Opto { dark: 10e6, lit: 1e3, fall: 0.2 });
    t.picture("opto-placed");
    for (field, text) in [("value Lit", "470"), ("value Dark", "4M7"), ("value Fades in", "500m")] {
        let r = t.h.find(field).expect(field);
        t.h.click(r.at(0.45, 0.5));
        t.run(2);
        t.h.key("cmd+a").type_text(text).key("enter");
        t.run(2);
    }
    assert_eq!(t.kind("LD1"), PartKind::Opto { dark: 4.7e6, lit: 470.0, fall: 0.5 });
    t.h.key("cmd+z");
    t.run(2);
    assert_eq!(t.kind("LD1"), PartKind::Opto { dark: 4.7e6, lit: 470.0, fall: 0.2 });
}
