//! Instruments, effects and sounds to share. An `.organ` is one of them, a
//! `.transplant` a pack of several. Both are zip files like songs: `pack.ron`,
//! which says everything as text, and `samples/*.wav`. There is wiring in it
//! and sound, and nothing that could run by itself.
//!
//! Packs stay readable for good: see `docs/FORMAT.md` before changing anything
//! that is written here.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufWriter, Cursor};
use std::path::Path;
use std::sync::Arc;

use innards_dsp::words::plain;
use innards_dsp::{Sample, SamplePool};
use innards_engine::file::{self as wiring, DeviceDef};
use innards_engine::tree::Step;
use innards_engine::graph::Origin;
use innards_engine::{NodeKind, Patch, Prim};
use innards_host::fs;
use serde::{Deserialize, Serialize};

use crate::file::{FACTORY, MADE_WITH, Packed, SampleDef, pack_all, present, read_made, replace, write_with_devices};
use crate::model::{Device, Project};
use crate::zip::most;

/// Of a file with one instrument or effect.
pub const ORGAN: &str = "organ";
/// Of a file with several, or with sounds.
pub const TRANSPLANT: &str = "transplant";
const FILE: &str = "pack.ron";

const OLDEST: u32 = 1;
/// What makes a pack of one version into one of the next.
const STEPS: &[Step] = &[];
const VERSION: u32 = OLDEST + STEPS.len() as u32;

/// Who made it, and what others may do with it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub name: String,
    pub maker: String,
    pub words: String,
    /// Given to everybody for good, under CC0 1.0.
    pub donor: bool,
    /// Free for everybody who names the maker and passes it on in the same way,
    /// under CC BY-SA 4.0.
    pub alike: bool,
    /// The maker's own terms, if it is neither. If it is shared alike: what it
    /// is based on, and who has to be named for that.
    pub terms: String,
    /// Work of others in it, who have a say in it, too.
    pub credits: Vec<Origin>,
    /// 0..1
    pub hue: f32,
}

/// What a donor agrees to, in words that need no lawyer.
pub const DONATED: &str = "A free donation: use it, change it and pass it on, also in music that is sold. Nobody has to ask, or to name the maker.";
/// The licence that says the same to lawyers.
pub const LICENCE: &str = "CC0 1.0 (creativecommons.org/publicdomain/zero/1.0)";
/// What somebody agrees to who shares alike. Music is no copy of the
/// instrument it is played on; with sounds that has to be said.
pub const ALIKE: &str = "Free to use and to change. Music made with it belongs to whoever makes it. Who passes it on names the maker and does it in the same way.";
pub const ALIKE_LICENCE: &str = "CC BY-SA 4.0 (creativecommons.org/licenses/by-sa/4.0)";
/// What a maker who isn't a donor may want to say.
pub const USUAL_TERMS: &str = "Use it in your own music. Please ask me before you pass it on.";

impl Card {
    /// What others may do with it.
    pub fn may(&self) -> &str {
        match self.terms.trim() {
            _ if self.donor => DONATED,
            _ if self.alike => ALIKE,
            "" => "The maker says nothing about what you may do with it. Better ask before you use or share it.",
            t => t,
        }
    }
}

/// An instrument with the effects behind it, or effects alone.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Organ {
    pub name: String,
    pub words: String,
    /// In signal order.
    pub chain: Vec<Device>,
}

impl Organ {
    pub fn is_instrument(&self) -> bool {
        self.chain.first().is_some_and(|d| d.patch.inputs.is_empty())
    }

    /// Its own sounds, without those from the factory.
    pub fn sounds(&self) -> BTreeSet<String> {
        let mut names = Vec::new();
        self.chain.iter().for_each(|d| mentioned(&d.patch, &mut names));
        names.into_iter().filter(|n| !n.is_empty() && !n.starts_with(FACTORY)).collect()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Pack {
    pub card: Card,
    pub organs: Vec<Organ>,
    /// To be used by themselves, by their names in `samples`.
    pub sounds: Vec<String>,
    pub samples: SamplePool,
}

#[derive(Serialize)]
struct Saved<'a> {
    version: u32,
    made_with: &'a str,
    wiring: u32,
    card: &'a Card,
    devices: BTreeMap<String, DeviceDef>,
    samples: Vec<SampleDef>,
    organs: &'a [Organ],
    sounds: &'a [String],
}

#[derive(Deserialize)]
struct Loaded {
    #[serde(default)]
    card: Card,
    #[serde(default)]
    samples: Vec<SampleDef>,
    #[serde(default)]
    organs: Vec<Organ>,
    #[serde(default)]
    sounds: Vec<String>,
}

/// Is this a pack, going by its looks?
pub fn is_pack(at: &Path) -> bool {
    let named = |e: &str| at.extension().is_some_and(|x| x.eq_ignore_ascii_case(e));
    !fs::is_folder(at) && fs::is_there(at) && (named(ORGAN) || named(TRANSPLANT) || named("zip") && matches!(Packed::with(at, FILE), Ok(Some(_))))
}

impl Pack {
    /// What its file is called at the end.
    pub fn ending(&self) -> &'static str {
        if self.organs.len() == 1 && self.sounds.is_empty() { ORGAN } else { TRANSPLANT }
    }

    pub fn save(&self, at: &Path) -> Result<(), String> {
        let text = self.text()?;
        if let Some(dir) = at.parent().filter(|d| !d.as_os_str().is_empty()) {
            fs::create_dir_all(dir).map_err(|e| plain(&e))?;
        }
        replace(at, |tmp| {
            let file = fs::File::create(tmp).map_err(|e| plain(&e))?;
            pack_all(FILE, &text, &self.needed(), BufWriter::new(file), |_| Ok(())).map(|_| ())
        })
    }

    /// The whole file, in memory.
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        pack_all(FILE, &self.text()?, &self.needed(), Cursor::new(Vec::new()), |_| Ok(())).map(Cursor::into_inner)
    }

    /// Only what something in it plays goes along.
    fn needed(&self) -> SamplePool {
        let names = self.organs.iter().flat_map(Organ::sounds).chain(self.sounds.iter().cloned());
        let mut pool = SamplePool::default();
        for n in names.filter(|n| !n.starts_with(FACTORY)) {
            if let Some(s) = self.samples.get(&n) {
                pool.insert(n, s.clone());
            }
        }
        pool
    }

    fn text(&self) -> Result<String, String> {
        let pool = self.needed();
        let samples = pool.names().iter().filter_map(|n| Some(SampleDef::of(n, pool.get(n)?))).collect();
        write_with_devices(self.organs.iter().flat_map(|o| &o.chain), |devices| Saved {
            version: VERSION,
            made_with: MADE_WITH,
            wiring: wiring::FORMAT_VERSION,
            card: &self.card,
            devices,
            samples,
            organs: &self.organs,
            sounds: &self.sounds,
        })
    }
}

/// A pack on the disk. Its sounds are only read when they are asked for.
pub struct Opened {
    pub card: Card,
    pub organs: Vec<Organ>,
    pub sounds: Vec<String>,
    /// The innards that wrote it.
    pub made_with: String,
    defs: Vec<SampleDef>,
    file: Packed,
}

/// Longest texts that are shown, in characters.
const NAME: usize = 120;
const WORDS: usize = 4000;
/// More than anybody makes, and few enough to be listed.
const MOST: usize = 2000;
/// Sounds in all, with those that instruments are sampled from. Left out they
/// would be missed, so a pack with more is refused.
const MOST_SOUNDS: usize = 20_000;

/// What strangers write, made fit to be shown.
fn tame(s: &mut String, most: usize) {
    let fine = |c: &char| !c.is_control() || most == WORDS && *c == '\n';
    *s = s.trim().chars().filter(fine).take(most).collect();
}

pub fn tame_origin(o: &mut Origin) {
    tame(&mut o.work, 2 * NAME);
    tame(&mut o.words, WORDS);
}

impl Opened {
    pub fn at(at: &Path) -> Result<Self, String> {
        let mut file = Packed::with(at, FILE)?.ok_or("there is no pack in it")?;
        let text = file.text(FILE)?;
        let (text, made_with) = present(&text, FILE, OLDEST, STEPS)?;
        let Loaded { mut card, mut samples, mut organs, mut sounds } = read_made(&text, FILE, &made_with)?;
        if samples.len() > MOST_SOUNDS {
            return Err("there are too many sounds in it".into());
        }
        for (s, most) in [(&mut card.name, NAME), (&mut card.maker, NAME), (&mut card.words, WORDS), (&mut card.terms, WORDS)] {
            tame(s, most);
        }
        // Giving it away says more.
        card.alike &= !card.donor;
        card.credits.truncate(MOST);
        card.credits.iter_mut().for_each(tame_origin);
        card.hue = if card.hue.is_finite() { card.hue.clamp(0.0, 1.0) } else { 0.0 };
        organs.retain(|o| !o.chain.is_empty());
        organs.truncate(MOST);
        for o in &mut organs {
            // Only the first may play without being played to.
            let mut first = true;
            o.chain.retain(|d| std::mem::take(&mut first) || !d.patch.inputs.is_empty());
            tame(&mut o.name, NAME);
            tame(&mut o.words, WORDS);
            for d in &mut o.chain {
                tame(&mut d.name, NAME);
                d.params.retain(|_, v| v.is_finite());
                // That was in another song.
                d.sidechain = None;
                d.links.clear();
            }
        }
        // Songs have the sounds of the factory by name only: one of a stranger
        // under such a name would be lost, or take the place of the real one.
        samples.retain(|d| !d.name.starts_with(FACTORY));
        sounds.truncate(MOST);
        let names: BTreeSet<&str> = samples.iter().map(|d| d.name.as_str()).collect();
        sounds.retain(|n| names.contains(n.as_str()));
        if card.name.is_empty() {
            card.name = at.file_stem().map_or(String::new(), |n| n.to_string_lossy().into());
        }
        let opened = Self { card, organs, sounds, made_with, defs: samples, file };
        if opened.size() > most(fs::metadata(at).map_or(0, |m| m.len())) {
            return Err("it claims to have far more sound in it than fits into such a file".into());
        }
        Ok(opened)
    }

    /// One of its own sounds.
    pub fn sound(&mut self, name: &str) -> Option<Arc<Sample>> {
        let d = self.defs.iter().find(|d| d.name == name)?;
        self.file.sound(d.plain_file()?).map(|s| Arc::new(d.dress(s)))
    }

    /// Is this one of its sounds, whatever it is called now?
    pub fn has(&self, s: &Sample) -> bool {
        let bytes = (s.len() * s.channels.len() * 4) as u64;
        self.defs.iter().any(|d| {
            // Its file is named after what is in it. To work that out takes time,
            // so look at the length first.
            let Some(file) = d.plain_file() else { return false };
            let long = self.file.sound_size(file).is_some_and(|l| l >= bytes && l < bytes + 256);
            long && mark(file) == Some(&mark_of(&d.name, s))
        })
    }

    /// Bytes of sound in it.
    pub fn size(&self) -> u64 {
        self.defs.iter().filter_map(|d| self.file.sound_size(d.plain_file()?)).fold(0, u64::saturating_add)
    }

    /// All of it.
    pub fn whole(mut self) -> Pack {
        let mut samples = SamplePool::default();
        for d in &self.defs {
            if samples.get(&d.name).is_none()
                && let Some(s) = d.plain_file().and_then(|f| self.file.sound(f))
            {
                samples.insert(d.name.clone(), Arc::new(d.dress(s)));
            }
        }
        Pack { card: self.card, organs: self.organs, sounds: self.sounds, samples }
    }
}

/// The part of a sound's file name that says what is in it.
fn mark(file: &str) -> Option<&str> {
    file.strip_suffix(".wav")?.rsplit_once('-').map(|m| m.1)
}

/// The mark of a sound with this name.
fn mark_of(name: &str, s: &Sample) -> String {
    let def = SampleDef::of(name, s);
    def.file.as_deref().and_then(mark).unwrap_or_default().to_string()
}

/// Is what is written about both the same: root note, loop, slices and tempo?
fn same_marks(a: &Sample, b: &Sample) -> bool {
    // By their bits: a number that is none equals itself, too.
    let numbers = |s: &Sample| (s.root.to_bits(), s.bpm.map(f32::to_bits));
    numbers(a) == numbers(b) && a.loop_points == b.loop_points && a.slices == b.slices
}

/// Put a sound into a song; tells the name it has there. One that is there
/// already is used, and another of the same name stays what it is.
pub fn take_sound(p: &mut Project, name: &str, s: Arc<Sample>) -> String {
    let mark = mark_of(name, &s);
    for i in 1.. {
        let called = if i == 1 { name.to_string() } else { format!("{name} {i}") };
        match p.samples.get(&called) {
            // The mark counts the name in, so compare under the same one.
            Some(there) if !same_marks(there, &s) || mark_of(name, there) != mark => continue,
            Some(_) => return called,
            None => {
                p.samples.insert(&called, s);
                return called;
            }
        }
    }
    name.into()
}

/// Make the devices of an organ part of a song, with the sounds they play.
/// They are not on a track yet.
pub fn take_in(p: &mut Project, organ: &Organ, mut sound: impl FnMut(&str) -> Option<Arc<Sample>>) -> Vec<Device> {
    let mut names = BTreeMap::new();
    for n in organ.sounds() {
        if let Some(s) = sound(&n) {
            let called = take_sound(p, &n, s);
            names.insert(n, called);
        }
    }
    names.retain(|a, b| a != b);
    let device = |d: &Device| {
        // The controllers on a stranger's desk are not those on this one.
        let mut d = Device { id: p.fresh_id(), sidechain: None, links: BTreeMap::new(), ..d.clone() };
        if !names.is_empty() {
            rename(&mut d.patch, &names);
        }
        d
    };
    organ.chain.iter().map(device).collect()
}

/// Names of all samples a patch plays.
pub fn mentioned(p: &Patch, out: &mut Vec<String>) {
    for n in &p.nodes {
        match &n.kind {
            NodeKind::Prim(Prim::Kernel(k)) => {
                out.extend(k.config.sample.clone());
                out.extend(k.config.zones.iter().map(|z| z.sample.clone()));
            }
            NodeKind::Sub(c) => mentioned(c, out),
            _ => {}
        }
    }
}

/// Let a patch play the same sounds by other names.
pub fn rename(p: &mut Arc<Patch>, names: &BTreeMap<String, String>) {
    let mut has = Vec::new();
    mentioned(p, &mut has);
    if !has.iter().any(|n| names.contains_key(n)) {
        return;
    }
    let new = |n: &mut String| {
        if let Some(to) = names.get(n) {
            *n = to.clone();
        }
    };
    for n in &mut Arc::make_mut(p).nodes {
        match &mut n.kind {
            NodeKind::Prim(Prim::Kernel(k)) => {
                k.config.sample.iter_mut().for_each(new);
                k.config.zones.iter_mut().for_each(|z| new(&mut z.sample));
            }
            NodeKind::Sub(c) => rename(c, names),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use innards_dsp::Config;
    use innards_engine::PatchBuilder;

    use super::*;

    fn tone(level: f32) -> Arc<Sample> {
        Arc::new(Sample { root: 48.0, slices: vec![10, 20], ..Sample::mono("x", 44_100.0, vec![level; 500]) })
    }

    /// A sampler in a sampler that plays `sound`.
    fn sampler(sound: &str) -> Arc<Patch> {
        let mut inner = PatchBuilder::new("inner");
        let chip = inner.kernel("player", "sampler", Config { sample: Some(sound.into()), ..Default::default() }, &[]);
        let y = inner.voice_sum(chip.first());
        inner.output("out", y);
        let mut b = PatchBuilder::new("Box");
        let y = b.instance1("inner", &inner.build(), &[]);
        let level = b.param("level", 0.5, 0.0, 1.0);
        let y = b.mul(y, level);
        b.output("left", y);
        b.build()
    }

    fn pack() -> Pack {
        let card = Card { name: "Tin roof".into(), maker: "Näh".into(), words: "Rain\non it.".into(), donor: true, hue: 0.3, ..Default::default() };
        let mut p = Pack { card, ..Default::default() };
        for (name, sound) in [("Drip", "drop"), ("Drop", "factory/x")] {
            let mut d = Device::new(7, sampler(sound));
            d.set("level", 0.25);
            d.sidechain = Some(3);
            p.organs.push(Organ { name: name.into(), chain: vec![d], ..Default::default() });
        }
        p.sounds.push("patter".into());
        for (n, x) in [("drop", 0.25), ("patter", 0.5), ("unused", 0.75)] {
            p.samples.insert(n, tone(x));
        }
        p
    }

    struct Folder(std::path::PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn folder(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("innards-pack-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    #[test]
    fn what_is_packed_comes_out() {
        let dir = folder("round");
        let at = dir.0.join("a.transplant");
        let p = pack();
        assert_eq!(p.ending(), TRANSPLANT);
        p.save(&at).unwrap();
        assert!(is_pack(&at) && !crate::file::is_song(&at));
        assert_eq!(std::fs::read(&at).unwrap(), p.bytes().unwrap());
        let mut o = Opened::at(&at).unwrap();
        assert_eq!((&o.card, o.sounds.as_slice()), (&p.card, &["patter".to_string()][..]));
        assert_eq!(o.organs[0].chain[0].param("level"), Some(0.25));
        assert_eq!(o.organs[0].chain[0].sidechain, None);
        let drop = o.sound("drop").unwrap();
        assert_eq!((drop.left()[3], drop.root, drop.slices.len()), (0.25, 48.0, 2));
        // What nothing plays, and what everybody has, stayed at home.
        assert!(o.sound("unused").is_none() && o.sound("factory/x").is_none());
        assert!(o.has(&Sample { name: "other".into(), ..(*drop).clone() }) && !o.has(&tone(0.3)));
        assert!(o.size() > 2 * 500 * 4);
        assert_eq!(o.whole().bytes().unwrap(), Pack { organs: Opened::at(&at).unwrap().organs, ..p.clone() }.bytes().unwrap());
        let one = Pack { organs: p.organs[..1].to_vec(), sounds: vec![], ..p };
        assert_eq!(one.ending(), ORGAN);
        // A song isn't one, whatever it is called.
        let song = dir.0.join("b.organ");
        std::fs::write(&song, crate::file::pack(&Project::default()).unwrap()).unwrap();
        assert!(Opened::at(&song).is_err());
    }

    #[test]
    fn sounds_of_a_song_are_not_replaced() {
        let pack = pack();
        let mut p = Project::default();
        p.samples.insert("drop", tone(0.9));
        let get = |n: &str| pack.samples.get(n).cloned();
        let plays = |d: &Device| {
            let mut v = Vec::new();
            mentioned(&d.patch, &mut v);
            v
        };
        let a = take_in(&mut p, &pack.organs[0], get);
        assert_eq!(plays(&a[0]), ["drop 2"]);
        assert_eq!((p.samples.get("drop").unwrap().left()[0], p.samples.get("drop 2").unwrap().left()[0]), (0.9, 0.25));
        // A second time there is nothing new to be had.
        let b = take_in(&mut p, &pack.organs[0], get);
        assert_eq!((plays(&b[0]), p.samples.len()), (vec!["drop 2".to_string()], 2));
        assert!(a[0].id != b[0].id && p.next_id > b[0].id);
        // Nothing to rename: the wiring stays shared.
        let c = take_in(&mut p, &pack.organs[1], get);
        assert!(Arc::ptr_eq(&c[0].patch, &pack.organs[1].chain[0].patch));
    }

    /// The players go by these as much as by the sound itself.
    #[test]
    fn a_sound_with_other_marks_is_another_sound() {
        let mut p = Project::default();
        let first = tone(0.5);
        assert_eq!(take_sound(&mut p, "vox", first.clone()), "vox");
        let others = [
            Sample { root: 60.0, ..(*first).clone() },
            Sample { slices: vec![10, 30], ..(*first).clone() },
            Sample { loop_points: Some((1, 9)), ..(*first).clone() },
            Sample { bpm: Some(f32::NAN), ..(*first).clone() },
        ];
        for round in 0..2 {
            for (i, s) in others.iter().enumerate() {
                assert_eq!(take_sound(&mut p, "vox", Arc::new(s.clone())), format!("vox {}", i + 2), "{round}");
            }
            assert_eq!(take_sound(&mut p, "vox", first.clone()), "vox");
        }
        assert_eq!(p.samples.len(), 5);
    }

    #[test]
    fn what_a_newer_innards_made_is_not_called_damaged() {
        let dir = folder("newer");
        let at = dir.0.join("a.organ");
        let write = |text: &str| std::fs::write(&at, crate::zip::write(&[(FILE.into(), text.as_bytes().to_vec())]).unwrap()).unwrap();
        let text = pack().text().unwrap();
        let newer = |t: &str| t.replacen(&format!("made_with: \"{MADE_WITH}\""), "made_with: \"999.0\"", 1);
        let odd = text.replacen("kind: Input(", "kind: Telepathy(", 1).replacen("kind: Output(", "kind: Telepathy(", 1);
        assert!(newer(&text) != text && odd != text);
        write(&newer(&text));
        assert_eq!(Opened::at(&at).unwrap().made_with, "999.0");
        write(&newer(&odd));
        assert_eq!(Opened::at(&at).err().unwrap(), wiring::NEWER);
        write(&odd);
        assert!(Opened::at(&at).err().unwrap().contains("damaged"));
    }

    #[test]
    fn nobody_brings_sounds_in_the_name_of_the_factory() {
        let dir = folder("factory");
        let at = dir.0.join("a.transplant");
        let mut p = pack();
        p.organs[0].chain[0].name = format!("a\u{7}b{}", "x".repeat(500));
        let text = p.text().unwrap().replace("\"patter\"", "\"factory/kick big\"");
        let sound = |n: &str| {
            let mut wav = Cursor::new(Vec::new());
            p.samples.get(n).unwrap().write_wav(&mut wav).unwrap();
            (format!("samples/{}", SampleDef::of(n, p.samples.get(n).unwrap()).file.unwrap()), wav.into_inner())
        };
        std::fs::write(&at, crate::zip::write(&[(FILE.into(), text.into_bytes()), sound("drop"), sound("patter")]).unwrap()).unwrap();
        let mut o = Opened::at(&at).unwrap();
        assert!(o.sounds.is_empty() && o.sound("factory/kick big").is_none() && o.sound("drop").is_some());
        assert!(o.organs[0].chain[0].name.starts_with("abx") && o.organs[0].chain[0].name.len() == NAME);
        assert_eq!(o.whole().samples.names(), ["drop"]);
    }

    #[test]
    fn what_strangers_send_does_no_harm() {
        let dir = folder("bad");
        let at = dir.0.join("a.organ");
        let write = |text: &str| {
            let sound = (format!("samples/{}", SampleDef::of("drop", &tone(0.25)).file.unwrap()), b"RIFF".to_vec());
            std::fs::write(&at, crate::zip::write(&[(FILE.into(), text.as_bytes().to_vec()), sound]).unwrap()).unwrap();
        };
        let text = pack().text().unwrap();
        for cut in (0..text.len()).step_by(101).filter(|i| text.is_char_boundary(*i)) {
            write(&text[..cut]);
            assert!(Opened::at(&at).is_err());
        }
        write(&text.replace("Tin roof", &format!("a\\u{{7}}b\\n{}", "x".repeat(5000))).replace("hue: 0.3", "hue: NaN"));
        let mut o = Opened::at(&at).unwrap();
        assert!(o.card.name.starts_with("abx") && o.card.name.len() == NAME && o.card.hue == 0.0);
        assert!(o.sound("drop").is_none());
        // Out of the pack and into somebody's files.
        let file = SampleDef::of("drop", &tone(0.25)).file.unwrap();
        write(&text.replace(&file, "../../secret.wav"));
        assert!(Opened::at(&at).unwrap().sound("drop").is_none());
        write(&text.replace(&format!("version: {VERSION}"), "version: 99"));
        assert!(Opened::at(&at).err().unwrap().contains("newer version"));
    }
}
