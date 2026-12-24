//! Hands on the patch editor, without a window.

use innards_ui::Headless;

use super::*;
use crate::fixture;
use crate::shell::Shell;

/// A project with every stock device, for pictures:
/// `ZOO=dir cargo test -p innards zoo -- --ignored`.
#[test]
#[ignore = "writes a project for taking pictures"]
fn zoo() {
    let dir = std::env::var("ZOO").expect("ZOO is the folder to write to");
    let mut p = fixture::song();
    let clips: Vec<_> = p.tracks[1].clips.clone();
    let mut sizes = Vec::new();
    for d in innards_devices::devices() {
        let Some(patch) = innards_devices::patch(d.id) else { continue };
        fn count(p: &Patch) -> usize {
            p.nodes.iter().map(|n| 1 + if let NodeKind::Sub(s) = &n.kind { count(s) } else { 0 }).sum()
        }
        sizes.push((patch.nodes.len(), count(&patch), d.id));
        if d.is_effect() {
            let t = p.add_track(&format!("fx-{}", d.id), innards_song::TrackKind::Instrument, patch.meta.hue);
            p.set_instrument(t, &fixture::synth());
            p.add_insert(t, &patch);
            p.track_mut(t).unwrap().clips = clips.clone();
        } else {
            let t = p.add_track(d.id, innards_song::TrackKind::Instrument, patch.meta.hue);
            p.set_instrument(t, &patch);
            p.track_mut(t).unwrap().clips = clips.clone();
        }
    }
    sizes.sort();
    for s in sizes {
        println!("{s:?}");
    }
    innards_song::file::save(&p, std::path::Path::new(&dir)).unwrap();
}

pub(super) struct Hands {
    pub view: Headless,
    pub shell: Shell,
    pub device: u64,
    pub path: Vec<NodeId>,
}

impl Hands {
    /// The bass synthesizer of the fixture, or its clipper.
    pub fn new(effect: bool) -> Self {
        let mut desk = Desk::offline();
        desk.open(fixture::song(), None);
        let t = &desk.p.tracks[0];
        let device = if effect { t.inserts[0].id } else { t.instrument.as_ref().unwrap().id };
        desk.go([Place::Patch { device, path: vec![] }]);
        let view = Headless::new(1600, 1000, if std::env::var("SHOTS").is_ok() { 2.0 } else { 1.0 }).unwrap();
        let mut h = Self { view, shell: Shell::new(desk), device, path: vec![] };
        h.shell.arrive();
        h.wait(900);
        h
    }
    pub fn wait(&mut self, ms: u32) {
        for _ in 0..ms.div_ceil(17).max(1) {
            self.shell.desk.run(1.0 / 60.0);
            self.view.frame(&mut self.shell);
        }
    }
    pub fn go(&mut self) {
        self.wait(50);
    }
    /// Look at it: `SHOTS=dir`.
    pub fn shot(&mut self, name: &str) {
        if let Ok(dir) = std::env::var("SHOTS") {
            self.view.screenshot(&std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
    }
    pub fn patch(&self) -> &Patch {
        patch_at(&self.shell.desk.p.device(self.device).unwrap().1.patch, &self.path).unwrap()
    }
    pub fn raw(&self) -> Arc<Patch> {
        self.shell.desk.p.device(self.device).unwrap().1.patch.clone()
    }
    pub fn at(&self, name: &str) -> Vec2 {
        self.view.find(name).unwrap_or_else(|| panic!("no {name} on screen")).center()
    }
    /// The middle of the cable between two sockets, wherever it runs.
    pub fn middle(&self, out: &str, input: &str) -> Vec2 {
        let l = self.state();
        let (from, to) = (self.at(out), self.at(input));
        let near = |a: Vec2, b: Vec2| a.distance(b) < 1.0;
        let view = l.canvas.transform(self.stage());
        let cables = l.scene.wires.iter().map(|w| l.cable(w));
        let c = cables.into_iter().find(|c| near(view.apply(c.from), from) && near(view.apply(c.to), to));
        view.apply(c.expect("a cable between them").point(0.5))
    }
    /// Where a plate can be grabbed: its head.
    pub fn head(&self, name: &str) -> Vec2 {
        let r = self.view.find(name).unwrap_or_else(|| panic!("no {name}"));
        vec2(r.center().x, r.y + 5.0)
    }
    pub fn id(&self, label: &str) -> NodeId {
        self.patch().nodes.iter().find(|n| n.label == label).unwrap_or_else(|| panic!("no node {label}")).id
    }
    pub fn has(&self, label: &str) -> bool {
        self.patch().nodes.iter().any(|n| n.label == label)
    }
    /// What feeds an input.
    pub fn source(&self, label: &str, input: &str) -> Option<String> {
        let id = self.id(label);
        let p = self.patch();
        let e = p.edges.iter().find(|e| e.to.node == id && p.input_name(e.to) == input)?;
        p.node(e.from.node).map(|n| n.label.clone())
    }
    pub fn undo_is_one_step(&mut self, before: &Arc<Patch>) {
        assert!(self.shell.desk.can_undo().is_some());
        self.view.key("cmd+z");
        self.go();
        assert!(same(before, &self.raw()), "one undo brings back what was there");
    }
    pub fn state(&self) -> &Level {
        &self.shell.views.patch.levels[&(self.device, self.path.clone())]
    }
    /// Where the canvas is on screen.
    pub fn stage(&self) -> Rect {
        self.shell.views.patch.stage
    }
    /// No other part lies under or over this one.
    pub fn covers_nothing(&self, id: NodeId) -> bool {
        let r = self.state().scene.get(id).unwrap().rect();
        self.state().scene.items.iter().all(|i| i.id == id || !i.rect().intersects(r))
    }
    /// A place on the canvas with nothing near.
    pub fn free_spot(&self) -> Vec2 {
        let (l, stage) = (self.state(), self.stage());
        let view = l.canvas.transform(stage);
        let free = |q: &Vec2| {
            let near = Rect::from_center(*q, 160.0, 120.0);
            !l.scene.items.iter().any(|i| view.apply_rect(i.rect()).intersects(near))
                && !l.scene.wires.iter().any(|w| (0..=40).any(|k| near.contains(view.apply(l.cable(w).point(k as f32 / 40.0)))))
        };
        let grid = (1..12).flat_map(|y| (1..16).map(move |x| (x, y)));
        let all = grid.map(|(x, y)| stage.min() + vec2(stage.w * x as f32 / 16.0, stage.h * y as f32 / 12.0));
        all.into_iter().find(free).expect("an empty place")
    }
    pub fn finder_open(&mut self) -> bool {
        self.view.ui().is_open(Finder::id())
    }
}

fn same(a: &Patch, b: &Patch) -> bool {
    let line = |p: &Patch| {
        let mut v: Vec<String> = p.nodes.iter().map(|n| format!("{:?} {} {:?} {} {:?}", n.id, n.label, n.pos, n.off, n.kind)).collect();
        v.extend(p.edges.iter().map(|e| format!("{e:?}")));
        v
    };
    line(a) == line(b)
}

const NONE: innards_ui::Mods = innards_ui::Mods::NONE;
pub(super) fn alt() -> innards_ui::Mods {
    innards_ui::Mods { alt: true, ..NONE }
}
fn shift() -> innards_ui::Mods {
    innards_ui::Mods { shift: true, ..NONE }
}

#[test]
fn looking_changes_nothing() {
    let mut h = Hands::new(false);
    let before = h.raw();
    h.view.move_to(h.at("ladder")).scroll(30.0, 40.0).pinch(1.2).key("z");
    h.wait(500);
    h.view.key("i");
    h.wait(400);
    assert!(Arc::ptr_eq(&before, &h.raw()));
    assert!(h.shell.desk.can_undo().is_none());
}

#[test]
fn parts_are_moved_together_in_one_step() {
    let mut h = Hands::new(false);
    let before = h.raw();
    let from = h.head("ladder");
    h.view.drag(from, from + vec2(60.0, 90.0));
    h.go();
    let l = h.state();
    assert_eq!(l.sel.len(), 1);
    // Everything has a place now, or the rest would jump around.
    assert!(h.patch().nodes.iter().all(|n| n.pos.is_some() || l.scene.docked.contains_key(&n.id)));
    let moved = h.at("ladder") - vec2(0.0, 0.0);
    assert!(moved.y > from.y + 60.0);
    h.undo_is_one_step(&before);
    // ⌥ drags out a copy.
    let count = h.patch().nodes.len();
    let from = h.head("ladder");
    h.view.mods(alt()).drag(from, from + vec2(40.0, 200.0)).mods(NONE);
    h.go();
    assert!(h.patch().nodes.len() > count && h.has("ladder"));
    h.undo_is_one_step(&before);
}

#[test]
fn escape_lets_go_of_a_cable_and_of_parts() {
    let mut h = Hands::new(false);
    let before = h.raw();
    let from = h.head("ladder");
    h.view.drag_hold(from, from + vec2(80.0, 80.0)).key("escape");
    h.go();
    h.view.release(innards_ui::MouseButton::Primary);
    h.go();
    assert!(Arc::ptr_eq(&before, &h.raw()));
    h.view.drag_hold(h.at("resonance.out"), vec2(700.0, 800.0)).key("escape").release(innards_ui::MouseButton::Primary);
    h.go();
    assert!(Arc::ptr_eq(&before, &h.raw()) && !h.finder_open());
    assert!(matches!(h.state().gesture, Gesture::None));
    // Then the selection, then the place.
    h.view.click(h.head("ladder"));
    h.go();
    assert_eq!(h.state().sel.len(), 1);
    h.view.key("escape");
    h.go();
    assert!(h.state().sel.is_empty());
    assert!(matches!(h.shell.desk.place(), Place::Patch { .. }));
}

#[test]
fn cables_are_plugged_moved_and_cut() {
    let mut h = Hands::new(false);
    let before = h.raw();
    assert_eq!(h.source("ladder", "drive"), None);
    h.view.drag(h.at("env depth.out"), h.at("ladder.drive"));
    h.go();
    assert_eq!(h.source("ladder", "drive").as_deref(), Some("env depth"));
    h.undo_is_one_step(&before);
    // From the input to an output works as well, and near is enough.
    h.view.drag(h.at("ladder.drive"), h.at("env depth.out") + vec2(9.0, 8.0));
    h.go();
    assert_eq!(h.source("ladder", "drive").as_deref(), Some("env depth"));
    h.undo_is_one_step(&before);
    // Pulled out of one socket and into another.
    h.view.drag(h.at("ladder.resonance"), h.at("ladder.drive"));
    h.go();
    assert_eq!(h.source("ladder", "resonance"), None);
    assert_eq!(h.source("ladder", "drive").as_deref(), Some("resonance"));
    h.undo_is_one_step(&before);
    // Pulled out into nothing.
    h.view.drag(h.at("ladder.resonance"), vec2(800.0, 900.0));
    h.go();
    assert_eq!(h.source("ladder", "resonance"), None);
    assert!(!h.finder_open());
    h.undo_is_one_step(&before);
    // ⌥ click on the socket, or on the cable.
    let q = h.at("ladder.resonance");
    h.view.mods(alt()).click(q).mods(NONE);
    h.go();
    assert_eq!(h.source("ladder", "resonance"), None);
    h.undo_is_one_step(&before);
    let mid = h.middle("resonance.out", "ladder.resonance");
    h.view.click(mid);
    h.go();
    assert!(h.state().cable.is_some(), "a click selects the cable");
    h.view.key("backspace");
    h.go();
    assert_eq!(h.source("ladder", "resonance"), None);
    h.undo_is_one_step(&before);
}

#[test]
fn a_cable_into_the_void_asks_for_a_part() {
    let mut h = Hands::new(false);
    let before = h.raw();
    h.view.drag(h.at("ladder.lp4"), vec2(1200.0, 850.0));
    h.wait(300);
    assert!(h.finder_open());
    h.shot("finder");
    h.view.type_text("tanh");
    h.wait(200);
    h.shot("finder-found");
    h.view.type_text("").key("enter");
    h.wait(200);
    assert!(!h.finder_open());
    let new = h.state().one().expect("the new part is selected");
    let p = h.patch();
    let e = p.edge_into(Port { node: new, port: 0 }).expect("and connected");
    assert_eq!(p.node(e.from.node).unwrap().label, "ladder");
    h.undo_is_one_step(&before);
}

#[test]
fn ones_own_parts_come_with_their_sounds() {
    use innards_dsp::{Config, Sample};
    let dir = std::env::temp_dir().join(format!("innards-own-parts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let l = crate::library::Library::at(&dir);
    let mut b = innards_engine::PatchBuilder::new("Doorbell");
    let chip = b.kernel("player", "sampler", Config { sample: Some("ding".into()), ..Default::default() }, &[]);
    b.output("out", chip.first());
    let part = b.build();
    let mut song = innards_song::Project::default();
    let ding = |x: f32| Arc::new(Sample::mono("ding", 48_000.0, vec![x; 100]));
    song.samples.insert("ding", ding(0.5));
    let bobs = innards_engine::graph::Origin { work: "“Bell” by Bob".into(), alike: false, words: String::new() };
    song.whose.insert("ding".into(), vec![bobs.clone()]);
    assert_eq!(l.save_part(&part, "Doorbell", &song).as_deref(), Ok("Doorbell"));
    assert_eq!(l.save_part(&part, "Doorbell", &song).as_deref(), Ok("Doorbell 2"));
    let mut h = Hands::new(false);
    h.shell.desk.library = l;
    // This song has something else of that name.
    h.shell.desk.p.samples.insert("ding", ding(0.1));
    let before = h.raw();
    h.view.move_to(vec2(700.0, 860.0)).key("a");
    h.wait(300);
    h.view.type_text("doorbell").key("enter");
    h.wait(200);
    let desk = &h.shell.desk;
    let mut played = Vec::new();
    innards_song::pack::mentioned(&h.raw(), &mut played);
    assert_eq!(played, ["ding 2"]);
    assert_eq!(desk.p.samples.get("ding 2").map(|s| s.left()[0]), Some(0.5));
    assert_eq!(desk.p.whose.get("ding 2"), Some(&vec![bobs]));
    h.undo_is_one_step(&before);
    assert!(h.shell.desk.p.samples.get("ding 2").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn parts_are_found_and_placed() {
    let mut h = Hands::new(true);
    let before = h.raw();
    h.view.double_click(vec2(700.0, 860.0));
    h.wait(300);
    assert!(h.finder_open());
    h.view.key("escape");
    h.wait(300);
    assert!(!h.finder_open() && Arc::ptr_eq(&before, &h.raw()));
    for (words, kind) in [("ladder", "ladder"), ("wavetable", "wavetable"), ("one sample delay", "z")] {
        h.view.move_to(vec2(700.0, 860.0)).key("a");
        h.wait(300);
        assert!(h.finder_open(), "{words}");
        h.view.type_text(words).key("enter");
        h.wait(200);
        let id = h.state().one().expect(words);
        let n = h.patch().node(id).unwrap();
        let NodeKind::Prim(p) = &n.kind else { panic!("{words} found {}", n.label) };
        assert!(p.name().contains(kind), "{words} found {}", p.name());
        assert!(n.pos.is_some());
        h.undo_is_one_step(&before);
    }
    // Clicking works too, and so does a whole device.
    h.view.move_to(vec2(700.0, 860.0)).key("a").wait(200).type_text("Chorus");
    h.wait(200);
    h.view.click_on("part Chorus");
    h.wait(300);
    assert!(h.state().one().is_some());
    h.undo_is_one_step(&before);
}

#[test]
fn deleting_heals_and_grouping_can_be_undone() {
    let mut h = Hands::new(false);
    let before = h.raw();
    h.view.click(h.head("ladder")).key("backspace");
    h.go();
    assert!(!h.has("ladder"));
    let osc = h.id("oscillators");
    assert!(h.patch().edges.iter().any(|e| e.from.node == osc), "the oscillators go on to what followed the filter");
    h.undo_is_one_step(&before);

    let (a, b) = (h.head("ladder"), h.head("amp envelope"));
    h.view.click(a).mods(shift()).click(b).mods(NONE);
    h.go();
    assert_eq!(h.state().sel.len(), 2);
    h.view.key("cmd+g");
    h.wait(200);
    let id = h.state().one().expect("the group is selected");
    let NodeKind::Sub(s) = &h.patch().node(id).unwrap().kind else { panic!() };
    assert_eq!(s.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Prim(Prim::Kernel(_)))).count(), 2);
    assert!(h.shell.desk.studio.error(h.device).is_none());
    h.view.key("cmd+shift+g");
    h.wait(200);
    assert!(h.has("ladder") && h.has("amp envelope"));
    assert!(h.shell.desk.studio.error(h.device).is_none());
    h.view.key("cmd+z");
    h.go();
    h.undo_is_one_step(&before);
}

#[test]
fn a_rubber_band_selects_and_the_clipboard_carries_across_devices() {
    let mut h = Hands::new(false);
    let r = h.view.find("ladder").unwrap();
    h.view.drag(r.min() - vec2(12.0, 14.0), r.max() + vec2(2.0, 2.0));
    h.go();
    let ladder = h.id("ladder");
    assert!(h.state().sel.contains(&ladder));
    h.view.click(h.head("ladder")).key("cmd+c");
    h.go();
    let fx = h.shell.desk.p.tracks[0].inserts[0].id;
    h.shell.desk.go([Place::Patch { device: fx, path: vec![] }]);
    h.device = fx;
    h.wait(900);
    let before = h.raw();
    h.view.move_to(vec2(700.0, 860.0)).key("cmd+v");
    h.wait(100);
    assert!(h.has("ladder"));
    h.undo_is_one_step(&before);
}

#[test]
fn values_are_turned_in_place() {
    let mut h = Hands::new(false);
    let before = h.raw();
    let q = h.at("drive");
    h.view.drag(q, q - vec2(0.0, 40.0));
    h.go();
    let id = h.id("ladder");
    let p = h.patch();
    let port = (0..9).find(|i| p.input_name(Port { node: id, port: *i }) == "drive").unwrap();
    let e = p.edge_into(Port { node: id, port }).expect("a constant was made");
    let Some(innards_engine::Node { kind: NodeKind::Prim(Prim::Const(v)), pos: None, .. }) = p.node(e.from.node) else { panic!("docked") };
    assert!(*v > 0.05, "{v}");
    // Double-click: back to rest, and the constant is gone.
    h.view.wait(600).double_click(q);
    h.go();
    assert!(h.patch().edge_into(Port { node: id, port }).is_none());
    h.view.key("cmd+z");
    h.go();
    h.undo_is_one_step(&before);
    // A knob of the front.
    let q = h.at("resonance");
    h.view.drag(q, q - vec2(0.0, 50.0));
    h.go();
    assert!(h.shell.desk.p.device(h.device).unwrap().1.params["resonance"] > 0.4);
    h.view.key("cmd+z");
    h.go();
    assert!(h.shell.desk.p.device(h.device).unwrap().1.params.get("resonance").is_none_or(|v| (*v - 0.35).abs() < 1e-4));
}

#[test]
fn a_loop_is_explained_and_mended() {
    let mut h = Hands::new(false);
    let before = h.raw();
    // The filter's output back into the oscillators, with nothing added.
    let (a, b) = (h.at("ladder.lp4"), h.at("oscillators.detune"));
    h.view.mods(alt()).drag(a, b).mods(NONE);
    h.wait(400);
    assert!(h.shell.desk.studio.error(h.device).is_some());
    let path = h.path.clone();
    let p = problems::explain(h.shell.desk.studio.error(h.device).unwrap(), &h.raw(), &path);
    assert!(p.nodes.contains(&h.id("ladder")), "{}", p.text);
    h.view.click_on("Insert one-sample delay");
    h.wait(400);
    assert_eq!(h.shell.desk.studio.error(h.device), None);
    h.view.key("cmd+z").wait(50).key("cmd+z");
    h.go();
    assert!(same(&before, &h.raw()));
}

#[test]
fn voices_are_summed_when_they_reach_an_output() {
    let mut h = Hands::new(false);
    // Plainly, with ⌥: that needs mending.
    let (a, b) = (h.at("ladder.lp4"), h.at("out:left.left"));
    h.view.mods(alt()).drag(a, b).mods(NONE);
    h.wait(400);
    assert!(h.shell.desk.studio.error(h.device).is_some());
    h.view.click_on("Sum voices");
    h.wait(400);
    assert_eq!(h.shell.desk.studio.error(h.device), None);
    h.view.key("cmd+z").wait(50).key("cmd+z");
    h.go();
    // Without it, that is taken care of, and what was there is still heard.
    h.view.drag(h.at("ladder.lp4"), h.at("out:left.left"));
    h.wait(400);
    assert_eq!(h.shell.desk.studio.error(h.device), None);
    assert_eq!(h.source("out:left", "left").as_deref(), Some("mixer"));
}

#[test]
fn listening_is_never_saved() {
    let mut h = Hands::new(false);
    let before = h.raw();
    h.view.click(h.head("filter envelope")).key("h");
    h.wait(200);
    assert!(h.shell.desk.listening().is_some());
    assert!(Arc::ptr_eq(&before, &h.raw()) && h.shell.desk.can_undo().is_none());
    h.view.key("h");
    h.wait(100);
    assert!(h.shell.desk.listening().is_none());
}

#[test]
fn an_input_becomes_a_knob_on_the_front() {
    let mut h = Hands::new(false);
    let before = h.raw();
    h.view.right_click(h.at("ladder.drive")).wait(200);
    h.go();
    h.view.click_on("Make a knob on the front");
    h.wait(300);
    assert!(h.source("ladder", "drive").is_some());
    let front = |p: &Patch| p.meta.sections.iter().any(|s| s.params.iter().any(|n| n == "drive"));
    assert!(front(&h.raw()));
    // Renaming it renames it everywhere.
    h.view.key("f2").wait(100).key("cmd+a").type_text("dirt").key("enter");
    h.wait(100);
    let mut names = HashSet::new();
    edits::knob_names(&h.raw(), &mut names);
    assert!(names.contains("dirt") && !names.contains("drive"));
    assert!(h.raw().meta.sections.iter().any(|s| s.params.iter().any(|n| n == "dirt")));
    h.view.key("cmd+z");
    h.go();
    h.undo_is_one_step(&before);
}

#[test]
fn off_swapped_and_renamed() {
    let mut h = Hands::new(false);
    let before = h.raw();
    h.view.click(h.head("ladder")).key("m");
    h.go();
    assert!(h.patch().node(h.id("ladder")).unwrap().off);
    h.undo_is_one_step(&before);
    h.view.click(h.head("ladder")).key("f2").wait(100).key("cmd+a").type_text("mud").key("enter");
    h.wait(100);
    assert!(h.has("mud"));
    h.undo_is_one_step(&before);
    h.view.click(h.head("ladder")).key("s");
    h.wait(200);
    assert!(h.finder_open());
    h.view.type_text("svf");
    h.wait(100);
    h.shot("swap");
    h.view.key("enter");
    h.wait(200);
    let id = h.state().one().unwrap();
    let NodeKind::Prim(Prim::Kernel(k)) = &h.patch().node(id).unwrap().kind else { panic!() };
    assert_ne!(k.kind, "ladder");
    assert!(h.patch().edges.iter().any(|e| e.to.node == id) && h.patch().edges.iter().any(|e| e.from.node == id));
    h.undo_is_one_step(&before);
}

#[test]
fn tidy_only_moves_and_dives_go_inside() {
    let mut h = Hands::new(false);
    let from = h.head("ladder");
    h.view.drag(from, from + vec2(0.0, 300.0));
    h.go();
    let before = h.raw();
    h.view.key("escape").key("t");
    h.wait(700);
    assert_eq!(before.edges.len(), h.patch().edges.len());
    h.undo_is_one_step(&before);
    h.view.key("z");
    h.wait(300);
    h.view.double_click(h.head("oscillators"));
    h.wait(900);
    let osc = h.id("oscillators");
    assert_eq!(*h.shell.desk.place(), Place::Patch { device: h.device, path: vec![osc] });
    h.path = vec![osc];
    h.view.click(h.head("one")).key("cmd+d");
    h.wait(100);
    assert!(h.state().one().is_some());
    // What is shown may vanish under the hands.
    h.view.drag_hold(h.at("one.out"), vec2(900.0, 900.0));
    h.go();
    let d = h.device;
    h.shell.desk.edit("Remove", |p| p.tracks.retain(|t| t.instrument.as_ref().is_none_or(|i| i.id != d)));
    h.view.release(innards_ui::MouseButton::Primary);
    h.wait(300);
    assert!(h.shell.desk.p.device(d).is_none());
}

#[test]
fn parts_slip_into_cables() {
    let mut h = Hands::new(false);
    let osc = h.id("oscillators");
    let before = h.raw();
    let q = h.middle("oscillators.out", "ladder.in");
    // Double-click on a cable: what is chosen goes in between.
    h.view.double_click(q);
    h.wait(300);
    assert!(h.finder_open());
    h.view.type_text("tanh").key("enter");
    h.wait(200);
    let id = h.state().one().unwrap();
    let ladder = h.id("ladder");
    let between = |h: &Hands, id| {
        let p = h.patch();
        p.edges.iter().any(|e| e.from.node == osc && e.to.node == id) && p.edges.iter().any(|e| e.from.node == id && e.to.node == ladder)
    };
    assert!(between(&h, id));
    h.undo_is_one_step(&before);
    // A loose part is dropped on it.
    h.view.move_to(vec2(700.0, 860.0)).key("a").wait(200).type_text("tanh").key("enter");
    h.wait(600);
    let id = h.state().one().unwrap();
    let before = h.raw();
    let label = h.patch().node(id).unwrap().label.clone();
    let from = h.at(&label);
    let q = h.middle("oscillators.out", "ladder.in");
    h.view.drag_hold(from, q);
    h.wait(100);
    h.shot("mid-drop");
    h.view.release(innards_ui::MouseButton::Primary);
    h.wait(200);
    assert!(between(&h, id));
    h.undo_is_one_step(&before);
    // Arrow keys move it.
    let x = h.patch().node(id).unwrap().pos.unwrap()[0];
    h.view.click(h.at(&label)).key("right");
    h.go();
    assert!(h.patch().node(id).unwrap().pos.unwrap()[0] > x);
    h.undo_is_one_step(&before);
}

#[test]
fn sockets_of_a_patch_come_and_go() {
    let mut h = Hands::new(false);
    let before = h.raw();
    let osc = h.id("oscillators");
    h.view.double_click(h.head("oscillators"));
    h.wait(900);
    h.path = vec![osc];
    let ins = h.patch().inputs.len();
    h.view.right_click(vec2(700.0, 900.0));
    h.wait(300);
    h.view.click_on("Add an input");
    h.wait(300);
    assert_eq!(h.patch().inputs.len(), ins + 1);
    h.view.key("f2").wait(100).key("cmd+a").type_text("wobble").key("enter");
    h.wait(100);
    assert_eq!(h.patch().inputs.last().unwrap(), "wobble");
    h.shot("inside");
    assert_eq!(h.state().sel.len(), 1, "still selected");
    h.view.key("backspace");
    h.wait(100);
    assert_eq!(h.patch().inputs.len(), ins);
    h.view.key("cmd+z").wait(50).key("cmd+z").wait(50).key("cmd+z");
    h.go();
    h.path.clear();
    assert!(same(&before, &h.raw()));
}

#[test]
fn a_knob_becomes_a_number_and_a_patch_can_be_emptied() {
    let mut h = Hands::new(false);
    let before = h.raw();
    h.view.right_click(h.at("resonance.out") - vec2(16.0, 0.0));
    h.wait(300);
    h.view.click_on("Turn into a number");
    h.wait(200);
    let mut names = HashSet::new();
    edits::knob_names(&h.raw(), &mut names);
    assert!(!names.contains("resonance"));
    assert!(h.source("ladder", "resonance").is_some());
    h.undo_is_one_step(&before);
    h.view.click(vec2(700.0, 900.0)).key("cmd+a").key("backspace");
    h.wait(600);
    assert!(h.patch().nodes.iter().all(|n| h.patch().is_boundary(n.id)));
    h.shot("empty");
    h.undo_is_one_step(&before);
}

/// `SHOTS=dir`: what hands see in the middle of things.
#[test]
fn in_the_middle_of_things() {
    let mut h = Hands::new(false);
    h.shell.desk.toggle_play();
    h.wait(900);
    let (a, b) = (h.at("resonance.out"), h.at("ladder.drive"));
    h.view.drag_hold(a, b + vec2(-14.0, 6.0));
    h.wait(100);
    h.shot("mid-wire");
    h.view.key("escape").release(innards_ui::MouseButton::Primary);
    h.go();
    let q = h.middle("oscillators.out", "ladder.in");
    h.view.move_to(q);
    h.wait(700);
    h.shot("mid-scope");
    h.view.click(q);
    h.wait(200);
    h.view.right_click(q);
    h.wait(300);
    h.shot("mid-cable");
    let before = h.raw();
    h.view.click_on("Cut cable");
    h.go();
    let (osc, ladder) = (h.id("oscillators"), h.id("ladder"));
    assert!(!h.patch().edges.iter().any(|e| e.from.node == osc && e.to.node == ladder), "cut");
    h.undo_is_one_step(&before);
    h.wait(200);
    let q = h.head("ladder");
    h.view.drag_hold(q, q + vec2(40.0, -120.0));
    h.wait(100);
    h.shot("mid-move");
    h.view.key("escape").release(innards_ui::MouseButton::Primary);
    h.go();
    let r = h.view.find("amp envelope").unwrap();
    h.view.drag_hold(r.min() - vec2(190.0, 10.0), r.max() - vec2(60.0, 90.0));
    h.wait(100);
    h.shot("mid-marquee");
    h.view.release(innards_ui::MouseButton::Primary);
    h.go();
    h.view.right_click(h.head("amp envelope"));
    h.wait(300);
    h.shot("mid-menu");
    h.view.key("escape").wait(200).key("escape");
    h.wait(200);
    h.view.click(h.head("filter envelope")).key("h").key("i");
    h.wait(1200);
    h.shot("mid-inspector");
    h.view.key("h").key("i");
    h.wait(500);
    h.view.drag(h.at("ladder.lp4"), h.at("oscillators.detune"));
    h.wait(700);
    h.shot("mid-problem");
    // On the way into a patch, and what it looks like when it opens.
    h.view.key("cmd+z").wait(300);
    h.view.double_click(h.head("oscillators"));
    for i in 0..6 {
        h.wait(66);
        h.shot(&format!("mid-dive-{i}"));
    }
}

/// What someone does on their first evening, and all of it can be undone.
#[test]
fn a_newcomer_builds_something() {
    let mut h = Hands::new(false);
    let start = h.raw();
    h.shell.desk.toggle_play();
    h.wait(300);
    h.shot("new-0-hint");
    let place = h.free_spot();
    // An oscillator, from an empty place.
    h.view.double_click(place);
    h.wait(300);
    h.view.type_text("oscillator").key("enter");
    h.wait(400);
    let osc = h.state().one().expect("the new part is selected");
    let NodeKind::Prim(p) = &h.patch().node(osc).unwrap().kind else { panic!("not a part") };
    assert!(p.name().contains("osc"), "found {}", p.name());
    h.shot("new-1-added");
    assert!(h.covers_nothing(osc));
    let mine = h.patch().node(osc).unwrap().label.clone();
    // Wire it into the filter, beside what is there.
    let sources = |h: &Hands, name: &str| h.source(name, "in");
    assert_eq!(sources(&h, "ladder").as_deref(), Some("oscillators"));
    h.view.drag_hold(h.at(&format!("{mine}.sine")), h.at("ladder.in"));
    h.wait(100);
    h.shot("new-2-wiring");
    // ⌥: instead of what is there, not mixed with it.
    h.view.mods(alt()).release(innards_ui::MouseButton::Primary).mods(NONE);
    h.wait(300);
    assert_eq!(sources(&h, "ladder").as_deref(), Some(mine.as_str()));
    h.shot("new-3-wired");
    // A filter into that cable.
    let q = h.middle(&format!("{mine}.sine"), "ladder.in");
    h.view.double_click(q);
    h.wait(300);
    h.view.type_text("state variable").key("enter");
    h.wait(400);
    let svf = h.state().one().unwrap();
    let ladder = h.id("ladder");
    let p = h.patch();
    assert!(p.edges.iter().any(|e| e.from.node == osc && e.to.node == svf) && p.edges.iter().any(|e| e.from.node == svf && e.to.node == ladder));
    let label = p.node(svf).unwrap().label.clone();
    h.shot("new-4-filter");
    // A knob on the front for its cutoff.
    h.view.right_click(h.at(&format!("{label}.cutoff")));
    h.wait(300);
    h.view.click_on("Make a knob on the front");
    h.wait(400);
    h.shot("new-5-knob");
    // Listen, look, stop.
    h.view.key("escape").wait(100);
    h.view.click(h.head(&label)).key("h");
    h.wait(300);
    assert!(h.shell.desk.listening().is_some());
    h.shot("new-6-listening");
    h.view.key("h");
    h.wait(100);
    // Both into a box of their own.
    let (a, b) = (h.head(&mine), h.head(&label));
    h.view.click(a).mods(shift()).click(b).mods(NONE).key("cmd+g");
    h.wait(700);
    let group = h.state().one().expect("the group is selected");
    assert!(matches!(h.patch().node(group).unwrap().kind, NodeKind::Sub(_)));
    assert!(h.shell.desk.studio.error(h.device).is_none());
    h.shot("new-7-grouped");
    assert!(h.covers_nothing(group));
    for _ in 0..5 {
        h.view.key("cmd+z");
        h.wait(50);
    }
    assert!(same(&start, &h.raw()), "five steps back to the start");
}

/// CPU per frame of the whole window, for every stock device:
/// `cargo test -p innards speed_of_patches -- --ignored --nocapture`.
#[test]
#[ignore = "takes a while"]
fn speed_of_patches() {
    let mut all = Vec::new();
    // Also inside: all the pads of a drum machine, and a patch of 160 parts.
    let inside: [(&str, &[&str]); 3] = [("thump", &["pads"]), ("vocoder", &["carrier", "chord"]), ("big", &[])];
    let stock = innards_devices::devices().map(|d| (d.id, &[][..]));
    for (name, way) in stock.chain(inside) {
        let mut desk = Desk::offline();
        desk.open(fixture::song(), None);
        let t = desk.p.tracks[0].id;
        desk.select_track(t);
        desk.add_stock(if name == "big" { "thump" } else { name }, None);
        let device = desk.sel.device.unwrap();
        let mut path = Vec::new();
        for w in way {
            let p = desk.p.device(device).unwrap().1.patch.clone();
            path.extend(patch_at(&p, &path).unwrap().nodes.iter().find(|n| n.label == *w).map(|n| n.id));
        }
        if name == "big" {
            desk.rewire("Open all", device, &[], |p| {
                while p.nodes.len() < 160 {
                    let Some(id) = p.nodes.iter().find(|n| matches!(n.kind, NodeKind::Sub(_))).map(|n| n.id) else { break };
                    p.dissolve(id);
                }
            });
        }
        let nodes = patch_at(&desk.p.device(device).unwrap().1.patch, &path).unwrap().nodes.len();
        desk.go([Place::Patch { device, path }]);
        desk.toggle_play();
        let mut shell = Shell::new(desk);
        shell.arrive();
        let mut view = Headless::new(1440, 900, 2.0).unwrap();
        let mut times = Vec::new();
        let mut first = 0.0f32;
        for i in 0..150 {
            shell.desk.run(1.0 / 60.0);
            let t = std::time::Instant::now();
            view.frame(&mut shell);
            first = first.max(t.elapsed().as_secs_f32() * 1000.0);
            if i > 60 {
                times.push(t.elapsed().as_secs_f32() * 1000.0);
            }
        }
        times.sort_by(f32::total_cmp);
        if name == "big" && let Ok(dir) = std::env::var("SHOTS") {
            view.screenshot(&std::path::Path::new(&dir).join("big.png")).unwrap();
        }
        all.push((times[times.len() / 2], times[times.len() * 95 / 100], nodes, format!("{name} {way:?} longest {first:.0} ms")));
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    for a in all.iter().take(25) {
        println!("{:6.2} ms median {:6.2} ms 95% {:4} nodes  {}", a.0, a.1, a.2, a.3);
    }
}

/// A stock device seen from the song, playing, and the way into it. `big` is
/// a synthesizer with all its parts in one patch.
fn before_the_dive(name: &str) -> (Shell, Headless, Place) {
    let mut desk = Desk::offline();
    desk.open(fixture::song(), None);
    let t = desk.p.tracks[0].id;
    desk.select_track(t);
    desk.add_stock(if name == "big" { "thump" } else { name }, None);
    let device = desk.sel.device.unwrap();
    if name == "big" {
        desk.rewire("Open all", device, &[], |p| {
            while p.nodes.len() < 160 {
                let Some(id) = p.nodes.iter().find(|n| matches!(n.kind, NodeKind::Sub(_))).map(|n| n.id) else { break };
                p.dissolve(id);
            }
            p.nodes.iter_mut().for_each(|n| n.pos = None);
        });
    }
    desk.toggle_play();
    let mut shell = Shell::new(desk);
    shell.arrive();
    let mut view = Headless::new(1440, 900, 2.0).unwrap();
    for _ in 0..30 {
        shell.desk.run(1.0 / 60.0);
        view.frame(&mut shell);
    }
    (shell, view, Place::Patch { device, path: vec![] })
}

#[test]
fn a_large_patch_opens_without_holding_up_a_frame() {
    let (mut shell, mut view, place) = before_the_dive("big");
    let Place::Patch { device, .. } = place else { panic!() };
    let patch = shell.desk.p.device(device).unwrap().1.patch.clone();
    let right = Scene::new(&patch, &mut HashMap::new()).places();
    let go = nodeface::layouts::held_back();
    shell.desk.go([place]);
    view.frame(&mut shell);
    // The interface went on without it.
    let empty = |s: &Shell| s.views.patch.levels[&(device, vec![])].scene.items.is_empty();
    assert!(empty(&shell));
    drop(go);
    // A minute at most: the machine may be busy with other tests.
    for _ in 0..6000 {
        std::thread::sleep(Duration::from_millis(10));
        view.frame(&mut shell);
        if !empty(&shell) {
            break;
        }
    }
    // It looks as if it had been waited for, and is seen from where it should.
    let l = &shell.views.patch.levels[&(device, vec![])];
    assert_eq!(l.scene.places(), right);
    assert_eq!(l.canvas, overview(shell.views.patch.stage, l.scene.bounds));
}

/// The longest frame while a patch is opened for the first time, with
/// layouts on their own thread as in the window:
/// `cargo test -p innards speed_of_opening -- --ignored --nocapture`.
#[test]
#[ignore = "takes ten minutes"]
fn speed_of_opening() {
    nodeface::layouts::in_background();
    let mut rows = Vec::new();
    for name in innards_devices::devices().map(|d| d.id).chain(["big"]) {
        // The best of three: other programs run too.
        let mut best = vec![f32::MAX; 60];
        for _ in 0..3 {
            let (mut shell, mut view, place) = before_the_dive(name);
            shell.desk.go([place]);
            for b in &mut best {
                shell.desk.run(1.0 / 60.0);
                let t = std::time::Instant::now();
                view.frame(&mut shell);
                let ms = t.elapsed().as_secs_f32() * 1000.0;
                *b = b.min(ms);
                std::thread::sleep(Duration::from_millis(16).saturating_sub(t.elapsed()));
            }
        }
        rows.push((best.iter().copied().fold(0.0, f32::max), name));
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    for r in rows.iter().take(12) {
        println!("longest frame {:5.1} ms  {}", r.0, r.1);
    }
}

#[test]
fn a_knob_gets_named_choices_and_a_help_text() {
    let mut h = Hands::new(false);
    h.view.right_click(h.at("ladder.drive")).wait(200);
    h.go();
    h.view.click_on("Make a knob on the front");
    h.wait(300);
    let spec = |h: &Hands| -> innards_engine::ParamSpec {
        let d = h.shell.desk.p.device(h.device).expect("device").1.param_specs();
        d.into_iter().find(|s| s.name == "drive").expect("the knob")
    };
    if h.view.find("knob help").is_none() {
        h.view.key("i");
        h.wait(400);
    }
    h.view.click_on("Steps");
    h.wait(200);
    let max = spec(&h).max;
    assert!((1.0..=23.0).contains(&max), "{max}");
    h.view.click_on("Name the steps");
    h.wait(200);
    assert_eq!(spec(&h).choices.len(), max as usize + 1);
    h.view.click_on("choice 1");
    h.view.key("cmd+a").type_text("Clean").key("enter");
    h.wait(200);
    h.view.click_on("Add a choice");
    h.wait(200);
    let s = spec(&h);
    assert_eq!((s.choices[0].as_str(), s.max, s.choices.len()), ("Clean", max + 1.0, max as usize + 2));
    h.shot("named-choices");
    let help = h.view.find("knob help").expect("help").center();
    h.view.click(help).key("cmd+a").type_text("How dirty").key("cmd+enter");
    h.wait(200);
    assert_eq!(spec(&h).doc, "How dirty");
    h.view.click_on("Only numbers");
    h.wait(200);
    assert!(spec(&h).choices.is_empty());
}

#[test]
fn the_front_is_ordered_and_named() {
    let mut h = Hands::new(false);
    if h.view.find("add a section").is_none() && h.view.find("Add a section").is_none() {
        h.view.key("i");
        h.wait(400);
    }
    let front = |h: &Hands| h.raw().meta.sections.clone();
    let before = front(&h);
    let (a, b) = (before[0].title.clone(), before[1].title.clone());
    // The first goes below the second.
    let last = h.at(&format!("section {}", before[2].title));
    h.view.drag(h.at(&format!("section {a}")), last);
    h.wait(200);
    let now = front(&h);
    assert_eq!((now[0].title.as_str(), now[1].title.as_str()), (b.as_str(), a.as_str()));
    assert_eq!(now.len(), before.len());
    // A new one, named, with a knob and a picture.
    h.view.click_on("Add a section");
    h.wait(200);
    h.view.click_on("section title");
    h.view.key("cmd+a").type_text("Mine").key("enter");
    h.wait(200);
    assert_eq!(front(&h).last().unwrap().title, "Mine");
    h.view.click_on("Add a knob");
    h.wait(200);
    h.view.key("down").key("down").key("enter");
    h.wait(200);
    let mine = front(&h).last().unwrap().clone();
    assert_eq!(mine.params.len(), 1, "{mine:?}");
    assert_eq!(front(&h).iter().filter(|s| s.params.contains(&mine.params[0])).count(), 1);
    h.view.click_on("Picture");
    h.wait(200);
    h.view.click_on("Wave");
    h.wait(200);
    let mine = front(&h).last().unwrap().clone();
    assert_eq!(mine.view, innards_engine::View::Scope);
    assert!(mine.source.is_some());
    h.shot("front");
    h.view.click_on("Remove the section");
    h.wait(200);
    assert_eq!(front(&h).len(), before.len());
    h.shell.desk.undo();
    assert_eq!(front(&h).last().unwrap().title, "Mine");
}

/// The first groups of all songs were just called "group".
#[test]
fn only_copies_are_made_alike() {
    let mut h = Hands::new(false);
    let group = |h: &mut Hands, part: &str, other: &str| {
        let (a, b) = (h.head(part), h.head(other));
        h.view.click(a).mods(shift()).click(b).mods(NONE);
        h.go();
        h.view.key("cmd+g");
        h.wait(300);
        h.state().one().expect("the group is selected")
    };
    let id = group(&mut h, "ladder", "amp envelope");
    let first = h.patch().node(id).unwrap().clone();
    let NodeKind::Sub(s) = &first.kind else { panic!() };
    let s = s.clone();
    assert_eq!(edits::group_name(&h.raw(), h.patch(), "group"), "group 2");
    // Another part by the same name, with other sockets, and a true copy.
    let other = Patch { name: s.name.clone(), ..Patch::default() };
    let mut copy = (*s).clone();
    copy.nodes[0].off = true;
    let mut root = (*h.raw()).clone();
    let stranger = root.add_node("stranger".into(), NodeKind::Sub(Arc::new(other.clone())), [0.0, 900.0]);
    let twin = root.add_node("twin".into(), NodeKind::Sub(Arc::new(copy)), [300.0, 900.0]);
    assert_eq!(edits::unlike(&root, &[id], &s), 1);
    let mut root = Arc::new(root);
    assert_eq!(edits::make_alike(&mut root, &[id], &s), 1);
    let inside = |n: NodeId| if let NodeKind::Sub(s) = &root.node(n).unwrap().kind { s.clone() } else { panic!() };
    assert!(same(&inside(twin), &s) && same(&inside(stranger), &other));
    assert_eq!(edits::unlike(&root, &[id], &s), 0);
}

#[test]
fn a_new_knob_has_nothing_of_an_old_one() {
    let mut h = Hands::new(false);
    let device = h.device;
    let target = innards_song::Target::Param { device, name: "drive".into() };
    let t = h.shell.desk.p.tracks[0].id;
    h.shell.desk.edit("Before", |p| {
        p.device_mut(device).unwrap().params.insert("drive".into(), 0.77);
        p.track_mut(t).unwrap().automation.push(innards_song::Lane::new(target.clone()));
    });
    h.wait(100);
    let left = |h: &Hands| {
        let p = &h.shell.desk.p;
        let lanes = p.track(t).unwrap().automation.iter().filter(|a| a.target == target).count();
        (p.device(device).unwrap().1.params.get("drive").copied(), lanes)
    };
    h.view.right_click(h.at("ladder.drive")).wait(200);
    h.go();
    h.view.click_on("Make a knob on the front");
    h.wait(300);
    assert_eq!(left(&h), (None, 0));
    h.view.key("cmd+z");
    h.go();
    assert_eq!(left(&h), (Some(0.77), 1), "one step");
}

#[test]
fn pictures_follow_their_part() {
    let mut h = Hands::new(false);
    let device = h.device;
    h.shell.desk.edit("A picture", |p| {
        let q = Arc::make_mut(&mut p.device_mut(device).unwrap().patch);
        q.meta.sections[0].source = Some("ladder".into());
    });
    h.wait(200);
    let source = |h: &Hands| h.raw().meta.sections[0].source.clone().unwrap();
    // The same chip as before, whatever it is called and wherever it is.
    let shown = |h: &Hands| {
        let s = crate::parts::plate::anatomy::source(&h.raw(), &source(h)).expect("found");
        patch_at(&h.raw(), &s.path).unwrap().node(s.node).unwrap().label.clone()
    };
    h.view.click(h.head("ladder")).key("f2").wait(100).key("cmd+a").type_text("steps").key("enter");
    h.wait(200);
    assert_eq!((source(&h).as_str(), shown(&h).as_str()), ("steps", "steps"));
    let (a, b) = (h.head("steps"), h.head("amp envelope"));
    h.view.click(a).mods(shift()).click(b).mods(NONE);
    h.go();
    h.view.key("cmd+g");
    h.wait(300);
    assert_eq!((source(&h).as_str(), shown(&h).as_str()), ("group/steps", "steps"));
    h.view.key("cmd+shift+g");
    h.wait(300);
    assert_eq!((source(&h).as_str(), shown(&h).as_str()), ("steps", "steps"));
}

/// The name of whoever made something goes along with every piece of it.
#[test]
fn copied_wiring_and_kept_parts_say_whose_they_are() {
    let mut h = Hands::new(false);
    let dir = std::env::temp_dir().join(format!("innards-parts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    h.shell.desk.library = crate::library::Library::at(&dir);
    let device = h.device;
    let kim = innards_engine::graph::Origin { work: "“House” by Kim".into(), ..Default::default() };
    h.shell.desk.edit("Theirs", |p| {
        let q = Arc::make_mut(&mut p.device_mut(device).unwrap().patch);
        q.meta.from.push(kim.clone());
    });
    h.wait(200);
    let origins = |p: &Patch| {
        let mut all = Vec::new();
        crate::packs::origins(p, &mut all);
        all
    };
    let (a, b) = (h.head("ladder"), h.head("amp envelope"));
    h.view.click(a).mods(shift()).click(b).mods(NONE);
    h.go();
    h.view.key("cmd+g");
    h.wait(300);
    h.view.key("cmd+c");
    h.go();
    h.view.right_click(h.head("group")).wait(200);
    h.go();
    h.view.click_on("Keep as my own part");
    h.wait(200);
    let part = h.shell.desk.library.parts().pop().expect("kept");
    let part = h.shell.desk.library.load_device(&part).expect("opens");
    assert_eq!(origins(&part), std::slice::from_ref(&kim));
    let fx = h.shell.desk.p.tracks[0].inserts[0].id;
    h.shell.desk.go([Place::Patch { device: fx, path: vec![] }]);
    h.device = fx;
    h.wait(900);
    assert!(origins(&h.raw()).is_empty());
    for _ in 0..2 {
        h.view.move_to(vec2(700.0, 860.0)).key("cmd+v");
        h.wait(200);
        assert_eq!(origins(&h.raw()), std::slice::from_ref(&kim), "once is enough");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_knob_below_zero_has_no_ratio() {
    let mut h = Hands::new(false);
    h.view.right_click(h.at("ladder.drive")).wait(200);
    h.go();
    h.view.click_on("Make a knob on the front");
    h.wait(300);
    let device = h.device;
    let spec = |h: &Hands| {
        let d = h.shell.desk.p.device(device).expect("device").1.param_specs();
        d.into_iter().find(|s| s.name == "drive").expect("the knob")
    };
    let below = |min: f32, max: f32, h: &Hands| innards_engine::ParamSpec { min, max, default: min, curve: innards_engine::Curve::Linear, ..spec(h) };
    if h.view.find("knob help").is_none() {
        h.view.key("i");
        h.wait(400);
    }
    let new = below(-60.0, 0.0, &h);
    h.shell.desk.edit("Below", |p| actions::change_knob(p, device, "drive", &new));
    h.wait(200);
    h.view.click_on("Ratio");
    h.wait(200);
    assert_eq!(spec(&h), new);
    let new = below(-1.0, 0.0005, &h);
    h.shell.desk.edit("Nearly", |p| actions::change_knob(p, device, "drive", &new));
    h.wait(200);
    h.view.click_on("Ratio");
    h.wait(200);
    let s = spec(&h);
    assert!(s.curve == innards_engine::Curve::Log && s.min >= 0.0 && s.max > s.min, "{s:?}");
}
