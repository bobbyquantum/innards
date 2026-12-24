//! Packs of instruments, effects and sounds: those that the user keeps, and
//! what is taken out of them. What is in the files: `innards_song::pack`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use innards_dsp::words::plain;
use innards_dsp::{Sample, SamplePool};
use innards_engine::graph::Origin;
use innards_engine::{NodeKind, Patch};
use innards_host::fs;
use innards_host::time::SystemTime;
use innards_song::file::FACTORY;
use innards_song::pack::{self, Card, ORGAN, Opened, Organ, TRANSPLANT};
use innards_song::{Device, Project};

use crate::library::{Library, Saved};

/// The name that the user signs packs with.
const MAKER: &str = "maker.txt";

/// A pack in the user's library.
#[derive(Debug)]
pub struct Kept {
    pub path: PathBuf,
    pub card: Card,
    pub organs: Vec<Organ>,
    pub sounds: Vec<String>,
    /// Bytes of sound.
    pub size: u64,
    stamp: Stamp,
}

/// Length and time of change of a file: another one has another.
pub type Stamp = (u64, Option<SystemTime>);

#[derive(Default)]
pub struct Packs {
    kept: Vec<Arc<Kept>>,
    /// Files that can't be read, so as not to try them all the time.
    bad: Vec<(PathBuf, Stamp)>,
}

fn dir(l: &Library) -> PathBuf {
    l.root().join("packs")
}

pub fn stamp(at: &Path) -> Option<Stamp> {
    let m = fs::metadata(at).ok()?;
    Some((m.len(), m.modified().ok()))
}

impl Packs {
    pub fn all(&self) -> &[Arc<Kept>] {
        &self.kept
    }

    pub fn at(&self, path: &Path) -> Option<&Arc<Kept>> {
        self.kept.iter().find(|k| k.path == path)
    }

    /// Read what is new in the folder.
    pub fn look(&mut self, l: &Library) {
        let ours = |p: &PathBuf| p.extension().is_some_and(|e| e == ORGAN || e == TRANSPLANT);
        let mut kept = Vec::new();
        let mut bad = Vec::new();
        for path in fs::read_dir(dir(l)).into_iter().flatten().flatten().map(|e| e.path()).filter(ours) {
            let Some(stamp) = stamp(&path) else { continue };
            if let Some(k) = self.at(&path).filter(|k| k.stamp == stamp) {
                kept.push(k.clone());
            } else if self.bad.contains(&(path.clone(), stamp)) {
                bad.push((path, stamp));
            } else {
                match Opened::at(&path) {
                    Ok(o) => kept.push(Arc::new(Kept { size: o.size(), card: o.card, organs: o.organs, sounds: o.sounds, path, stamp })),
                    Err(_) => bad.push((path, stamp)),
                }
            }
        }
        kept.sort_by_key(|k| (k.card.name.to_lowercase(), k.path.clone()));
        (self.kept, self.bad) = (kept, bad);
    }

    /// The pack that [`Self::keep`] would replace: an earlier one of the same
    /// name by the same maker.
    pub fn earlier(&self, c: &Card) -> Option<&Arc<Kept>> {
        let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
        self.kept.iter().find(|k| same(&k.card.name, &c.name) && same(&k.card.maker, &c.maker))
    }

    /// Copy a pack into the library; tells where it is now.
    pub fn keep(&mut self, l: &Library, file: &Path) -> Result<PathBuf, String> {
        let o = Opened::at(file)?;
        let ending = if o.organs.len() == 1 && o.sounds.is_empty() { ORGAN } else { TRANSPLANT };
        self.look(l);
        let old = self.earlier(&o.card).map(|k| k.path.clone());
        if old.as_deref() == Some(file) {
            return Ok(file.into());
        }
        fs::create_dir_all(dir(l)).map_err(|e| plain(&e))?;
        let name = file_name(&o.card.name);
        let all = std::iter::once(name.clone()).chain((2..).map(|i| format!("{name} {i}")));
        let mut all = all.map(|n| dir(l).join(format!("{n}.{ending}")));
        let free = |p: &PathBuf| old.as_ref() == Some(p) || !fs::is_there(p);
        let to = all.find(free).ok_or("there is no name left for it")?;
        // Beside it first: a full disk must not cost the earlier one.
        let new = to.with_extension("new");
        let done = fs::read(file).and_then(|data| fs::write(&new, data)).and_then(|()| fs::rename(&new, &to));
        if let Err(e) = done {
            let _ = fs::remove_file(&new);
            return Err(plain(&e));
        }
        if let Some(old) = old.filter(|o| *o != to) {
            let _ = fs::remove_file(old);
        }
        self.look(l);
        Ok(to)
    }

    /// Songs that use what was in it have copies of their own.
    pub fn remove(&mut self, l: &Library, path: &Path) -> Result<(), String> {
        fs::remove_file(path).map_err(|e| plain(&e))?;
        self.look(l);
        Ok(())
    }

    /// Packs with work in them that others did not give away.
    pub fn not_ours(&self, l: &Library) -> Vec<(Vec<Origin>, Opened)> {
        let me = maker(l);
        let all = self.kept.iter().map(|k| (owed(&k.card, &me), k)).filter(|(from, _)| !from.is_empty());
        all.filter_map(|(from, k)| Some((from, Opened::at(&k.path).ok()?))).collect()
    }
}

/// A name for a file.
pub fn file_name(name: &str) -> String {
    let name: String = name.chars().map(|c| if "/:\\".contains(c) || c.is_control() { '-' } else { c }).take(80).collect();
    let name = name.trim().trim_start_matches('.').trim();
    if name.is_empty() { "Pack".into() } else { name.into() }
}

pub fn maker(l: &Library) -> String {
    l.read(MAKER).lines().next().unwrap_or_default().trim().to_string()
}

pub fn sign_as(l: &Library, name: &str) {
    if maker(l) != name.trim() {
        l.write(MAKER, name.trim());
    }
}

fn is_me(them: &str, me: &str) -> bool {
    !me.is_empty() && them.trim().to_lowercase() == me.to_lowercase()
}

/// How we speak of a pack.
pub fn whose(c: &Card) -> String {
    if c.maker.is_empty() { format!("“{}”", c.name) } else { format!("“{}” by {}", c.name, c.maker) }
}

/// Who has to be named or asked for what comes out of this pack.
fn origins_of(c: &Card) -> Vec<Origin> {
    let mut all = vec![Origin { work: whose(c), alike: c.alike, words: c.terms.clone() }];
    all.extend(c.credits.iter().filter(|o| o.work != all[0].work).cloned().collect::<Vec<_>>());
    all
}

/// The same for the sounds in it: nobody for a donation, and in a pack of the
/// user's own only the others that it names.
fn owed(c: &Card, me: &str) -> Vec<Origin> {
    match is_me(&c.maker, me) {
        _ if c.donor => Vec::new(),
        true => c.credits.clone(),
        false => origins_of(c),
    }
}

/// Let the song remember whose this sound is.
pub fn credit(p: &mut Project, sound: &str, from: &[Origin]) {
    if from.is_empty() || sound.starts_with(FACTORY) {
        return;
    }
    let all = p.whose.entry(sound.into()).or_default();
    from.iter().for_each(|o| add(all, o));
}

/// Texts of strangers are cut to a sensible length.
fn add(all: &mut Vec<Origin>, o: &Origin) {
    let mut o = o.clone();
    pack::tame_origin(&mut o);
    if !all.contains(&o) {
        all.push(o);
    }
}

/// It is as innards came with it, so it belongs to nobody.
pub fn is_stock(p: &Arc<Patch>) -> bool {
    let same = |d: &innards_devices::DeviceDef| {
        innards_devices::patch(d.id).is_some_and(|q| Arc::ptr_eq(&q, p) || q.name == p.name && format!("{q:?}") == format!("{p:?}"))
    };
    innards_devices::devices().any(same)
}

/// Whose work is in this wiring, going by what [`graft`] wrote into it.
pub fn origins(p: &Patch, out: &mut Vec<Origin>) {
    p.meta.from.iter().for_each(|o| add(out, o));
    for n in &p.nodes {
        if let NodeKind::Sub(c) = &n.kind {
            origins(c, out);
        }
    }
}

/// Whose sounds these are, as far as the song remembers.
pub fn origins_of_sounds(p: &Project, names: &[String], out: &mut Vec<Origin>) {
    names.iter().filter_map(|n| p.whose.get(n)).flatten().for_each(|o| add(out, o));
}

/// An instrument or effect out of a pack, with its sounds, ready to go into
/// a song.
pub struct Graft {
    pub organ: Organ,
    pub samples: SamplePool,
    /// Whose the sounds are.
    pub from: Vec<Origin>,
}

impl Graft {
    /// Make its devices part of a song, with their sounds.
    pub fn take_in(&self, p: &mut Project) -> Vec<Device> {
        let devices = pack::take_in(p, &self.organ, |n| self.samples.get(n).cloned());
        let mut names = Vec::new();
        devices.iter().for_each(|d| pack::mentioned(&d.patch, &mut names));
        names.iter().for_each(|n| credit(p, n, &self.from));
        devices
    }
}

/// Take one out. What isn't given away remembers whose it is.
pub fn graft(l: &Library, path: &Path, i: usize) -> Result<Graft, String> {
    let mut o = Opened::at(path)?;
    let mut organ = o.organs.get(i).cloned().ok_or("it isn't in there any more")?;
    let mut samples = SamplePool::default();
    for n in organ.sounds() {
        if let Some(s) = o.sound(&n) {
            samples.insert(n, s);
        }
    }
    if !o.card.donor && !is_me(&o.card.maker, &maker(l)) {
        let mut from = origins_of(&o.card);
        // The wiring knows whose it is; sounds don't, only the card does.
        if samples.names().is_empty() {
            from.truncate(1);
        }
        for d in &mut organ.chain {
            if !is_stock(&d.patch) {
                let has = &mut Arc::make_mut(&mut d.patch).meta.from;
                from.iter().for_each(|o| if !has.contains(o) { has.push(o.clone()) });
            }
        }
    }
    Ok(Graft { organ, samples, from: owed(&o.card, &maker(l)) })
}

/// One that the user saved, if it came with sounds.
pub fn own(l: &Library, s: &Saved) -> Option<Graft> {
    let whole = l.with_sounds(s)?;
    let chain = whole.organs.into_iter().next()?.chain;
    let organ = Organ { name: s.name.clone(), chain, ..Default::default() };
    (!whole.samples.names().is_empty()).then_some(Graft { organ, samples: whole.samples, from: whole.card.credits })
}

/// Put a sound of a pack into a song; tells the name it has there.
pub fn take(l: &Library, p: &mut Project, path: &Path, name: &str) -> Result<String, String> {
    let s = sound(path, name)?;
    let name = pack::take_sound(p, name, s);
    credit(p, &name, &owed(&Opened::at(path)?.card, &maker(l)));
    Ok(name)
}

pub fn sound(path: &Path, name: &str) -> Result<Arc<Sample>, String> {
    Opened::at(path)?.sound(name).ok_or_else(|| "the sound isn't in there".into())
}

#[cfg(test)]
pub mod tests {
    use innards_dsp::Config;
    use innards_engine::PatchBuilder;
    use innards_song::pack::Pack;

    use super::*;

    /// A pack by somebody else: a sampler with an effect, and a sound.
    pub fn someone_elses(at: &Path, donor: bool) -> PathBuf {
        let tone = Arc::new(Sample::mono("knock", 48_000.0, (0..9600).map(|i| (i as f32 * 0.05).sin() * 0.5).collect()));
        let mut inner = PatchBuilder::new("inner");
        let chip = inner.kernel("player", "sampler", Config { sample: Some("knock".into()), ..Default::default() }, &[]);
        let y = inner.voice_sum(chip.first());
        inner.output("out", y);
        let mut b = PatchBuilder::new("knocker");
        let y = b.instance1("inner", &inner.build(), &[]);
        b.output("left", y);
        let patch = b.build();
        let fx = innards_devices::patch("hall").expect("hall");
        let organ = Organ { name: "Door".into(), words: "Knocks.".into(), chain: vec![Device::new(1, patch), Device::new(2, fx)] };
        let mut p = Pack { card: Card { name: "House".into(), maker: "Kim".into(), donor, ..Default::default() }, ..Default::default() };
        p.organs = vec![organ];
        p.sounds = vec!["knock".into()];
        p.samples.insert("knock", tone);
        let file = at.join("House.transplant");
        p.save(&file).expect("saves");
        file
    }

    #[test]
    fn saved_devices_bring_their_sounds() {
        let dir = std::env::temp_dir().join(format!("innards-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let l = Library::at(&dir);
        let g = graft(&l, &someone_elses(&dir, true), 0).expect("comes out");
        // Under this name without sounds, before.
        l.save_device(&g.organ.chain[1], "Knock", &Project::default()).expect("saved");
        let s = l.save_device(&g.organ.chain[0], "Knock", &Project { samples: g.samples.clone(), ..Default::default() }).expect("saved");
        assert_eq!(l.devices(), std::slice::from_ref(&s), "one took the other's place");
        assert_eq!(l.sounds_of(&s).names(), ["knock"]);

        let mut desk = crate::desk::Desk::offline();
        desk.library = l;
        // Something else is called that in this song.
        desk.p.samples.insert("knock", Arc::new(Sample::mono("knock", 48_000.0, vec![0.1; 50])));
        desk.add_own(&s);
        desk.tick(0.1);
        assert_eq!(desk.p.samples.names(), ["knock", "knock 2"]);
        assert!(desk.uses_sample("knock 2") && !desk.uses_sample("knock"));
        desk.undo();
        assert_eq!(desk.p.samples.names(), ["knock"]);
        // Only looking at it leaves nothing.
        desk.load_own(&s).expect("loads");
        desk.tick(0.1);
        assert_eq!(desk.p.samples.names(), ["knock"]);
        std::fs::remove_dir_all(&dir).expect("gone");
    }

    /// Also when the pack is gone, and the sound is another one by now.
    #[test]
    fn a_song_knows_whose_its_sounds_are() {
        let dir = std::env::temp_dir().join(format!("innards-whose-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = someone_elses(&dir, false);
        let mut desk = crate::desk::Desk::offline_at(Library::at(&dir.join("library")));
        let kims = |p: &Project, name: &str| {
            let mut from = Vec::new();
            origins_of_sounds(p, &[name.into()], &mut from);
            from.iter().map(|o| o.work.clone()).collect::<Vec<_>>() == ["“House” by Kim"]
        };
        // Carried over the song and dropped nowhere: nothing is left of it.
        let name = take(&desk.library, &mut desk.p, &file, "knock").expect("taken");
        assert!(name == "knock" && kims(&desk.p, "knock"));
        desk.settle_guest("knock");
        assert!(desk.p.whose.is_empty());

        desk.put_organ(&file, 0, crate::desk::Room::Free);
        assert!(kims(&desk.p, "knock"));
        let new = Sample::mono("x", 48_000.0, vec![0.5; 480]);
        let name = desk.edit_sample("Reverse", "knock", None, new, |_, _| {});
        assert!(name != "knock" && kims(&desk.p, &name));
        // Into a file and back.
        let song = dir.join("Song.innards");
        innards_song::file::save(&desk.p, &song).expect("saved");
        let p = innards_song::file::load(&song, |_| None).expect("opens");
        assert!(kims(&p, &name));
        // The user's own device with it says it, too, in a song it is put into.
        let d = p.devices().find(|d| uses(&d.patch, &name)).expect("the sampler").clone();
        let s = desk.library.save_device(&d, "Mine", &p).expect("saved");
        let mut p = Project::default();
        own(&desk.library, &s).expect("with sounds").take_in(&mut p);
        assert!(kims(&p, &name));
        // Nobody has to be named for a donation, nor for one's own.
        let mut p = Project::default();
        take(&desk.library, &mut p, &someone_elses(&dir, true), "knock").expect("taken");
        assert!(p.whose.is_empty());
        std::fs::remove_dir_all(&dir).expect("gone");
    }

    fn uses(p: &Patch, sound: &str) -> bool {
        let mut names = Vec::new();
        pack::mentioned(p, &mut names);
        names.iter().any(|n| n == sound)
    }

    #[test]
    fn an_instrument_takes_its_effects_with_it_when_it_goes() {
        let dir = std::env::temp_dir().join(format!("innards-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = graft(&Library::at(&dir), &someone_elses(&dir, true), 0).expect("comes out");
        let organ = |name: &str, fx: &str| {
            let mut o = g.organ.clone();
            o.name = name.into();
            Arc::make_mut(&mut o.chain[0].patch).name = name.into();
            o.chain[1] = Device::new(2, innards_devices::patch(fx).expect("an effect"));
            o
        };
        let mut p = Pack { card: Card { name: "Three".into(), ..Default::default() }, samples: g.samples.clone(), ..Default::default() };
        p.organs = vec![organ("One", "hall"), organ("Two", "echo"), organ("Three", "choir")];
        let file = dir.join("Three.transplant");
        p.save(&file).expect("saves");

        let mut d = crate::desk::Desk::offline();
        d.open(crate::fixture::song(), None);
        let t = d.p.tracks.iter().find(|t| t.instrument.is_some() && !t.clips.is_empty()).expect("a track").id;
        d.select_track(t);
        let track = |d: &crate::desk::Desk| d.p.track(t).expect("still there").clone();
        let own: Vec<u64> = track(&d).inserts.iter().map(|d| d.id).collect();
        let fx = |d: &crate::desk::Desk| {
            let of = |d: &&Device| !own.contains(&d.id);
            track(d).inserts.iter().filter(of).map(|d| d.patch.name.clone()).collect::<Vec<_>>()
        };
        let name = |fx: &str| vec![innards_devices::patch(fx).expect("an effect").name.clone()];
        use crate::desk::Room;
        d.put_organ(&file, 0, Room::Swap);
        // A knob of the first one's effect moves.
        let hall = track(&d).inserts.iter().find(|d| !own.contains(&d.id)).expect("hall").id;
        d.edit("Automate", |p| {
            let to = innards_song::Target::Param { device: hall, name: "mix".into() };
            if let Some(t) = p.track_mut(t) {
                t.lane_mut(to).insert(innards_song::Point::new(0.0, 0.5));
            }
        });
        d.put_organ(&file, 1, Room::Swap);
        assert_eq!(fx(&d), name("echo"));
        assert!(track(&d).automation.iter().all(|l| !matches!(l.target, innards_song::Target::Param { device, .. } if device == hall)));
        d.undo();
        assert_eq!(fx(&d), name("hall"));
        assert_eq!(track(&d).automation.len(), 1 + crate::fixture::song().track(t).map_or(0, |t| t.automation.len()));
        d.put_organ(&file, 2, Room::Swap);
        d.put_organ(&file, 2, Room::Swap);
        assert_eq!(fx(&d), name("choir"));
        assert!(own.iter().all(|id| track(&d).inserts.iter().any(|d| d.id == *id)), "the user's own stay");
        // The same when one from the shelf takes the place.
        let i = track(&d).instrument.as_ref().expect("Three").id;
        crate::parts::plate::replace(&mut d, i, &innards_devices::patch("chip").expect("chip"), None);
        assert_eq!(fx(&d), [""; 0]);
        std::fs::remove_dir_all(&dir).expect("gone");
    }

    #[test]
    fn packs_are_kept_replaced_and_taken_out() {
        let dir = std::env::temp_dir().join(format!("innards-packs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let l = Library::at(&dir.join("library"));
        let file = someone_elses(&dir, false);
        let mut packs = Packs::default();
        let at = packs.keep(&l, &file).expect("kept");
        assert_eq!(packs.all().len(), 1);
        assert_eq!((packs.all()[0].card.name.as_str(), packs.all()[0].organs.len()), ("House", 1));
        // Once more is the same one, and nobody loses the file it came from.
        assert_eq!(packs.keep(&l, &file).expect("again"), at);
        assert!(packs.all().len() == 1 && file.exists());

        let g = graft(&l, &at, 0).expect("comes out");
        assert_eq!(g.samples.names(), ["knock"]);
        assert_eq!(g.organ.chain[0].patch.meta.from[0].work, "“House” by Kim");
        assert!(g.organ.chain[1].patch.meta.from.is_empty(), "that one is ours");
        assert_eq!(packs.not_ours(&l).len(), 1);
        // To Kim it is their own.
        sign_as(&l, " Kim ");
        assert!(graft(&l, &at, 0).expect("comes out").organ.chain[0].patch.meta.from.is_empty());
        assert!(packs.not_ours(&l).is_empty());

        std::fs::write(l.root().join("packs/Broken.organ"), "no").expect("write");
        packs.look(&l);
        assert_eq!((packs.all().len(), packs.bad.len()), (1, 1));
        packs.remove(&l, &at).expect("removed");
        assert!(packs.all().is_empty());
        std::fs::remove_dir_all(&dir).expect("gone");
    }
}
