//! What the user keeps between songs: their own devices, and which projects
//! were open lately. Plain text files in the user's app support folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use innards_engine::file;
use innards_host::fs;
use innards_song::{Device, Project};
use innards_song::pack::{Card, ORGAN, Opened, Organ, Pack, mentioned};
use crate::packs;
use innards_dsp::SamplePool;
use innards_dsp::words::plain;
use innards_song::file::write_text;

const RECENT: usize = 12;
/// The names of songs, of so many at most.
const NAMES: &str = "names.txt";
const MOST_NAMES: usize = 500;

#[derive(Clone, Debug)]
pub struct Library {
    root: PathBuf,
}

/// A device saved by the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub name: String,
    pub path: PathBuf,
}

impl Library {
    /// The user's own library.
    pub fn user() -> Self {
        Self { root: innards_host::home().join(if innards_host::WEB { "library" } else { "Library/Application Support/innards" }) }
    }

    /// Somewhere else (tests).
    pub fn at(root: &Path) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where new songs are saved unless the user picks another folder.
    pub fn songs_folder() -> PathBuf {
        innards_host::home().join(if innards_host::WEB { "songs" } else { "Music/innards" })
    }

    /// The songs folder, made if needed so that file panels can start there.
    pub fn songs_dir(&self) -> PathBuf {
        let dir = Self::songs_folder();
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn devices_dir(&self) -> PathBuf {
        self.root.join("devices")
    }

    /// Saved devices by name.
    pub fn devices(&self) -> Vec<Saved> {
        Self::saved_in(&self.devices_dir())
    }

    /// Patches to build other devices with, by name.
    pub fn parts(&self) -> Vec<Saved> {
        Self::saved_in(&self.root.join("parts"))
    }

    /// Keep a piece of wiring, with its sounds as in [`Self::save_device`];
    /// tells the name it got. Never replaces another.
    pub fn save_part(&self, p: &innards_engine::Patch, name: &str, song: &Project) -> Result<String, String> {
        let clean = self.place_for(name).ok_or("it needs a name")?.name;
        let taken: Vec<String> = self.parts().iter().map(|s| s.name.to_lowercase()).collect();
        let all = (2..).map(|i| format!("{clean} {i}"));
        let name = std::iter::once(clean.clone()).chain(all).find(|n| !taken.contains(&n.to_lowercase())).unwrap_or(clean);
        let dir = self.root.join("parts");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut p = p.clone();
        p.name = name.clone();
        write_device(&dir, &name, Device::new(1, Arc::new(p)), song)?;
        Ok(name)
    }

    fn saved_in(dir: &Path) -> Vec<Saved> {
        let mut v: Vec<Saved> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "device" || e == ORGAN))
            .filter_map(|path| Some(Saved { name: path.file_stem()?.to_string_lossy().into(), path }))
            .collect();
        v.sort_by_key(|s| s.name.to_lowercase());
        v
    }

    /// What a device would be called and where it would be kept.
    fn place_for(&self, name: &str) -> Option<Saved> {
        let name: String = name.chars().map(|c| if "/:\\".contains(c) { '-' } else { c }).collect();
        let name = name.trim().trim_start_matches('.');
        (!name.is_empty()).then(|| Saved { name: name.into(), path: self.devices_dir().join(format!("{name}.device")) })
    }

    /// The device that [`Self::save_device`] would replace.
    pub fn in_the_way(&self, name: &str) -> Option<Saved> {
        // Some disks tell capitals apart and some don't; people don't.
        let new = self.place_for(name)?.name.to_lowercase();
        self.devices().into_iter().find(|s| s.name.to_lowercase() == new)
    }

    /// A name like this one that is still free.
    pub fn free_name(&self, name: &str) -> String {
        let all = (2..).map(|i| format!("{} {i}", name.trim()));
        std::iter::once(name.to_string()).chain(all).find(|n| self.in_the_way(n).is_none()).unwrap_or_default()
    }

    /// Keep a device with its wiring; the knob settings become its defaults.
    /// Replaces one of the same name: ask first, see [`Self::in_the_way`].
    /// Sounds that aren't from the factory go along, in one file with it.
    pub fn save_device(&self, d: &Device, name: &str, song: &Project) -> Result<Saved, String> {
        let mut new = self.place_for(name).ok_or("it needs a name")?;
        let old = self.in_the_way(name);
        let mut patch = d.patch.clone();
        bake(&mut patch, d);
        let p = Arc::make_mut(&mut patch);
        p.name = new.name.clone();
        p.meta.voice = Some(d.voice);
        fs::create_dir_all(self.devices_dir()).map_err(|e| plain(&e))?;
        new.path = write_device(&self.devices_dir(), &new.name, Device { voice: d.voice, ..Device::new(1, patch) }, song)?;
        // It may have been the other kind of file.
        if let Some(old) = old.filter(|o| o.path != new.path && o.path.extension() != new.path.extension()) {
            let _ = fs::remove_file(old.path);
        }
        Ok(new)
    }

    /// Its wiring; for its own sounds see [`Self::sounds_of`].
    pub fn load_device(&self, s: &Saved) -> Result<Arc<innards_engine::Patch>, String> {
        if s.path.extension().is_some_and(|e| e == ORGAN) {
            let organ = Opened::at(&s.path)?.organs.into_iter().next();
            return organ.and_then(|o| o.chain.into_iter().next()).map(|d| d.patch).ok_or("there is no device in it".into());
        }
        file::load(&fs::read_to_string(&s.path).map_err(|e| plain(&e))?)
    }

    /// The sounds that were saved with a device.
    pub fn sounds_of(&self, s: &Saved) -> SamplePool {
        self.with_sounds(s).map_or(SamplePool::default(), |p| p.samples)
    }

    /// All that was saved with a device, if it came with sounds.
    pub fn with_sounds(&self, s: &Saved) -> Option<Pack> {
        s.path.extension().filter(|e| *e == ORGAN)?;
        Opened::at(&s.path).ok().map(Opened::whole)
    }

    /// A small text file of the library, empty if there is none.
    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.root.join(name)).unwrap_or_default()
    }

    /// Keep a small text file. Only for things that may get lost.
    pub fn write(&self, name: &str, text: &str) {
        let _ = fs::create_dir_all(&self.root);
        let _ = write_text(&self.root.join(name), text);
    }

    /// Recently opened projects that still exist, latest first.
    pub fn recent(&self) -> Vec<PathBuf> {
        let text = fs::read_to_string(self.root.join("recent.txt")).unwrap_or_default();
        text.lines().map(PathBuf::from).filter(|p| innards_song::file::is_song(p)).take(RECENT).collect()
    }

    /// `name`: what the song calls itself, which its file need not.
    pub fn remember(&self, project: &Path, name: &str) {
        let mut v = self.recent();
        v.retain(|p| p != project);
        v.insert(0, project.into());
        v.truncate(RECENT);
        let text: Vec<String> = v.iter().map(|p| p.display().to_string()).collect();
        // Losing this list is harmless.
        let _ = fs::create_dir_all(&self.root);
        let _ = write_text(&self.root.join("recent.txt"), &text.join("\n"));
        let line = |p: &str, n: &str| format!("{p}\t{n}");
        let me = project.display().to_string();
        let name: String = name.chars().filter(|c| !c.is_control()).collect();
        let old = self.read(NAMES);
        let others = old.lines().filter(|l| l.split('\t').next() != Some(&me)).take(MOST_NAMES - 1).map(str::to_string);
        self.write(NAMES, &std::iter::once(line(&me, &name)).chain(others).collect::<Vec<_>>().join("\n"));
    }

    /// What the songs at these places called themselves when they were last
    /// opened or saved here.
    pub fn names(&self) -> HashMap<PathBuf, String> {
        let text = self.read(NAMES);
        let name = |l: &str| l.split_once('\t').filter(|(_, n)| !n.trim().is_empty()).map(|(p, n)| (p.into(), n.into()));
        text.lines().filter_map(name).collect()
    }
}

/// Write a device that has no settings, in one file with the sounds that only
/// this song has, if it plays any, and with whose they are; tells where.
fn write_device(dir: &Path, name: &str, d: Device, song: &Project) -> Result<PathBuf, String> {
    let mut played = Vec::new();
    mentioned(&d.patch, &mut played);
    let own = played.iter().any(|n| song.samples.get(n).is_some() && !n.starts_with(innards_song::file::FACTORY));
    let at = dir.join(format!("{name}.{}", if own { ORGAN } else { "device" }));
    if own {
        let organ = Organ { name: name.into(), words: String::new(), chain: vec![d] };
        // The wiring says of itself whose it is.
        let mut credits = Vec::new();
        packs::origins_of_sounds(song, &played, &mut credits);
        Pack { card: Card { credits, ..Default::default() }, organs: vec![organ], samples: song.samples.clone(), ..Default::default() }.save(&at)?;
    } else {
        write_text(&at, &file::save(&d.patch))?;
    }
    Ok(at)
}

/// Make knob settings the defaults of the patch.
pub fn bake(p: &mut Arc<innards_engine::Patch>, d: &Device) {
    use innards_engine::{NodeKind, Prim};
    for n in &mut Arc::make_mut(p).nodes {
        match &mut n.kind {
            NodeKind::Prim(Prim::Param(s)) => {
                if let Some(v) = d.params.get(&s.name) {
                    s.default = *v;
                }
            }
            NodeKind::Sub(c) => bake(c, d),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_engine::PatchBuilder;

    #[test]
    fn devices_keep_their_settings_and_projects_are_remembered() {
        let dir = std::env::temp_dir().join(format!("innards-lib-{}", std::process::id()));
        let lib = Library::at(&dir);
        let mut inner = PatchBuilder::new("inner");
        let x = inner.param("bite", 0.2, 0.0, 1.0);
        inner.output("out", x);
        let mut b = PatchBuilder::new("thing");
        let y = b.instance1("inner", &inner.build(), &[]);
        b.output("left", y);
        let mut d = Device::new(5, b.build());
        d.set("bite", 0.7);
        let s = lib.save_device(&d, "My / thing", &Project::default()).unwrap();
        assert_eq!(lib.devices(), std::slice::from_ref(&s));
        let back = Device::new(6, lib.load_device(&s).unwrap());
        assert_eq!((back.name.as_str(), back.param("bite")), ("My - thing", Some(0.7)));
        assert_eq!(d.patch.name, "thing");
        assert_eq!(lib.in_the_way(" my / Thing "), Some(s));
        assert!(lib.in_the_way("thing").is_none() && lib.in_the_way("").is_none());
        assert_eq!((lib.free_name("thing"), lib.free_name("My - thing")), ("thing".into(), "My - thing 2".into()));

        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::write(dir.join("a/project.ron"), "").unwrap();
        lib.remember(&dir.join("a"), "A new\tname");
        lib.remember(&dir.join("gone"), "Gone");
        assert_eq!(lib.names()[&dir.join("a")], "A newname");
        lib.remember(&dir.join("a"), "Another");
        assert_eq!((lib.names()[&dir.join("a")].as_str(), lib.names().len()), ("Another", 2));
        assert_eq!(lib.recent(), [dir.join("a")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
