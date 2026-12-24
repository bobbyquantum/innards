//! Hearing things before adding them. Samples are loaded and devices play a
//! short phrase on a thread of their own; what was asked for last wins.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use innards_content::compose::{Composer, grid, mel, voicing};
use innards_content::factory;
use innards_dsp::{Sample, SamplePool};
use innards_song::pack::Organ;
use innards_song::{RenderOptions, render};
use innards_ui::Ui;

use super::shelf::Thing;
use crate::desk::Desk;
use crate::packs::{self, Graft, Stamp};
use crate::parts::catalogue;

/// Columns of the picture of a sound.
const COLUMNS: usize = 240;
/// Sounds kept for the next click.
const KEEP: usize = 40;

pub struct Sound {
    pub sample: Arc<Sample>,
    /// Lowest and highest value per column.
    pub shape: Vec<(f32, f32)>,
}

impl Sound {
    fn new(sample: Arc<Sample>) -> Self {
        let n = sample.len().max(1);
        let x = &sample.channels[0];
        let column = |i: usize| {
            let part = &x[i * n / COLUMNS..((i + 1) * n / COLUMNS).min(x.len())];
            part.iter().fold((0.0_f32, 0.0_f32), |m, v| (m.0.min(*v), m.1.max(*v)))
        };
        let mut shape: Vec<_> = (0..COLUMNS).map(column).collect();
        let peak = shape.iter().fold(1e-4_f32, |m, s| m.max(-s.0).max(s.1));
        shape.iter_mut().for_each(|s| *s = (s.0 / peak, s.1 / peak));
        Self { sample, shape }
    }
}

type News = (Thing, Option<Stamp>, Option<Sound>);

/// The file a thing comes out of: another may take its place.
fn stamp(t: &Thing) -> Option<Stamp> {
    match t {
        Thing::Own { path, .. } | Thing::File(path) | Thing::Organ { pack: path, .. } | Thing::Packed { pack: path, .. } => packs::stamp(path),
        _ => None,
    }
}

#[derive(Default)]
pub struct Tryout {
    line: Option<(Sender<News>, Receiver<News>)>,
    /// With the stamp of the file as it was then.
    kept: HashMap<Thing, (Option<Stamp>, Sound)>,
    /// Asked for but not there yet, and whether to play it then.
    wanted: Option<(Thing, bool)>,
    /// Since when it has been playing.
    playing: Option<(Thing, f64)>,
}

impl Tryout {
    /// Get the sound of a thing, and play it unless `quiet`.
    pub fn ask(&mut self, ui: &Ui, desk: &Desk, thing: &Thing, quiet: bool) {
        if matches!(thing, Thing::Folder(_) | Thing::Demo(_) | Thing::Pack(_)) {
            return;
        }
        self.wanted = Some((thing.clone(), !quiet));
        let stamp = stamp(thing);
        if let Some(k) = self.kept.get(thing) {
            if k.0 == stamp {
                return;
            }
            self.kept.remove(thing);
        }
        let pool = match thing {
            Thing::Sample(name) => desk.p.samples.get(name).cloned(),
            _ => None,
        };
        let own = match thing {
            Thing::Own { name, path } => {
                let saved = crate::library::Saved { name: name.clone(), path: path.clone() };
                let alone = || {
                    let chain = vec![innards_song::Device::new(1, desk.library.load_device(&saved).ok()?)];
                    Some(Graft { organ: Organ { chain, ..Default::default() }, samples: SamplePool::default(), from: vec![] })
                };
                packs::own(&desk.library, &saved).or_else(alone)
            }
            Thing::Organ { pack, i } => packs::graft(&desk.library, pack, *i).ok(),
            _ => None,
        };
        let (tx, _) = self.line.get_or_insert_with(channel);
        let (tx, waker, thing) = (tx.clone(), ui.waker(), thing.clone());
        let needs = || match (&pool, &thing) {
            (None, Thing::Sample(name)) => crate::early::for_sound(name),
            _ => Vec::new(),
        };
        if let Thing::File(path) = &thing {
            innards_host::fs::want(path);
        }
        let needs = needs();
        innards_host::work::spawn_after(|| needs, move || {
            let make = || match &thing {
                Thing::Sample(name) => pool.or_else(|| factory::get(name)),
                Thing::File(path) => load(path),
                Thing::Device { id, preset } => phrase(Player::Stock(id, preset.unwrap_or(""))),
                Thing::Own { .. } | Thing::Organ { .. } => phrase(Player::Own(own?)),
                Thing::Packed { pack, name } => packs::sound(pack, name).ok(),
                Thing::Folder(_) | Thing::Demo(_) | Thing::Pack(_) => None,
            };
            let sample = std::panic::catch_unwind(std::panic::AssertUnwindSafe(make)).ok().flatten();
            let _ = tx.send((thing, stamp, sample.filter(|s| !s.is_empty()).map(Sound::new)));
            waker.wake();
        });
    }

    /// Call every frame.
    pub fn update(&mut self, ui: &Ui, desk: &mut Desk) {
        if let Some((_, rx)) = &self.line {
            for (thing, stamp, sound) in rx.try_iter() {
                let Some(s) = sound else {
                    if self.wanted.as_ref().is_some_and(|w| w.0 == thing) {
                        self.wanted = None;
                        if let Thing::File(p) = &thing {
                            desk.complain(format!("Can't read {}", p.display()));
                        }
                    }
                    continue;
                };
                if self.kept.len() >= KEEP {
                    self.kept.clear();
                }
                self.kept.insert(thing, (stamp, s));
            }
        }
        if let Some((thing, play)) = &self.wanted
            && let Some((_, s)) = self.kept.get(thing)
        {
            if *play {
                desk.studio.audition(Some(s.sample.clone()));
                self.playing = Some((thing.clone(), ui.time()));
            }
            self.wanted = None;
        }
    }

    pub fn sound(&self, thing: &Thing) -> Option<&Sound> {
        self.kept.get(thing).map(|k| &k.1)
    }

    pub fn is_loading(&self, thing: &Thing) -> bool {
        self.wanted.as_ref().is_some_and(|w| w.0 == *thing)
    }

    /// How far it has played, 0..1.
    pub fn progress(&self, thing: &Thing, now: f64) -> Option<f32> {
        let (t, since) = self.playing.as_ref()?;
        let seconds = self.sound(thing)?.sample.seconds();
        let done = (now - since) as f32 / seconds;
        (t == thing && done < 1.0).then_some(done)
    }

    pub fn stop(&mut self, desk: &Desk) {
        if self.playing.take().is_some() {
            desk.studio.audition(None);
        }
    }
}

fn load(path: &Path) -> Option<Arc<Sample>> {
    Sample::load_wav(path).ok().map(Arc::new)
}

enum Player {
    Stock(&'static str, &'static str),
    Own(Graft),
}

/// Let the track play this from now on, or through it.
fn graft(p: &mut innards_song::Project, track: u64, g: &Graft) {
    let mut devices = g.take_in(p).into_iter();
    if let Some(t) = p.track_mut(track) {
        if g.organ.is_instrument() {
            t.instrument = devices.next();
        }
        t.inserts.extend(devices);
    }
}

/// Two bars that suit the device; effects get something to work on.
fn phrase(player: Player) -> Option<Arc<Sample>> {
    let (effect, category) = match &player {
        Player::Stock(id, _) => catalogue::product(id).map(|p| (p.effect, p.category.clone()))?,
        Player::Own(g) => (!g.organ.is_instrument(), g.organ.chain.first()?.patch.meta.category.clone()),
    };
    let mut s = Composer::new("", 104.0, "A", "minor");
    let source = |ids: &[&str]| ids.iter().find_map(|id| catalogue::product(id)).map(|p| p.id);
    let track = match (&player, effect) {
        (Player::Stock(id, preset), false) => s.synth("", id, preset, 0.0),
        (Player::Own(g), false) => {
            let t = s.p.add_track("", innards_song::TrackKind::Instrument, 0.0);
            graft(&mut s.p, t, g);
            t
        }
        (_, true) => {
            let t = s.synth("", source(&["glass", "prism"])?, "", 0.0);
            match &player {
                Player::Stock(id, preset) => _ = s.fx(t, id, preset),
                Player::Own(g) => graft(&mut s.p, t, g),
            }
            t
        }
    };
    let notes = match category.as_str() {
        "drums" => {
            let mut n = grid("X.....x.x.......", 36, 0.25);
            n.extend(grid("....X.......X...", 38, 0.25));
            n.extend(grid("x-o-x-o-x-o-x-oo", 42, 0.25));
            n
        }
        "bass" => mel("a1:.75 .:.25 a1:.5 a2:.5 .:.5 g1:.5 a1:1 | e1:1.5 g1:.5"),
        "voice" | "singer" if !effect => mel("a3:1\"la\" c4:1\"la\" e4:2\"la\""),
        _ => {
            let mut n = voicing(&["Am9"], 60, 3.5);
            n.extend(mel("a4:.5 e5:.5 c5:.5 b4:1.5"));
            n
        }
    };
    s.clip(track, 0.0, 1.0, "", 1.0, notes);
    let end = s.p.bar();
    let p = s.finish();
    let o = RenderOptions { range: Some((0, end)), tail: 1.5, helpers: 0, ..Default::default() };
    let mut r = render(&p, &o, |_| true);
    let peak = r.left.iter().chain(&r.right).fold(0.0_f32, |m, x| m.max(x.abs()));
    if peak > 0.7 {
        let k = 0.7 / peak;
        r.left.iter_mut().chain(&mut r.right).for_each(|x| *x *= k);
    }
    (peak > 1e-4).then(|| Arc::new(Sample::stereo("tryout", r.sample_rate, r.left, r.right)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_can_be_heard() {
        for (id, preset) in [("haze", ""), ("subline", ""), ("hall", "")] {
            let s = phrase(Player::Stock(id, preset)).expect(id);
            assert!((1.5..6.0).contains(&s.seconds()), "{id}: {}", s.seconds());
            assert!(Sound::new(s).shape.iter().filter(|c| c.1 - c.0 > 0.05).count() > 60, "{id}");
        }
    }
}
