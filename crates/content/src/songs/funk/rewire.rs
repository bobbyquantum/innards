//! Two stock instruments, opened up and wired differently.

use std::sync::Arc;

use innards_engine::{NodeId, NodeKind, ParamSpec, Patch, PatchBuilder, Port, Unit};
use innards_song::Device;

fn named(p: &Patch, label: &str) -> NodeId {
    p.nodes.iter().find(|n| n.label == label).unwrap_or_else(|| panic!("`{}` has no `{label}`", p.name)).id
}

fn inside<'a>(p: &'a mut Patch, label: &str) -> &'a mut Patch {
    let id = named(p, label);
    match p.node_mut(id).map(|n| &mut n.kind) {
        Some(NodeKind::Sub(p)) => Arc::make_mut(p),
        _ => panic!("`{label}` is not a patch"),
    }
}

fn plug(p: &mut Patch, from: NodeId, to: NodeId, input: usize) {
    p.connect(Port { node: from, port: 0 }, Port { node: to, port: input }).expect("both ends exist");
}

/// The stock `clavi` adds up all keys and sends them through one wah pedal.
/// Moving two cables puts the pedal *before* the sum, inside the voice: now
/// every key has a pedal of its own, pushed by its own string. A chord no
/// longer says "wah" with one mouth; each finger does.
pub fn wah_per_key(clavi: &mut Device) {
    let p = Arc::make_mut(&mut clavi.patch);
    let [key, sum, wah, preamp] = ["key", "all notes", "wah", "preamp"].map(|n| named(p, n));
    plug(p, key, wah, 0);
    plug(p, wah, sum, 0);
    plug(p, sum, preamp, 0);
    if let Some(n) = p.node_mut(wah) {
        n.label = "a wah for every key".into();
    }
    if let Some(s) = p.meta.sections.iter_mut().find(|s| s.title == "Wah") {
        s.source = Some("a wah for every key/pedal".into());
    }
    clavi.name = "clavi, a wah for every key".into();
}

/// Gives `strum` a left hand. Funk guitar is one arm that never stops and
/// fingers that let go of the frets: strokes softer than the threshold are
/// choked to a "chk", harder ones ring. One part plays both.
pub fn left_hand(guitar: &mut Device) {
    let hand = fingers();
    let p = Arc::make_mut(&mut guitar.patch);
    let voice = inside(p, "string");
    for string in ["first", "second"] {
        let p = inside(voice, string);
        let (knob, velocity) = (named(p, "palm mute"), named(p, "in:velocity"));
        let palm = p.edges.iter().find(|e| e.from.node == knob).expect("the knob does something").to.node;
        let fingers = p.add_node("left hand".into(), NodeKind::Sub(hand.clone()), [0.0; 2]);
        if let Some(n) = p.node_mut(fingers) {
            n.pos = None;
        }
        for e in p.edges.iter_mut().filter(|e| e.from.node == palm) {
            e.from = Port { node: fingers, port: 0 };
        }
        plug(p, palm, fingers, 0);
        plug(p, velocity, fingers, 1);
    }
    if let Some(s) = p.meta.sections.iter_mut().find(|s| s.title == "Strings") {
        s.params.extend(["loose fingers".into(), "lets go below".into()]);
    }
    guitar.name = "strum with a left hand".into();
}

fn fingers() -> Arc<Patch> {
    let mut b = PatchBuilder::new("left hand");
    let (palm, velocity) = (b.input("palm"), b.input("velocity"));
    let amount = b.knob(
        ParamSpec::new("loose fingers", 0.95, 0.0, 1.0).unit(Unit::Percent).doc("How dead the strings are on soft strokes, when the left hand lets go of the frets."),
    );
    let below = b.knob(ParamSpec::new("lets go below", 0.45, 0.0, 1.0).unit(Unit::Percent).doc("Strokes softer than this are muted."));
    let missing = b.sub(below, velocity);
    let steep = b.scale(missing, 20.0);
    let (none, all) = (b.konst(0.0), b.konst(1.0));
    let loose = b.clamp(steep, none, all);
    let loose = b.label(loose, "off the frets");
    let mute = b.mul(loose, amount);
    let y = b.max(palm, mute);
    b.output("palm", y);
    b.build()
}

#[cfg(test)]
mod tests {
    use innards_song::{Note, RenderOptions, render};

    use super::*;
    use crate::Composer;

    /// One bar of `notes`, mono.
    fn play(device: &str, preset: &str, rewire: Option<fn(&mut Device)>, notes: Vec<Note>) -> Vec<f32> {
        let mut s = Composer::new("test", 120.0, "E", "dorian");
        let t = s.synth("it", device, preset, 0.0);
        let d = s.instrument(t);
        if let Some(f) = rewire {
            f(s.p.device_mut(d).expect("just made"));
        }
        s.clip(t, 0.0, 1.0, "", 1.0, notes);
        let r = render(&s.finish(), &RenderOptions::default(), |_| true);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        r.left.iter().zip(&r.right).map(|(a, b)| a + b).collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn soft_strokes_are_dead_and_hard_ones_ring() {
        let ring = |rewire, vel| {
            let x = play("strum", "clean single coil", rewire, vec![Note::new(0.0, 1.0, 64, vel)]);
            rms(&x[12_000..16_000]) / rms(&x[..4_000])
        };
        let (stock, soft, hard) = (ring(None, 0.3), ring(Some(left_hand), 0.3), ring(Some(left_hand), 0.8));
        println!("ring: stock soft {stock:.3}, soft {soft:.3}, hard {hard:.3}");
        assert!(soft < 0.15 * stock && hard > 5.0 * soft);
    }

    /// A low key struck hard must not open the wah of a soft one beside it.
    #[test]
    fn keys_wah_alone() {
        let wah = |rewire| {
            let one = |notes| play("clavi", "talking pedal", rewire, notes);
            let (a, b) = (Note::new(0.0, 1.0, 40, 1.0), Note::new(0.0, 1.0, 67, 0.4));
            let (x, y, both) = (one(vec![a.clone()]), one(vec![b.clone()]), one(vec![a, b]));
            // How far the chord is from the sum of its notes.
            let rest: Vec<f32> = both.iter().zip(x.iter().zip(&y)).map(|(z, (x, y))| z - x - y).collect();
            rms(&rest[2_000..20_000]) / rms(&both[2_000..20_000])
        };
        let (stock, own) = (wah(None), wah(Some(wah_per_key)));
        println!("a chord differs from its notes by {stock:.3}, with a wah per key {own:.3}");
        assert!(own < 0.7 * stock);
    }
}
