//! Two rewired instruments: players who follow a conductor, and kettledrums
//! made from the bare membrane kernel.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Edge, Node, NodeId, NodeKind, ParamSpec, Patch, PatchBuilder, Port, Prim, Section, Unit, View, VoiceMode};

use crate::compose::Composer;

pub const HAND: &str = "conductor";

/// Where the conductor's hand rests: no louder, no softer.
const AT_REST: f32 = 0.3;

/// An arrangement can't move a mod wheel, but it can move knobs. So every
/// place in the patch that listens to the wheel gets a knob to listen to. A
/// slurred line keeps the velocity of its first note, so the same knob also
/// moves the level: by `reach` decibels from the lowest to the highest point.
pub fn conducted(patch: &Arc<Patch>, reach: f32) -> Arc<Patch> {
    let mut p = follow(patch);
    let root = Arc::make_mut(&mut p);
    if reach > 0.0 {
        insert_before_output(root, "closer or further", hand_on_the_level(reach));
    }
    root.meta.sections.push(Section {
        title: "Conductor".into(),
        view: View::Knobs,
        params: vec![HAND.into()],
        source: None,
    });
    p
}

fn hand() -> ParamSpec {
    ParamSpec::new(HAND, AT_REST, 0.0, 1.0)
        .unit(Unit::Percent)
        .doc("The hand that makes everybody swell and sink together. It sits where the mod wheel was wired.")
}

fn hand_on_the_level(reach: f32) -> Arc<Patch> {
    let mut b = PatchBuilder::new("closer or further");
    let x = [b.input("left"), b.input("right")];
    let k = b.knob(hand());
    let up = b.offset(k, -AT_REST);
    let octaves = b.scale(up, reach * std::f32::consts::LOG2_10 / 20.0);
    let gain = b.exp2(octaves);
    for (side, x) in ["left", "right"].into_iter().zip(x) {
        let y = b.mul(x, gain);
        b.output(side, y);
    }
    b.build()
}

/// Splice a stereo patch in front of both outputs.
fn insert_before_output(p: &mut Patch, label: &str, sub: Arc<Patch>) {
    let id = p.fresh_id();
    let outs: Vec<(NodeId, usize)> = p.nodes.iter().filter_map(|n| match n.kind {
        NodeKind::Output(k) => Some((n.id, k)),
        _ => None,
    }).collect();
    p.nodes.push(Node { id, label: label.into(), kind: NodeKind::Sub(sub), pos: None, off: false });
    for (out, k) in outs {
        let to = Port { node: out, port: 0 };
        if let Some(e) = p.disconnect(to) {
            p.edges.push(Edge { from: e.from, to: Port { node: id, port: k } });
            p.edges.push(Edge { from: Port { node: id, port: k }, to });
        }
    }
}

fn follow(patch: &Arc<Patch>) -> Arc<Patch> {
    let mut p = (**patch).clone();
    for n in &mut p.nodes {
        match &mut n.kind {
            NodeKind::Prim(k @ Prim::ModWheel) => {
                *k = Prim::Param(hand());
                n.label = HAND.into();
            }
            NodeKind::Sub(s) => *s = follow(s),
            _ => {}
        }
    }
    Arc::new(p)
}

/// Kettledrums. Air in the kettle pulls the skin's overtones towards
/// 2 : 3 : 4 : 5, so the ear hears a note although the lowest mode, an octave
/// below it, is only a thud. The kernel does that when it is fully `loaded`.
pub fn kettledrums() -> Arc<Patch> {
    let mut b = PatchBuilder::new("kettledrums");
    b.meta("drums", "Four copper kettles with pedals: struck skin, felt sticks and the air inside.", 0.06);
    b.voice_mode(VoiceMode::poly(6));
    let pct = |name: &str, at: f32, doc: &str| ParamSpec::new(name, at, 0.0, 1.0).unit(Unit::Percent).doc(doc);

    let (note, trig, vel) = (b.voice_note(), b.voice_trigger(), b.voice_velocity());
    // The lowest mode lies an octave under the note.
    let below = b.offset(note, -69.0 - 12.0);
    let octaves = b.scale(below, 1.0 / 12.0);
    let ratio = b.exp2(octaves);
    let hz = b.scale(ratio, 440.0);
    let hz = b.label(hz, "pedal");

    let sticks = b.knob(pct("sticks", 0.3, "Soft felt to bare wood."));
    let harder = b.scale(vel, 0.22);
    let tip = b.add(sticks, harder);
    let place = b.knob(pct("place", 0.72, "Struck in the middle it thuds, near the rim it sings."));
    let decay = b.knob(ParamSpec::new("ring", 3.2, 0.3, 6.0).log().unit(Unit::Seconds).doc("How long the skin sings when nobody damps it."));
    let air = b.knob(pct("air", 1.0, "The air in the kettle tunes the overtones: without it, it is just a big tom."));
    let damp = b.knob(pct("damping", 0.45, "How much sooner the overtones die than the note."));
    let gate = b.voice_gate();
    let one = b.konst(1.0);
    let up = b.sub(one, gate);
    let hand = b.knob(pct("hand", 0.1, "Fingers on the skin after the note ends."));
    let mute = b.mul(up, hand);
    let (bend, bend_time, width) = (b.konst(0.35), b.konst(0.09), b.konst(0.35));
    let skin = b.kernel(
        "skin",
        "membrane",
        Config::default(),
        &[
            ("hz", hz),
            ("trig", trig),
            ("velocity", vel),
            ("position", place),
            ("hardness", tip),
            ("decay", decay),
            ("damping", damp),
            ("loaded", air),
            ("bend", bend),
            ("bend time", bend_time),
            ("mute", mute),
            ("width", width),
        ],
    );
    let mut all = Vec::new();
    for side in ["left", "right"] {
        let x = b.voice_sum(skin.out(side));
        all.push(b.label(x, &format!("all kettles {side}")));
    }
    let level = b.knob(ParamSpec::new("level", 0.0, -24.0, 12.0).unit(Unit::Db).doc("Overall loudness."));
    let octaves = b.scale(level, std::f32::consts::LOG2_10 / 20.0);
    let gain = b.exp2(octaves);
    let copper = b.konst(330.0);
    let (lift, narrow, floor) = (b.konst(2.5), b.konst(1.1), b.konst(35.0));
    let bowl = b.kernel(
        "copper",
        "eq8",
        Config::default(),
        &[("left", all[0]), ("right", all[1]), ("freq 1", copper), ("gain 1", lift), ("q 1", narrow), ("low cut", floor)],
    );
    for side in ["left", "right"] {
        let y = b.mul(bowl.out(side), gain);
        b.output(side, y);
    }
    b.section("Skin", View::Scope, &["place", "ring", "damping", "hand"], Some("skin"));
    b.section("Sticks and air", View::Knobs, &["sticks", "air", "level"], None);
    b.build()
}

impl Composer {
    /// Swap the patch of a track's instrument for a rewired one, knobs kept.
    pub(super) fn rewire(&mut self, track: u64, name: &str, how: impl Fn(&Arc<Patch>) -> Arc<Patch>) {
        let d = self.instrument(track);
        let d = self.p.device_mut(d).expect("just looked it up");
        d.patch = how(&d.patch);
        d.name = name.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_song::{RenderOptions, render};

    fn play(key: u8) -> Vec<f32> {
        let mut s = Composer::new("test", 60.0, "C", "major");
        let t = s.p.add_track("drums", innards_song::TrackKind::Instrument, 0.0);
        s.p.set_instrument(t, &kettledrums());
        s.clip(t, 0.0, 1.0, "one", 1.0, vec![innards_song::Note::new(0.0, 4.0, key, 0.8)]);
        let r = render(&s.finish(), &RenderOptions { range: Some((0, 3 * innards_song::PPQ)), tail: 0.0, helpers: 0, ..Default::default() }, |_| true);
        r.left
    }

    /// Strength of one frequency from 0.3 s on, when the thud is over.
    fn partial(x: &[f32], hz: f32) -> f32 {
        let (mut re, mut im) = (0.0f32, 0.0f32);
        let part = &x[14_400..110_400];
        for (i, v) in part.iter().enumerate() {
            let t = i as f32 / 48_000.0;
            let (s, c) = (std::f32::consts::TAU * hz * t).sin_cos();
            let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / part.len() as f32).cos();
            re += v * c * w;
            im += v * s * w;
        }
        re.hypot(im)
    }

    #[test]
    fn kettles_sound_the_written_note() {
        for key in [38u8, 45, 53] {
            let x = play(key);
            let hz = 440.0 * ((key as f32 - 69.0) / 12.0).exp2();
            let around: Vec<f32> = (-60..=60).map(|c| partial(&x, hz * (c as f32 / 1200.0).exp2())).collect();
            let best = (0..around.len()).max_by(|a, b| around[*a].total_cmp(&around[*b])).unwrap() as i32 - 60;
            assert!(best.abs() <= 12, "{key}: {best} cents off");
            // The fifth above belongs to a kettledrum, the octave below is a thud.
            assert!(partial(&x, hz * 1.5) > 0.05 * around[60], "{key} has no fifth");
        }
    }

    #[test]
    fn everybody_sees_the_conductor() {
        for id in ["ensemble.strings", "horns", "wind", "bowed"] {
            let level = |hand: f32| {
                let mut s = Composer::new("test", 60.0, "C", "major");
                let t = s.synth("x", id, "", 0.0);
                s.rewire(t, "x", |p| conducted(p, 10.0));
                s.tweak(t, &[(HAND, hand)]);
                s.clip(t, 0.0, 1.0, "one", 1.0, vec![innards_song::Note::new(0.0, 2.0, 60, 0.6)]);
                let r = render(&s.finish(), &RenderOptions { range: Some((0, 2 * innards_song::PPQ)), tail: 0.0, helpers: 0, ..Default::default() }, |_| true);
                assert!(r.errors.is_empty(), "{id}: {:?}", r.errors);
                innards_dsp::testkit::rms(&r.left[48_000..])
            };
            let up = 20.0 * (level(1.0) / level(0.0)).log10();
            assert!(up > 8.0, "{id}: only {up} dB");
        }
    }
}
