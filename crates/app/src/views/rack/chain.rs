//! Changing the order of devices: one undo step each.

use std::sync::Arc;

use innards_devices::Preset;
use innards_engine::Patch;
use innards_song::{Device, Project, Target, TrackKind};

use crate::desk::{Clipboard, Desk, name_after_sound};

/// Where a device goes: the instrument's place, or before the insert with
/// this index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot {
    Instrument,
    Insert(usize),
}

fn is_instrument(p: &Patch) -> bool {
    p.inputs.is_empty()
}

/// Where a patch may go on a track when dropped at insert `at`.
pub fn fitting(p: &Project, track: u64, patch: &Patch, at: usize) -> Option<Spot> {
    let t = p.track(track)?;
    match is_instrument(patch) {
        false => Some(Spot::Insert(at.min(t.inserts.len()))),
        true => (t.kind == TrackKind::Instrument).then_some(Spot::Instrument),
    }
}

fn put(p: &mut Project, track: u64, spot: Spot, d: Device) {
    if let Some(t) = p.track_mut(track) {
        match spot {
            Spot::Instrument => t.instrument = Some(d),
            Spot::Insert(i) => t.inserts.insert(i.min(t.inserts.len()), d),
        }
    }
}

/// Take a device out of its track, with its automation.
fn take(p: &mut Project, id: u64) -> Option<(Device, Vec<innards_song::Lane>)> {
    let track = p.device(id)?.0.id;
    let t = p.track_mut(track)?;
    let d = match t.instrument.take_if(|d| d.id == id) {
        Some(d) => d,
        None => t.inserts.remove(t.inserts.iter().position(|d| d.id == id)?),
    };
    let ours = |l: &innards_song::Lane| matches!(&l.target, Target::Param { device, .. } if *device == id);
    let (lanes, rest) = std::mem::take(&mut t.automation).into_iter().partition(ours);
    t.automation = rest;
    Some((d, lanes))
}

pub fn add(desk: &mut Desk, track: u64, at: usize, patch: &Arc<Patch>, preset: Option<&Preset>) -> Option<u64> {
    let spot = fitting(&desk.p, track, patch, at)?;
    let id = desk.edit(&format!("Add {}", patch.name), |p| {
        let mut d = p.make_device(patch);
        crate::parts::dress(&mut d, preset, p.key);
        let id = d.id;
        name_after_sound(p, track, |p| {
            if spot == Spot::Instrument
                && let Some(old) = p.track(track).and_then(|t| t.instrument.as_ref()).map(|d| d.id)
            {
                take(p, old);
            }
            put(p, track, spot, d);
            crate::parts::listen(p, id);
        });
        id
    });
    select(desk, track, Some(id));
    Some(id)
}

pub fn select(desk: &mut Desk, track: u64, device: Option<u64>) {
    desk.select_track(track);
    desk.sel.device = device;
}

/// Move (or copy) a device before insert `at` of a track.
pub fn carry(desk: &mut Desk, id: u64, track: u64, at: usize, copy: bool) {
    let Some((from, d)) = desk.p.device(id) else { return };
    let Some(spot) = fitting(&desk.p, track, &d.patch, at) else {
        return desk.complain("An instrument needs an instrument track.");
    };
    let was = from.inserts.iter().position(|x| x.id == id).filter(|_| from.id == track);
    let still = match (was, spot) {
        (Some(i), Spot::Insert(at)) => at == i || at == i + 1,
        (None, Spot::Instrument) => from.id == track,
        _ => false,
    };
    if still && !copy {
        return;
    }
    let name = if copy { "Copy device" } else { "Move device" };
    let new = desk.edit(name, |p| {
        if copy {
            let mut d = p.device(id)?.1.clone();
            d.id = p.fresh_id();
            let new = d.id;
            if spot == Spot::Instrument
                && let Some(old) = p.track(track)?.instrument.as_ref().map(|d| d.id)
            {
                take(p, old);
            }
            put(p, track, spot, d);
            return Some(new);
        }
        let (d, lanes) = take(p, id)?;
        // Its own place is gone from the count now.
        let spot = match (was, spot) {
            (Some(i), Spot::Insert(at)) if at > i => Spot::Insert(at - 1),
            _ => spot,
        };
        if spot == Spot::Instrument
            && let Some(old) = p.track(track)?.instrument.as_ref().map(|d| d.id)
        {
            take(p, old);
        }
        put(p, track, spot, d);
        p.track_mut(track)?.automation.extend(lanes);
        Some(id)
    });
    if let Some(id) = new {
        select(desk, track, Some(id));
    }
}

pub fn remove(desk: &mut Desk, id: u64) {
    let Some((t, d)) = desk.p.device(id) else { return };
    // The neighbour is selected, so that the next key press goes on there.
    let i = t.inserts.iter().position(|d| d.id == id);
    let next = i.and_then(|i| t.inserts.get(i + 1).or(i.checked_sub(1).and_then(|i| t.inserts.get(i)))).map(|d| d.id);
    desk.edit(&format!("Delete {}", d.name.clone()), |p| {
        take(p, id);
    });
    desk.sel.device = next;
}

pub fn duplicate(desk: &mut Desk, id: u64) {
    let Some((t, d)) = desk.p.device(id) else { return };
    let track = t.id;
    match t.inserts.iter().position(|x| x.id == id) {
        Some(i) => carry(desk, id, track, i + 1, true),
        None => {
            let name = d.name.clone();
            desk.notice(format!("A track has one instrument. Duplicate the track to layer {name}."));
        }
    }
}

pub fn copy(desk: &mut Desk, id: u64) {
    if let Some((_, d)) = desk.p.device(id) {
        let mut sounds = Vec::new();
        innards_song::pack::mentioned(&d.patch, &mut sounds);
        desk.clipboard = Clipboard::Device(Box::new(d.clone()));
        desk.pack_sounds(sounds);
    }
}

/// After the given device, or at the end.
pub fn paste(desk: &mut Desk, track: u64, after: Option<u64>) {
    let Clipboard::Device(d) = &desk.clipboard else { return };
    let mut d = (**d).clone();
    let Some(t) = desk.p.track(track) else { return };
    let at = match after {
        Some(id) => t.inserts.iter().position(|d| d.id == id).map_or(0, |i| i + 1),
        None => t.inserts.len(),
    };
    let Some(spot) = fitting(&desk.p, track, &d.patch, at) else {
        return desk.complain("An instrument needs an instrument track.");
    };
    if !desk.copied_here() {
        // It listened to a track of another song, and controllers moved it
        // there.
        d.sidechain = None;
        d.links.clear();
    }
    let here = desk.copied_here();
    let sounds = desk.luggage.clone();
    let id = desk.edit(&format!("Paste {}", d.name), |p| {
        innards_song::pack::rename(&mut d.patch, &sounds.unpack(p));
        d.id = p.fresh_id();
        let id = d.id;
        name_after_sound(p, track, |p| {
            if spot == Spot::Instrument
                && let Some(old) = p.track(track).and_then(|t| t.instrument.as_ref()).map(|d| d.id)
            {
                take(p, old);
            }
            put(p, track, spot, d);
            crate::parts::listen(p, id);
        });
        // Nobody here to listen to: then to what goes through it.
        if !here
            && let Some(d) = p.device_mut(id).filter(|d| d.sidechain.is_none())
            && let Some(on) = d.params.get_mut("sidechain")
        {
            *on = 0.0;
        }
        id
    });
    select(desk, track, Some(id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    #[test]
    fn devices_move_with_their_automation() {
        let mut desk = Desk::offline();
        desk.open(fixture::song(), None);
        let (a, b) = {
            let mut with = desk.p.tracks.iter().filter(|t| t.kind == TrackKind::Instrument && !t.inserts.is_empty());
            (with.next().expect("track").id, desk.p.tracks.iter().rev().find(|t| t.kind == TrackKind::Instrument).expect("other").id)
        };
        assert_ne!(a, b);
        let id = desk.p.track(a).expect("a").inserts[0].id;
        let target = Target::Param { device: id, name: "drive".into() };
        desk.edit("Automate", |p| {
            p.track_mut(a).expect("a").lane_mut(target.clone());
        });
        carry(&mut desk, id, b, 0, false);
        assert_eq!(desk.p.track(b).expect("b").inserts[0].id, id);
        assert!(desk.p.track(b).expect("b").lane(&target).is_some());
        assert!(desk.p.track(a).expect("a").lane(&target).is_none());
        desk.undo();
        assert_eq!(desk.p.track(a).expect("a").inserts[0].id, id);
        assert!(desk.p.track(a).expect("a").lane(&target).is_some());
    }

    #[test]
    fn a_device_from_another_song_has_its_sounds_and_listens_to_nobody_there() {
        let sample = |x: f32| Arc::new(innards_dsp::Sample::mono("knock", 48_000.0, vec![x; 100]));
        let mut desk = Desk::offline();
        desk.open(fixture::song(), None);
        let t = desk.p.tracks[0].id;
        let mut b = innards_engine::PatchBuilder::new("knocker");
        let config = innards_dsp::Config { sample: Some("knock".into()), ..Default::default() };
        let y = b.kernel("player", "sampler", config, &[]);
        let y = b.voice_sum(y.first());
        b.output("left", y);
        let knocker = b.build();
        let comp = desk.edit("Set up", |p| {
            p.samples.insert("knock", sample(0.5));
            p.set_instrument(t, &knocker);
            let comp = p.add_insert(t, &innards_devices::patch("comp").expect("a compressor"));
            let other = p.tracks[1].id;
            let d = p.device_mut(comp).expect("there");
            d.sidechain = Some(other);
            d.params.insert("sidechain".into(), 1.0);
            comp
        });
        // In the same song it goes on listening.
        copy(&mut desk, comp);
        paste(&mut desk, t, None);
        let last = |d: &Desk, t: u64| d.p.track(t).expect("track").inserts.last().expect("pasted").clone();
        assert_eq!(last(&desk, t).sidechain, Some(desk.p.tracks[1].id));
        let mut quiet = Project::new("Other", 100.0);
        quiet.samples.insert("knock", sample(0.1));
        let new = quiet.add_track("Keys", TrackKind::Instrument, 0.0);
        quiet.add_track("Bass", TrackKind::Instrument, 0.0);
        desk.open(quiet.clone(), None);
        paste(&mut desk, new, None);
        let d = last(&desk, new);
        assert_eq!((d.sidechain, d.params.get("sidechain")), (None, Some(&0.0)));
        // The sampler, copied there and pasted here. Its sound is Ann's.
        let anns = innards_engine::graph::Origin { work: "“Doors” by Ann".into(), alike: true, words: String::new() };
        desk.open(fixture::song(), None);
        desk.edit("Set up", |p| {
            p.samples.insert("knock", sample(0.5));
            p.whose.insert("knock".into(), vec![anns.clone()]);
            p.set_instrument(t, &knocker);
        });
        let id = desk.p.track(t).expect("track").instrument.as_ref().expect("knocker").id;
        copy(&mut desk, id);
        desk.open(quiet, None);
        paste(&mut desk, new, None);
        let mut names = Vec::new();
        let i = desk.p.track(new).expect("track").instrument.clone().expect("pasted");
        innards_song::pack::mentioned(&i.patch, &mut names);
        assert_eq!(names, ["knock 2"]);
        assert_eq!(desk.p.samples.get("knock 2").map(|s| s.left()[0]), Some(0.5));
        assert_eq!(desk.p.whose.iter().collect::<Vec<_>>(), [(&"knock 2".to_string(), &vec![anns])]);
        desk.undo();
        assert!(desk.p.samples.names() == ["knock"] && desk.p.whose.is_empty());
    }

    #[test]
    fn order_changes_as_asked() {
        let mut desk = Desk::offline();
        desk.open(fixture::song(), None);
        let t = desk.p.tracks[0].id;
        desk.edit("Clear", |p| p.track_mut(t).expect("track").inserts.clear());
        let clip = fixture::clipper();
        let ids: Vec<u64> = (0..3).filter_map(|i| add(&mut desk, t, i, &clip, None)).collect();
        let order = |d: &Desk| -> Vec<u64> { d.p.track(t).expect("track").inserts.iter().map(|d| d.id).collect() };
        carry(&mut desk, ids[0], t, 3, false);
        assert_eq!(order(&desk), [ids[1], ids[2], ids[0]]);
        carry(&mut desk, ids[0], t, 0, false);
        assert_eq!(order(&desk), ids);
        // Dropping it where it is changes nothing, not even the history.
        let steps = desk.p.clone();
        carry(&mut desk, ids[1], t, 2, false);
        assert!(Arc::ptr_eq(&steps.tracks[0], &desk.p.tracks[0]));
        carry(&mut desk, ids[1], t, 0, true);
        assert_eq!(order(&desk).len(), 4);
        remove(&mut desk, ids[1]);
        assert_eq!(desk.sel.device, Some(ids[2]));
    }
}
