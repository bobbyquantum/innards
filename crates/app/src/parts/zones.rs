//! Which recording a sampler plays on which key: finding it, and putting
//! another one there. The pads, the picture of the samples and the zone
//! editor all go through here.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use innards_dsp::{Config, Sample, Zone};
use innards_engine::{NodeId, NodeKind, Patch, Prim, patch_at, patch_at_mut};
use innards_song::Project;

use crate::desk::Desk;

/// A sampler somewhere inside a device.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Sampler {
    pub device: u64,
    pub path: Vec<NodeId>,
    pub node: NodeId,
}

/// Where in it a sound goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum At {
    /// What a key plays, with all its layers; a free key gets a zone.
    Pad(u8),
    /// Where nothing plays yet: a key, and how hard it is struck in percent.
    /// One recording for all keys makes room there.
    Gap(u8, u8),
    /// One zone, by its place in the list.
    Zone(usize),
    /// The only recording, or the first of several.
    Whole,
}

/// A sound for one place in a sampler.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Seat {
    pub sampler: Sampler,
    pub at: At,
}

/// A recording and what it is called in the pool.
pub type Sound = (String, Arc<Sample>);

fn config_in<'a>(p: &'a Patch, s: &Sampler) -> Option<&'a Config> {
    match &patch_at(p, &s.path)?.node(s.node)?.kind {
        NodeKind::Prim(Prim::Kernel(k)) => Some(&k.config),
        _ => None,
    }
}

pub fn is_sampler(kind: &NodeKind) -> bool {
    matches!(kind, NodeKind::Prim(Prim::Kernel(k)) if k.kind == "sampler")
}

impl Sampler {
    pub fn config<'a>(&self, p: &'a Project) -> Option<&'a Config> {
        config_in(&p.device(self.device)?.1.patch, self)
    }

    /// It has zones, unlike the slicer or the tape deck.
    pub fn has_zones(&self, p: &Project) -> bool {
        let patch = p.device(self.device).and_then(|d| patch_at(&d.1.patch, &self.path));
        let kind = patch.and_then(|p| p.node(self.node)).map(|n| &n.kind);
        kind.is_some_and(is_sampler)
    }

    pub fn change<R>(&self, p: &mut Project, f: impl FnOnce(&mut Config) -> R) -> Option<R> {
        let patch = patch_at_mut(&mut p.device_mut(self.device)?.patch, &self.path)?;
        match &mut patch.node_mut(self.node)?.kind {
            NodeKind::Prim(Prim::Kernel(k)) => Some(f(&mut k.config)),
            _ => None,
        }
    }

    /// The first one in a device, from the outside in.
    pub fn in_device(p: &Project, device: u64) -> Option<Self> {
        fn search(p: &Patch, path: &mut Vec<NodeId>) -> Option<NodeId> {
            let here = p.nodes.iter().find(|n| is_sampler(&n.kind)).map(|n| n.id);
            here.or_else(|| {
                p.nodes.iter().find_map(|n| {
                    let NodeKind::Sub(s) = &n.kind else { return None };
                    path.push(n.id);
                    let found = search(s, path);
                    if found.is_none() {
                        path.pop();
                    }
                    found
                })
            })
        }
        let mut path = Vec::new();
        let node = search(&p.device(device)?.1.patch, &mut path)?;
        Some(Self { device, path, node })
    }

    pub fn at(&self, at: At) -> Seat {
        Seat { sampler: self.clone(), at }
    }
}

/// The zones that sound on the pad of `key`: pads begin at the lowest key of
/// a zone.
fn layers(zones: &[Zone], key: u8) -> Vec<usize> {
    (0..zones.len()).filter(|i| zones[*i].lo == key).collect()
}

/// Key at which a recording sounds as it is. A drum does so on its only key,
/// whatever that is; what is played across keys knows its own.
fn root_for(s: &Sample, lo: u8, hi: u8) -> f32 {
    if lo == hi { lo as f32 } else { s.root }
}

/// Another recording in an old zone: it keeps its keys, its strengths and
/// its place in the mix, but not what was cut to fit the old sound.
fn dress(old: &Zone, name: &str, s: &Sample) -> Zone {
    Zone {
        sample: name.into(),
        root: root_for(s, old.lo, old.hi),
        tune: 0.0,
        start: 0.0,
        end: 1.0,
        reverse: false,
        looped: s.loop_points.is_some() && !old.one_shot,
        ..old.clone()
    }
}

/// The strengths around `v` in which nothing plays on this key.
fn gap(zones: &[Zone], key: u8, v: f32) -> (f32, f32) {
    let here = || zones.iter().filter(|z| (z.lo..=z.hi).contains(&key));
    let below = here().map(|z| z.vel_hi).filter(|e| *e <= v).fold(0.0, f32::max);
    let above = here().map(|z| z.vel_lo).filter(|e| *e >= v).fold(1.0, f32::min);
    (if below > 0.0 { below + 0.001 } else { 0.0 }, if above < 1.0 { above - 0.001 } else { 1.0 })
}

/// One recording for the whole keyboard, written as a zone that can be edited.
pub fn spelled_out(c: &mut Config, root: f32, looped: bool) {
    if let Some(sample) = c.sample.take().filter(|_| c.zones.is_empty()) {
        c.zones.push(Zone { sample, root, looped, ..Default::default() });
    }
}

/// The same, but these keys are free for others.
fn make_room(p: &mut Project, s: &Sampler, from: u8, count: usize) {
    let whole = s.config(p).filter(|c| c.zones.is_empty()).and_then(|c| c.sample.clone());
    let Some(whole) = whole.filter(|_| s.has_zones(p)) else { return };
    let (root, looped) = p.samples.get(&whole).map_or((60.0, false), |s| (s.root, s.loop_points.is_some()));
    s.change(p, |c| {
        spelled_out(c, root, looped);
        let Some(all) = c.zones.pop() else { return };
        if let Some(hi) = from.checked_sub(1) {
            c.zones.push(Zone { hi, ..all.clone() });
        }
        let lo = from as usize + count;
        if lo <= 127 {
            c.zones.push(Zone { lo: lo as u8, ..all });
        }
    });
}

/// Let `c` play `s` at this place. Returns where it is now.
fn seat(c: &mut Config, at: At, kit: bool, name: &str, s: &Sample) -> At {
    match at {
        // A whole instrument from one recording has no pads.
        At::Whole | At::Pad(_) if c.zones.is_empty() && (at == At::Whole || c.sample.is_some()) => {
            c.sample = Some(name.into());
            At::Whole
        }
        At::Whole => {
            c.zones[0] = dress(&c.zones[0], name, s);
            At::Zone(0)
        }
        At::Gap(key, v) => {
            let (vel_lo, vel_hi) = gap(&c.zones, key, v as f32 / 100.0);
            let z = Zone { sample: name.into(), lo: key, hi: key, root: key as f32, vel_lo, vel_hi, one_shot: kit, ..Default::default() };
            c.zones.push(z);
            At::Zone(c.zones.len() - 1)
        }
        At::Zone(i) => {
            if let Some(z) = c.zones.get_mut(i) {
                *z = dress(z, name, s);
            }
            at
        }
        At::Pad(key) => {
            let old = layers(&c.zones, key);
            let all: Vec<&Zone> = old.iter().map(|i| &c.zones[*i]).collect();
            let new = match super::drums::loudest(&all) {
                Some(z) => Zone { vel_lo: 0.0, vel_hi: 1.0, round_robin: 0, ..dress(z, name, s) },
                None => Zone { sample: name.into(), lo: key, hi: key, root: key as f32, one_shot: kit, ..Default::default() },
            };
            match old.split_first() {
                Some((first, rest)) => {
                    c.zones[*first] = new;
                    rest.iter().rev().for_each(|i| _ = c.zones.remove(*i));
                }
                None => c.zones.push(new),
            }
            at
        }
    }
}

/// Put a recording in its place, within a step that has begun.
pub fn place(p: &mut Project, to: &Seat, (name, s): &Sound) -> Option<At> {
    let kit = is_kit(p, to.sampler.device);
    if let At::Gap(key, _) = to.at {
        make_room(p, &to.sampler, key, 1);
    }
    if p.samples.get(name).is_none() {
        p.samples.insert(name.clone(), s.clone());
    }
    let zoned = to.sampler.has_zones(p);
    to.sampler.change(p, |c| match zoned {
        true => seat(c, to.at, kit, name, s),
        // A slicer, grains or a tape: they play one recording, whatever else
        // is written there.
        false => {
            c.sample = Some(name.clone());
            At::Whole
        }
    })
}

pub fn is_kit(p: &Project, device: u64) -> bool {
    p.device(device).is_some_and(|d| d.1.patch.meta.category == "drums")
}

/// Put sounds there: the first one in its place, the others on the pads that
/// follow it. One undo step.
pub fn put(desk: &mut Desk, to: &Seat, sounds: &[Sound]) {
    let Some((first, rest)) = sounds.split_first() else { return };
    let what = if to.sampler.config(&desk.p).is_some_and(|c| taken(c, to.at)) { "Swap sound" } else { "Add sound" };
    desk.edit(what, |p| {
        if let At::Gap(key, _) = to.at {
            make_room(p, &to.sampler, key, sounds.len());
        }
        place(p, to, first);
        let (At::Pad(key) | At::Gap(key, _)) = to.at else { return };
        for (key, s) in (key.saturating_add(1)..=127).zip(rest) {
            place(p, &to.sampler.at(At::Pad(key)), s);
        }
    });
}

/// Something plays there already.
pub fn taken(c: &Config, at: At) -> bool {
    match at {
        At::Pad(key) => c.zones.iter().any(|z| z.lo == key),
        At::Gap(..) => false,
        _ => c.sample.is_some() || !c.zones.is_empty(),
    }
}

/// A sound of the song or the factory.
pub fn known(desk: &Desk, name: &str) -> Option<Sound> {
    let s = desk.p.samples.get(name).cloned().or_else(|| innards_content::factory::get(name))?;
    Some((name.to_string(), s))
}

/// Whether a file that is dropped here is meant as a sound. Packs, MIDI files
/// and songs are taken in elsewhere, wherever they are dropped.
pub fn may_be_sound(f: &Path) -> bool {
    !innards_song::pack::is_pack(f) && !crate::desk::midi_file::is_midi(f) && !innards_song::file::is_song(f)
}

/// Files dropped on a place in a sampler. What can't be read is complained
/// about, and the rest goes there.
pub fn put_files(desk: &mut Desk, to: &Seat, files: &[PathBuf]) {
    let one = !matches!(to.at, At::Pad(_) | At::Gap(..));
    let mut sounds: Vec<Sound> = Vec::new();
    for f in files.iter().take(if one { 1 } else { files.len() }) {
        let taken: Vec<&str> = sounds.iter().map(|s| s.0.as_str()).collect();
        sounds.extend(desk.read_sound(f, &taken));
    }
    put(desk, to, &sounds);
}

#[cfg(test)]
mod tests {
    use innards_engine::Node;

    use super::*;

    fn sound(root: f32) -> Sample {
        Sample { root, ..Sample::mono("new", 48_000.0, vec![0.1; 100]) }
    }

    #[test]
    fn a_pad_takes_a_sound_with_all_its_layers() {
        let z = |lo: u8, vel: (f32, f32)| Zone {
            sample: format!("old {lo}"),
            lo,
            hi: lo,
            root: 50.0,
            vel_lo: vel.0,
            vel_hi: vel.1,
            gain_db: -3.0,
            tune: 5.0,
            start: 0.5,
            reverse: true,
            choke: 2,
            one_shot: true,
            ..Default::default()
        };
        let mut c = Config { zones: vec![z(36, (0.0, 0.5)), z(38, (0.0, 1.0)), z(36, (0.5, 1.0))], ..Default::default() };
        assert_eq!(seat(&mut c, At::Pad(36), true, "new", &sound(60.0)), At::Pad(36));
        assert_eq!(c.zones.len(), 2);
        let n = &c.zones[0];
        assert_eq!((n.sample.as_str(), n.lo, n.hi, n.root, n.tune, n.start, n.reverse), ("new", 36, 36, 36.0, 0.0, 0.0, false));
        assert_eq!((n.vel_lo, n.vel_hi, n.gain_db, n.choke, n.one_shot), (0.0, 1.0, -3.0, 2, true));
        assert_eq!(c.zones[1], z(38, (0.0, 1.0)));
        // A free pad.
        seat(&mut c, At::Pad(40), true, "new", &sound(60.0));
        assert_eq!((c.zones[2].lo, c.zones[2].hi, c.zones[2].one_shot), (40, 40, true));
        // Between a soft and a hard one.
        let mut layers = Config { zones: vec![z(36, (0.0, 0.3)), z(36, (0.8, 1.0))], ..Default::default() };
        assert_eq!(seat(&mut layers, At::Gap(36, 50), true, "new", &sound(60.0)), At::Zone(2));
        assert_eq!((layers.zones[2].vel_lo, layers.zones[2].vel_hi), (0.301, 0.799));
        // One layer of several stays one.
        c.zones.push(z(38, (0.5, 1.0)));
        seat(&mut c, At::Zone(3), true, "new", &sound(60.0));
        assert_eq!((c.zones[3].sample.as_str(), c.zones[3].vel_lo, c.zones[1].sample.as_str()), ("new", 0.5, "old 38"));
    }

    /// A song with this chip in it, set up like this.
    fn chip(kind: &str, config: Config) -> (Project, Sampler) {
        let node = NodeId(1);
        let spec = innards_dsp::KernelSpec { kind: kind.into(), config };
        let nodes = vec![Node { id: node, label: String::new(), kind: NodeKind::Prim(Prim::Kernel(spec)), pos: None, off: false }];
        let mut p = Project::default();
        let track = p.add_track("One", innards_song::TrackKind::Instrument, 0.0);
        let device = p.set_instrument(track, &Arc::new(Patch { nodes, ..Default::default() }));
        p.samples.insert("piano", Arc::new(sound(48.0)));
        (p, Sampler { device, path: Vec::new(), node })
    }

    #[test]
    fn one_recording_for_all_keys_makes_room_for_others() {
        let whole = Config { sample: Some("piano".into()), ..Default::default() };
        let clap = ("clap".to_string(), Arc::new(sound(60.0)));
        let of = |p: &Project, s: &Sampler| -> Vec<(String, u8, u8, f32)> {
            let c = s.config(p).expect("a sampler");
            assert_eq!(c.sample, None);
            c.zones.iter().map(|z| (z.sample.clone(), z.lo, z.hi, z.root)).collect()
        };
        let (mut p, s) = chip("sampler", whole.clone());
        assert_eq!(place(&mut p, &s.at(At::Gap(60, 50)), &clap), Some(At::Zone(2)));
        let zone = |n: &str, lo, hi, root| (n.to_string(), lo, hi, root);
        assert_eq!(of(&p, &s), [zone("piano", 0, 59, 48.0), zone("piano", 61, 127, 48.0), zone("clap", 60, 60, 60.0)]);
        // At the end of the keyboard, and several at once.
        let (mut p, s) = chip("sampler", whole.clone());
        place(&mut p, &s.at(At::Gap(0, 50)), &clap);
        assert_eq!(of(&p, &s), [zone("piano", 1, 127, 48.0), zone("clap", 0, 0, 0.0)]);
        let (p, s) = chip("sampler", whole);
        let mut desk = Desk::offline();
        desk.open(p, None);
        put(&mut desk, &s.at(At::Gap(126, 50)), &[clap.clone(), clap.clone(), clap]);
        assert_eq!(of(&desk.p, &s), [zone("piano", 0, 125, 48.0), zone("clap", 126, 126, 126.0), zone("clap", 127, 127, 127.0)]);
        desk.undo();
        assert_eq!(s.config(&desk.p).and_then(|c| c.sample.as_deref()), Some("piano"));
    }

    #[test]
    fn a_slicer_takes_another_loop() {
        let c = Config { sample: Some("old".into()), zones: vec![Zone::default()], ..Default::default() };
        let new = ("new".to_string(), Arc::new(sound(60.0)));
        for at in [At::Whole, At::Zone(0)] {
            let (mut p, s) = chip("slicer", c.clone());
            place(&mut p, &s.at(at), &new);
            let now = s.config(&p).expect("a slicer");
            assert_eq!((now.sample.as_deref(), &now.zones), (Some("new"), &c.zones));
        }
    }

    #[test]
    fn an_instrument_from_one_recording_takes_another() {
        let mut c = Config { sample: Some("old".into()), ..Default::default() };
        assert_eq!(seat(&mut c, At::Pad(40), false, "new", &sound(45.0)), At::Whole);
        assert_eq!((c.sample.as_deref(), c.zones.len()), (Some("new"), 0));
        let wide = Zone { lo: 40, hi: 60, root: 50.0, ..Default::default() };
        let mut c = Config { zones: vec![wide], ..Default::default() };
        assert_eq!(seat(&mut c, At::Whole, false, "new", &sound(45.0)), At::Zone(0));
        assert_eq!((c.zones[0].root, c.zones[0].lo, c.zones[0].hi), (45.0, 40, 60));
    }
}
