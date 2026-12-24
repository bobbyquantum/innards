//! A sound designer at work: whole jobs, by hand, with the hands counted.

use innards_song::{RenderOptions, render};

use super::tests::Hands;
use super::*;

/// Counts what a person would call one action.
struct Job {
    h: Hands,
    hands: usize,
}

impl Job {
    /// An empty device in the fixture's song, opened by its command.
    fn new(effect: bool) -> Self {
        let h = Hands::new(false);
        let mut j = Self { h, hands: 0 };
        j.key("cmd+k").words(if effect { "new empty effect" } else { "new empty instrument" });
        let Place::Patch { device, .. } = j.h.shell.desk.place().clone() else { panic!("not in a patch") };
        j.h.device = device;
        j.h.wait(700);
        j
    }
    fn key(&mut self, k: &str) -> &mut Self {
        self.hands += 1;
        self.h.view.key(k);
        self.h.wait(300);
        self
    }
    /// Type and Enter: counted as two.
    fn words(&mut self, w: &str) -> &mut Self {
        self.hands += 2;
        self.h.view.type_text(w);
        self.h.wait(150);
        self.h.view.key("enter");
        self.h.wait(450);
        self
    }
    fn click(&mut self, name: &str) -> &mut Self {
        self.hands += 1;
        self.h.view.click_on(name);
        self.h.wait(500);
        self
    }
    fn wire(&mut self, from: &str, to: &str) -> &mut Self {
        self.hands += 1;
        let (a, b) = (self.h.at(from), self.h.at(to));
        self.h.view.drag(a, b);
        self.h.wait(450);
        self
    }
    /// See everything: once more if parts were selected.
    fn whole(&mut self) -> &mut Self {
        if !self.h.state().sel.is_empty() {
            self.key("z");
        }
        self.key("z")
    }
    /// A part on an empty place.
    fn add(&mut self, what: &str) -> &mut Self {
        let q = self.h.free_spot();
        self.hands += 1;
        self.h.view.double_click(q);
        self.h.wait(300);
        self.words(what)
    }
    /// The same with ⌥: a plain cable.
    fn wire_plainly(&mut self, from: &str, to: &str) -> &mut Self {
        self.h.view.mods(super::tests::alt());
        self.wire(from, to);
        self.h.view.mods(innards_ui::Mods::NONE);
        self
    }
    /// A part into a cable.
    fn put(&mut self, from: &str, to: &str, what: &str) -> &mut Self {
        let q = self.h.middle(from, to);
        self.hands += 1;
        self.h.view.double_click(q);
        self.h.wait(300);
        self.words(what)
    }
    /// The input under the pointer becomes a knob.
    fn knob(&mut self, input: &str) -> &mut Self {
        let q = self.h.at(input);
        self.h.view.move_to(q);
        self.h.wait(50);
        self.key("p")
    }
    fn tidy(&mut self) -> &mut Self {
        self.key("t").whole()
    }
    fn error(&self) -> Option<&str> {
        self.h.shell.desk.studio.error(self.h.device)
    }
    fn knobs(&self) -> Vec<String> {
        self.h.shell.desk.p.device(self.h.device).unwrap().1.param_specs().into_iter().map(|s| s.name).collect()
    }
    /// What the song's track with this device sounds like, with the notes
    /// of the fixture's first track that has some: left and right.
    fn sound(&self) -> [Vec<f32>; 2] {
        let mut p = self.h.shell.desk.p.clone();
        let track = p.device(self.h.device).unwrap().0.id;
        let clips = p.tracks.iter().find(|t| t.clips.iter().any(|c| c.notes().is_some_and(|n| !n.is_empty()))).unwrap().clips.clone();
        if p.track(track).unwrap().clips.is_empty() {
            p.track_mut(track).unwrap().clips = clips;
        }
        p.tracks.retain(|t| t.id == track);
        let r = render(&p, &RenderOptions { tail: 0.5, helpers: 0, ..Default::default() }, |_| true);
        [r.left, r.right]
    }
}

fn level(x: &[f32]) -> f32 {
    20.0 * innards_dsp::testkit::rms(x).max(1e-9).log10()
}

/// Two oscillators, a mixer, a filter with its own envelope, an amplifier
/// with another, voices added up, an echo, four knobs; kept and used again.
#[test]
fn a_synth_from_nothing() {
    let mut j = Job::new(false);
    j.h.shot("synth-0-empty");
    j.click("Start with a simple voice");
    assert_eq!(j.error(), None);
    j.h.shot("synth-1-start");
    assert!(level(&j.sound()[0]) > -40.0, "it plays at once");
    j.add("oscillator");
    j.wire("oscillator 2.out", "amplifier.in");
    assert_eq!(j.h.source("amplifier", "in").as_deref(), Some("mixer"));
    j.put("mixer.out", "amplifier.in", "lowpass");
    let filter = j.h.source("amplifier", "in").unwrap();
    j.add("envelope");
    assert_eq!(j.h.source("envelope 2", "gate").as_deref(), Some("gate"));
    j.tidy();
    j.h.shot("synth-2-wired");
    j.wire("envelope 2.out", &format!("{filter}.cutoff"));
    assert_eq!(j.h.source(&filter, "cutoff").as_deref(), Some("sweep"));
    j.tidy();
    j.h.shot("synth-2b-swept");
    j.put("sum voices.out", "out:left.left", "echo");
    j.h.shot("synth-2c-echo");
    assert_eq!(j.h.source("out:right", "right").as_deref(), Some("echo"));
    assert_eq!(j.h.source("echo", "right").as_deref(), Some("sum voices"));
    j.tidy();
    for k in [format!("{filter}.cutoff"), "sweep.octaves".into(), format!("{filter}.resonance"), "echo.mix".into()] {
        j.knob(&k);
    }
    j.h.view.key("escape");
    j.h.wait(900);
    j.h.shot("synth-3-done");
    assert_eq!(j.error(), None);
    assert_eq!(j.knobs().iter().filter(|k| ["cutoff", "cutoff sweep", "resonance", "echo mix"].contains(&k.as_str())).count(), 4, "{:?}", j.knobs());
    let [l, r] = j.sound();
    assert!((-32.0..-8.0).contains(&level(&l)) && (-32.0..-8.0).contains(&level(&r)), "{} {}", level(&l), level(&r));
    // Kept under a name.
    let dir = std::env::temp_dir().join(format!("innards-own-synth-{}", std::process::id()));
    j.h.shell.desk.library = crate::library::Library::at(&dir);
    j.click("Save as my own device");
    j.key("cmd+a").words("Dusk");
    assert_eq!(j.h.shell.desk.library.devices().iter().map(|d| d.name.clone()).collect::<Vec<_>>(), ["Dusk"]);
    let built = j.hands;
    println!("a synth in {built} actions");
    assert!(built <= 46, "{built} actions");
    // And played by another track.
    let track = j.h.shell.desk.p.tracks.iter().find(|t| t.inserts.is_empty() && t.instrument.as_ref().is_some_and(|d| d.id != j.h.device && d.patch.inputs.is_empty())).unwrap();
    let other = track.id;
    j.h.shell.desk.go([Place::Track(other)]);
    j.h.wait(1200);
    j.click("Device menu").click("Replace…").words("Dusk");
    j.h.wait(500);
    j.h.shot("synth-4-elsewhere");
    let t = j.h.shell.desk.p.track(other).unwrap();
    let d = t.instrument.as_ref().unwrap();
    assert!(t.inserts.is_empty());
    assert!(d.name == "Dusk", "{}", d.name);
    let _ = std::fs::remove_dir_all(dir);
}

/// Everyday words lead to the right part.
#[test]
fn parts_are_found_by_everyday_words() {
    let mut h = Hands::new(false);
    for (words, want) in [
        ("lowpass", "State variable filter"),
        ("low pass", "State variable filter"),
        ("LFO", "LFO"),
        ("envelope", "Envelope ADSR"),
        ("wavefolder", "Wavefolder"),
        ("ratchet", "Ratchet"),
        ("vca", "Amplifier"),
        ("mixer", "Mixer"),
        ("note to hz", "Pitch"),
        ("reverb", "Plate"),
        ("sidechain", "Ducker"),
        ("pan", "Pan"),
        ("sequencer", "Step sequencer"),
    ] {
        let q = h.free_spot();
        h.view.move_to(q).key("a").wait(200).type_text(words);
        h.wait(200);
        let f = &h.shell.views.patch.finder;
        assert_eq!(f.first(), Some(want), "for {words}");
        h.view.key("escape");
        h.wait(200);
    }
    // Several things are random.
    let q = h.free_spot();
    h.view.move_to(q).key("a").wait(200).type_text("random");
    h.wait(200);
    h.shot("find-random");
    if std::env::var("SHOTS").is_ok() {
        h.view.key("escape").wait(200).key("a").wait(200).type_text("additive");
        h.wait(200);
        h.shot("find-additive");
        h.view.key("escape").wait(200).key("a").wait(200).type_text("random");
        h.wait(200);
    }
    let all = h.shell.views.patch.finder.names();
    for want in ["Random", "Chaos", "Sample & hold", "Noise", "LFO"] {
        assert!(all.iter().take(12).any(|n| *n == want), "{want} is not among {all:?}");
    }
}

/// Things the maker of a synth didn't plan.
#[test]
fn a_synth_is_bent() {
    let h = Hands::new(false);
    let mut j = Job { h, hands: 0 };
    let start = j.h.raw();
    j.whole();
    // The filter's output back into the oscillators' pitch: a loop, a
    // sound where a frequency is wanted.
    j.wire("ladder.lp4", "oscillators.hz");
    assert_eq!(j.h.source("oscillators", "hz").as_deref(), Some("sweep"));
    // It has the time it needs to go round.
    assert_eq!(j.error(), None);
    assert!(j.h.has("one sample"));
    j.h.shot("bent-1-loop");
    j.tidy();
    j.h.shot("bent-2-mended");
    let [l, _] = j.sound();
    assert!(l.iter().all(|x| x.abs() <= 1.0) && level(&l) > -40.0);
    // Chaos of its own for every voice, into the filter.
    j.add("chaos");
    j.whole();
    j.wire("chaos.x", "ladder.cutoff");
    j.h.shot("bent-3-chaos");
    assert_eq!(j.error(), None);
    // The filter becomes an electrical circuit; its cables stay.
    j.tidy();
    let into = j.h.source("ladder", "in");
    assert!(into.is_some());
    j.whole();
    let q = j.h.head("ladder");
    j.h.view.click(q);
    j.h.wait(100);
    j.key("s").words("Transistor Ladder");
    j.whole();
    j.h.shot("bent-4-circuit");
    let [l, _] = j.sound();
    assert!(level(&l) > -45.0, "{} dB", level(&l));
    assert_eq!(j.error(), None);
    let circuit = j.h.patch().nodes.iter().find(|n| matches!(n.kind, NodeKind::Prim(Prim::Circuit { .. }))).expect("a circuit").label.clone();
    assert_eq!(j.h.source(&circuit, "In"), into);
    assert_eq!(j.h.source(&circuit, "Cutoff").as_deref(), Some("frequency to dial"));
    assert!(!same_wiring(&start, &j.h.raw()));
}

fn same_wiring(a: &Patch, b: &Patch) -> bool {
    a.nodes.len() == b.nodes.len() && a.edges == b.edges
}

/// An effect made of delay lines, with every classic mistake on the way.
#[test]
fn an_effect_and_the_classic_mistakes() {
    let mut j = Job::new(true);
    j.h.shot("effect-0-empty");
    // Two delays in the way of the sound, and a filter.
    j.put("in:left.left", "out:left.left", "delay line");
    j.put("delay line.out", "out:left.left", "lowpass");
    let filter = j.h.source("out:left", "left").unwrap();
    // The loop: back to the start, mixed with what comes in.
    j.whole();
    j.wire(&format!("{filter}.low"), "delay line.in");
    assert_eq!((j.h.source("delay line", "in").as_deref(), j.error()), (Some("mixer"), None));
    j.whole();
    j.h.shot("effect-1-round");
    // The same with nothing added is explained.
    let q = j.h.head("one sample");
    j.h.view.click(q);
    j.key("backspace").whole();
    if j.h.source("mixer", "in 2").is_none() {
        j.wire_plainly(&format!("{filter}.low"), "mixer.in 2");
    }
    assert!(j.error().is_some(), "a delay line alone doesn't close a loop");
    j.whole();
    j.h.shot("effect-1-loop");
    j.click("Insert one-sample delay");
    assert_eq!(j.error(), None);
    // Far too much of it.
    let id = j.h.id("mixer");
    let k = j.h.patch().node(id).map(|n| match &n.kind {
        NodeKind::Sub(s) => s.inputs.iter().position(|i| i == "level 2").unwrap(),
        _ => panic!("no block"),
    });
    let (device, port) = (j.h.device, Port { node: id, port: k.unwrap() });
    j.h.shell.desk.rewire("Set value", device, &[], |p| edits::set_input(p, port, 6.0));
    j.h.shell.desk.toggle_play();
    j.h.wait(6000);
    let t = j.h.shell.desk.studio.device(device).unwrap().trouble();
    assert!(t.hot > 0.0 || t.lost, "{t:?}");
    j.h.shot("effect-2-too-loud");
    j.click("Tame the loop");
    j.h.wait(3000);
    j.whole();
    j.h.shot("effect-3-tamed");
    assert_eq!(j.h.shell.desk.studio.device(device).unwrap().trouble(), Default::default());
}

/// A piece of wiring becomes a part of its own, for this device and others.
#[test]
fn a_part_of_ones_own() {
    let dir = std::env::temp_dir().join(format!("innards-own-parts-{}", std::process::id()));
    let mut j = Job::new(false);
    j.h.shell.desk.library = crate::library::Library::at(&dir);
    j.click("Start with a simple voice");
    // The amplifier's envelope in a box.
    let q = j.h.head("envelope");
    j.h.view.click(q);
    j.key("cmd+g");
    let id = j.h.state().one().unwrap();
    j.key("f2").words("wobble");
    let name = |j: &Job, id| j.h.patch().node(id).map(|n| (n.label.clone(), match &n.kind { NodeKind::Sub(s) => s.name.clone(), _ => String::new() })).unwrap();
    assert_eq!(name(&j, id), ("wobble".into(), "wobble".into()));
    // Kept for other devices.
    let q = j.h.head("wobble");
    j.h.view.right_click(q);
    j.h.wait(300);
    j.click("Keep as my own part");
    assert_eq!(j.h.shell.desk.library.parts().len(), 1);
    // A copy; one is changed, then both are.
    j.h.view.click(q);
    j.key("cmd+d").key("escape");
    j.whole();
    let q = j.h.head("wobble");
    j.h.view.double_click(q);
    j.h.wait(1200);
    j.h.path = vec![id];
    j.add("noise");
    j.whole();
    j.h.shot("own-1-inside");
    assert_eq!(edits::unlike(&j.h.raw(), &j.h.path, j.h.patch()), 1);
    j.click("Change the other copy too");
    assert_eq!(edits::unlike(&j.h.raw(), &j.h.path, j.h.patch()), 0);
    // In another device it is among the parts.
    j.key("a");
    j.h.view.type_text("wobble");
    j.h.wait(200);
    assert_eq!(j.h.shell.views.patch.finder.first(), Some("wobble"));
    j.h.shot("own-2-found");
    let _ = std::fs::remove_dir_all(dir);
}

/// Parts carry their knobs, and the settings of those, into other devices.
#[test]
fn copied_parts_bring_their_knobs() {
    let mut j = Job { h: Hands::new(false), hands: 0 };
    let from = j.h.device;
    let knob = j.h.patch().nodes.iter().find_map(|n| match &n.kind {
        NodeKind::Prim(Prim::Param(s)) if s.name == "resonance" => Some(s.clone()),
        _ => None,
    });
    let set = knob.expect("a knob called resonance").max * 0.9;
    j.h.shell.desk.turn(from, "resonance", set);
    j.h.shell.desk.seal();
    j.key("cmd+a").key("cmd+c");
    let mut other = j.h.shell.desk.p.clone();
    let effect = other.add_insert(other.tracks[0].id, &innards_devices::blocks::empty_effect());
    j.h.shell.desk.edit("Add", |p| *p = other);
    j.h.shell.desk.go([Place::Patch { device: effect, path: vec![] }]);
    j.h.wait(900);
    j.h.device = effect;
    j.key("cmd+v");
    let d = j.h.shell.desk.p.device(effect).unwrap().1.clone();
    assert_eq!(d.params.get("resonance"), Some(&set));
    assert!(d.patch.meta.sections.iter().any(|s| s.params.iter().any(|p| p == "resonance")), "on the front");
}

/// A knob that the song moves shows where it is, not where it was set.
#[test]
fn a_knob_moved_by_the_song_shows_it() {
    let mut j = Job { h: Hands::new(false), hands: 0 };
    let device = j.h.device;
    let s = j.h.shell.desk.p.device(device).unwrap().1.param_specs().into_iter().find(|s| s.name == "resonance").unwrap();
    let target = innards_song::Target::Param { device, name: s.name.clone() };
    j.h.shell.desk.edit("Draw", |p| {
        let t = p.device(device).unwrap().0.id;
        let l = p.track_mut(t).unwrap().lane_mut(target);
        for (tick, v) in [(0, s.min), (960, s.max)] {
            l.points.push(innards_song::Point { tick, value: v, bend: 0.0, hold: false });
        }
    });
    let here = |j: &Job| Here { device, path: &[], level: level_key(&[]), hue: theme::hue(0.0), root: j.h.raw() }.knob(&j.h.shell.desk, "resonance", 0.0);
    j.h.wait(100);
    assert!((here(&j) - s.min).abs() < 0.02);
    j.h.shell.desk.locate(960);
    j.h.wait(100);
    assert!((here(&j) - s.max).abs() < 0.02, "{} of {}", here(&j), s.max);
}

/// Voices into one output, nothing connected, and far too loud: each is
/// explained and repaired by one click.
#[test]
fn mistakes_are_explained_and_mended() {
    let mut j = Job::new(false);
    j.add("oscillator");
    // Nothing arrives anywhere yet.
    j.h.shot("mistake-1-unheard");
    j.click("Connect it");
    assert_eq!((j.error(), j.h.source("out:left", "left").as_deref()), (None, Some("sum voices")));
    // Plainly, voice after voice into one output.
    j.key("cmd+z").whole();
    j.wire_plainly("oscillator.out", "out:left.left");
    assert!(j.error().is_some_and(|e| e.contains("polyphonic")), "{:?}", j.error());
    j.h.shot("mistake-2-many-voices");
    j.click("Sum voices");
    assert_eq!(j.error(), None);
    // Forty times too loud.
    let mut j = Job::new(true);
    j.put("in:left.left", "out:left.left", "multiply");
    let by = j.h.source("out:left", "left").unwrap();
    let (device, port) = (j.h.device, Port { node: j.h.id(&by), port: 1 });
    j.h.shell.desk.rewire("Set value", device, &[], |p| edits::set_input(p, port, 4000.0));
    j.h.shell.desk.toggle_play();
    j.h.wait(4000);
    let before = j.h.shell.desk.studio.device(device).unwrap().trouble();
    assert!(before.hot > 8.0, "{before:?}");
    j.h.shot("mistake-3-too-loud");
    j.click("Turn it down");
    j.h.wait(3000);
    let after = j.h.shell.desk.studio.device(device).unwrap().trouble();
    assert_eq!(after.hot, 0.0, "{before:?}");
}

/// The sound of another track, wired into an effect of one's own.
#[test]
fn another_track_comes_into_the_wiring() {
    let mut j = Job::new(true);
    let q = j.h.free_spot();
    j.h.view.right_click(q);
    j.h.wait(300);
    j.click("Listen to another track");
    j.whole();
    j.h.shot("side-1-inputs");
    assert_eq!(j.h.patch().inputs, ["left", "right", "side l", "side r"]);
    j.put("in:left.left", "out:left.left", "amplifier");
    j.whole();
    j.wire("in:side l.side l", "amplifier.by");
    assert_eq!(j.error(), None);
    let (device, own) = (j.h.device, j.h.shell.desk.p.device(j.h.device).unwrap().0.id);
    let other = j.h.shell.desk.p.tracks.iter().find(|t| t.id != own && !t.clips.is_empty()).map(|t| (t.id, t.name.clone())).unwrap();
    j.h.shell.desk.go([Place::Track(own)]);
    j.h.wait(1200);
    j.click("Side chain");
    j.h.shot("side-2-choice");
    j.click(&other.1);
    assert_eq!(j.h.shell.desk.p.device(device).unwrap().1.sidechain, Some(other.0));
}

/// The hard way: a wah inside the voice, opened by the key, part by part.
/// The count shows what “Move into the voice” is worth.
#[test]
fn a_wah_goes_into_the_voice_by_hand() {
    // Its wiring was opened from the rack.
    let mut j = Job { h: Hands::new(false), hands: 1 };
    let dive = |j: &mut Job, label: &str| {
        let (id, q) = (j.h.id(label), j.h.head(label));
        j.h.view.double_click(q);
        j.hands += 1;
        j.h.wait(1200);
        j.h.path.push(id);
        j.whole();
    };
    let rise = |j: &mut Job| {
        j.key("escape").key("cmd+up");
        j.h.path.pop();
        j.h.wait(900);
        j.whole();
    };
    let door = |j: &mut Job| {
        let q = j.h.free_spot();
        j.h.view.right_click(q);
        j.hands += 1;
        j.h.wait(300);
        j.click("Add an input").key("f2").words("opened by").whole();
    };
    j.whole();
    let voice = j.h.source("voice.sum#18", "in").unwrap();
    j.put(&format!("{voice}.out"), "voice.sum#18.in", "wah").whole();
    j.h.shot("hand-1");
    // Its pedal is two floors down.
    dive(&mut j, "wah");
    dive(&mut j, "foot");
    door(&mut j);
    // How far the envelope moves the pedal, on the pedal's own cable.
    let on = {
        let (l, pedal) = (j.h.state(), j.h.id("pedal"));
        let w = l.scene.wires.iter().find(|w| w.edge.from.node == pedal).unwrap();
        l.canvas.transform(j.h.stage()).apply(l.cable(w).point(0.5))
    };
    j.h.view.double_click(on);
    j.hands += 1;
    j.h.wait(300);
    j.words("depth").tidy();
    j.wire("in:opened by.opened by", "depth.by").knob("depth.depth").tidy();
    j.h.shot("hand-2");
    rise(&mut j);
    door(&mut j);
    j.wire("in:opened by.opened by", "foot.opened by");
    rise(&mut j);
    j.tidy();
    j.wire("filter envelope.out", "wah.opened by");
    j.h.shot("hand-3");
    assert_eq!(j.error(), None);
    assert_eq!(j.h.source("wah", "opened by").as_deref(), Some("filter envelope"));
    assert!(level(&j.sound()[0]) > -40.0);
    println!("by hand: {} actions", j.hands);
}

/// The short way: two clicks in the rack or in the wiring, and two back.
#[test]
fn a_wah_goes_into_the_voice_and_comes_out() {
    let mut h = Hands::new(false);
    let t = h.shell.desk.p.tracks[0].id;
    h.shell.desk.edit("Add a wah", |p| p.add_insert(t, &innards_devices::patch("wah").unwrap()));
    // In the wiring of the synth.
    h.wait(400);
    let mut j = Job { h, hands: 0 };
    j.whole();
    let seen = j.h.state().scene.places();
    j.hands = 0;
    let before = j.h.raw();
    let q = j.h.free_spot();
    j.h.view.right_click(q);
    j.hands += 1;
    j.h.wait(300);
    j.h.shot("in-1-menu");
    j.click("Move Wah into the voice");
    assert_eq!(j.hands, 2);
    j.h.wait(900);
    j.h.shot("in-2-wiring");
    assert_eq!(j.error(), None);
    let wah = j.h.id("Wah");
    assert_eq!(j.h.source("Wah", "opened by").as_deref(), Some("filter envelope"));
    // Everything else stays where it was seen; nothing lies on anything.
    let now = j.h.state().scene.places();
    let moved = seen.iter().filter(|(id, at)| now.get(id).is_some_and(|n| (n[0] - at[0]).abs() + (n[1] - at[1]).abs() > 1.0)).count();
    assert!(moved <= 4, "{moved} parts moved, not just those behind it");
    let ids: Vec<NodeId> = j.h.patch().nodes.iter().map(|n| n.id).filter(|id| !seen.contains_key(id) && j.h.state().scene.get(*id).is_some()).collect();
    assert!(ids.iter().all(|id| j.h.covers_nothing(*id)));
    let inside = j.sound();
    assert!(level(&inside[0]) > -40.0);
    // Out of the voice again: one for all keys.
    let q = j.h.head("Wah");
    j.h.view.right_click(q);
    j.h.wait(300);
    j.h.shot("out-1-menu");
    j.click("Take out of the voice");
    j.h.wait(700);
    j.h.shot("out-2-wiring");
    assert_eq!(j.error(), None);
    let sum = j.h.source("Wah", "left").unwrap();
    assert!(sum.starts_with("voice.sum"), "{sum}");
    assert!(j.h.covers_nothing(wah));
    let outside = j.sound();
    assert!((level(&outside[0]) - level(&inside[0])).abs() < 6.0);
    assert_ne!(outside[0], inside[0]);
    // And in once more.
    let q = j.h.head("Wah");
    j.h.view.right_click(q);
    j.h.wait(300);
    j.click("Move into the voice");
    j.h.wait(300);
    assert_eq!(j.error(), None);
    assert!(j.h.source("Wah", "left").is_some_and(|s| !s.starts_with("voice.sum")));
    for _ in 0..3 {
        j.key("cmd+z");
    }
    assert!(same_wiring(&before, &j.h.raw()));
    assert_eq!(j.h.shell.desk.p.track(t).unwrap().inserts.len(), 2);
}
