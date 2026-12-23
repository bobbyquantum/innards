//! Sounds tried out one after the other in the same place: each must be
//! exactly what it is on a track of its own.

use innards_song::{Device, Project, Studio, TrackKind};

#[test]
fn any_number_of_devices_can_follow_each_other_in_one_place() {
    let mut p = Project::new("t", 120.0);
    let t = p.add_track("a", TrackKind::Instrument, 0.0);
    let all: Vec<_> = innards_devices::devices().collect();
    let first = innards_devices::patch(all[0].id).unwrap();
    let id = p.set_instrument(t, &first);
    let (mut s, mut a) = Studio::new(48_000.0, 0);
    for i in 0..200 {
        let def = &all[i * 7 % all.len()];
        p.track_mut(t).unwrap().instrument = Some(Device::new(id, innards_devices::patch(def.id).unwrap()));
        s.sync(&p);
        a.process(&mut [0.0; 512], &mut [0.0; 512]);
        assert_eq!(s.error(id), None, "{} after {i} others", def.id);
        let h = s.device(id).unwrap();
        for k in &h.info().params {
            assert_eq!(h.param(&k.spec.name), Some(k.spec.default), "{}: {} after {i} others", def.id, k.spec.name);
        }
    }
}
