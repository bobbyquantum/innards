//! The audio callback may never touch the heap, whatever is done to the song
//! meanwhile.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use innards_content::songs::SONGS;
use innards_engine::{Event, VoiceMode};
use innards_song::*;

thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        COUNT.with(|c| c.set(c.get() + 1));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        COUNT.with(|c| c.set(c.get() + 1));
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// The song on stage: what the interface would do between two callbacks, and
/// callbacks that count.
struct Stage {
    p: Project,
    s: Studio,
    a: AudioSide,
}

impl Stage {
    fn callbacks(&mut self, what: &str, n: usize) {
        let (mut l, mut r) = ([0.0f32; 700], [0.0f32; 700]);
        for i in 0..n {
            // Sound cards change their minds about the length.
            let len = [512, 700, 64, 1, 333][i % 5];
            let before = COUNT.with(Cell::get);
            self.a.process(&mut l[..len], &mut r[..len]);
            let used = COUNT.with(Cell::get) - before;
            assert_eq!(used, 0, "{}: {what} used the heap in the audio callback", self.p.name);
            assert!(l[..len].iter().chain(&r[..len]).all(|x| x.is_finite()));
        }
    }

    fn edit(&mut self, what: &str, f: impl FnOnce(&mut Project)) {
        f(&mut self.p);
        self.s.sync(&self.p);
        self.callbacks(what, 12);
    }
}

#[test]
fn songs_play_and_change_without_the_heap() {
    for song in SONGS {
        let p = (song.build)();
        // Without helpers everything happens on this thread, where we count.
        let (s, a) = Studio::new(44_100.0, 0);
        let mut x = Stage { p, s, a };
        x.s.sync(&x.p);
        x.callbacks("loading", 3);
        let middle = x.p.end() / 2;
        x.s.seek(middle);
        x.s.play();
        x.callbacks("playing", 60);

        let bar = x.p.bar();
        x.edit("a loop", |p| (p.loop_on, p.loop_range) = (true, (middle, middle + bar / 16)));
        x.callbacks("going round", 40);
        x.edit("a tiny loop", |p| p.loop_range = (middle, middle + 2));
        x.edit("no loop", |p| p.loop_on = false);
        x.s.seek(middle);
        x.callbacks("a jump", 10);

        let tracks: Vec<u64> = x.p.tracks.iter().filter(|t| t.instrument.is_some()).map(|t| t.id).collect();
        let first = tracks[0];
        x.s.set_live_target(first);
        x.s.record(true);
        x.s.metronome(true);
        let keys = x.s.live_sender();
        for k in 0..40 {
            keys.send(Event::on(30 + k, 0.7));
        }
        x.callbacks("playing live", 10);
        for k in 0..40 {
            keys.send(Event::off(30 + k));
        }
        x.callbacks("letting go", 4);

        x.edit("tempo", |p| p.tempo[0].bpm *= 1.1);
        for t in &tracks {
            x.edit("deleting clips", |p| p.track_mut(*t).unwrap().clips.clear());
        }
        x.edit("bypass", |p| {
            let ids: Vec<u64> = p.devices().map(|d| d.id).collect();
            ids.iter().for_each(|d| p.device_mut(*d).unwrap().bypass = true);
        });
        x.edit("bypass off", |p| {
            let ids: Vec<u64> = p.devices().map(|d| d.id).collect();
            ids.iter().for_each(|d| p.device_mut(*d).unwrap().bypass = false);
        });
        x.edit("polyphony", |p| p.track_mut(first).unwrap().instrument.as_mut().unwrap().voice = VoiceMode::poly(3));
        x.edit("rewiring", |p| {
            let d = p.track_mut(first).unwrap().instrument.as_mut().unwrap();
            let patch = Arc::make_mut(&mut d.patch);
            let e = patch.edges.pop();
            patch.edges.extend(e);
        });
        let synth = innards_devices::devices().find(|d| !d.is_effect()).and_then(|d| innards_devices::patch(d.id));
        x.edit("another instrument", |p| {
            p.set_instrument(first, &synth.unwrap());
        });
        x.edit("removing a track", |p| p.remove_track(first));
        let any = x.p.samples.iter().next().map(|s| s.1.clone());
        x.s.audition(any);
        x.callbacks("a preview", 5);
        x.s.audition(None);
        x.s.panic();
        x.s.stop();
        x.callbacks("stopping", 10);
    }
}
