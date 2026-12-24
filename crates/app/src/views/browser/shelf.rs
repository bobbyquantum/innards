//! What the browser lists: rows for the chosen section, or for everything
//! that a search finds. Made only when something about it changes.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use innards_content::factory;
use innards_content::songs::Song;

use crate::library::Saved;
use crate::packs::Kept;
use crate::parts::catalogue::Product;
use crate::parts::synonyms;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Section {
    #[default]
    Instruments,
    Effects,
    Mine,
    Packs,
    Samples,
    Files,
    Demos,
}

impl Section {
    pub const ALL: [Self; 7] = [Self::Instruments, Self::Effects, Self::Mine, Self::Packs, Self::Samples, Self::Files, Self::Demos];
    /// Browsers show no folders: files come in through the page.
    pub const SHOWN: &'static [Self] =
        if innards_host::WEB { &[Self::Instruments, Self::Effects, Self::Mine, Self::Packs, Self::Samples, Self::Demos] } else { &Self::ALL };

    pub fn name(self) -> &'static str {
        match self {
            Self::Instruments => "Instruments",
            Self::Effects => "Effects",
            Self::Mine => "Mine",
            Self::Packs => "Packs",
            Self::Samples => "Samples",
            Self::Files => "Files",
            Self::Demos => "Demos",
        }
    }
}

/// Something that can be chosen, heard or added.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Thing {
    Device { id: &'static str, preset: Option<&'static str> },
    Own { name: String, path: PathBuf },
    /// By its name in the pool, with `factory/` if it is one of those.
    Sample(String),
    File(PathBuf),
    Folder(PathBuf),
    Demo(&'static str),
    Pack(PathBuf),
    /// An instrument or effect of a pack, by its number there.
    Organ { pack: PathBuf, i: usize },
    /// A sound of a pack.
    Packed { pack: PathBuf, name: String },
}

impl Thing {
    /// How favourites are written down; only some things can be one.
    pub fn mark(&self) -> Option<String> {
        match self {
            Self::Device { id, preset: None } => Some(format!("device {id}")),
            Self::Device { id, preset: Some(p) } => Some(format!("preset {id}/{p}")),
            Self::Sample(s) if s.starts_with(innards_song::file::FACTORY) => Some(format!("sample {s}")),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// With the number of things below, and whether more could be shown.
    Heading { text: String, count: usize, more: Option<Section> },
    Thing { thing: Thing, text: String, detail: String, depth: usize, expanded: Option<bool>, hue: Option<f32> },
    /// One quiet sentence.
    Note(String),
}

/// Everything there is to list from.
pub struct Stock<'a> {
    /// `None` while still being made.
    pub products: Option<&'a [Product]>,
    pub own: &'a [Saved],
    pub packs: &'a [Arc<Kept>],
    /// Samples of the open song that aren't factory ones.
    pub pool: Vec<String>,
    /// Folders and WAV files in the open folder.
    pub folders: &'a [PathBuf],
    pub files: &'a [PathBuf],
    pub songs: &'static [Song],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub query: String,
    pub section: Section,
    pub category: Option<String>,
    pub tag: Option<String>,
    pub favourites: bool,
    /// Unfolded devices.
    pub open: HashSet<&'static str>,
    /// Folded packs.
    pub folded: HashSet<PathBuf>,
    /// Search sections that are listed completely.
    pub all_of: HashSet<Section>,
}

/// Rows per section while searching.
const FEW: usize = 8;

impl Filter {
    pub fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub fn rows(&self, s: &Stock, stars: &BTreeSet<String>) -> Vec<Row> {
        let mut out = Vec::new();
        if self.searching() {
            self.search(s, stars, &mut out);
            if out.is_empty() {
                out.push(Row::Note(format!("Nothing is called “{}”.", self.query.trim())));
            }
            return out;
        }
        match self.section {
            Section::Instruments | Section::Effects => self.devices(s, stars, &mut out),
            Section::Mine => self.mine(s, stars, &mut out),
            Section::Packs => self.packs(s, &mut out),
            Section::Samples => self.samples(s, stars, &mut out),
            Section::Files => files(s, &mut out),
            Section::Demos => {
                out.extend(s.songs.iter().map(demo));
                if out.is_empty() {
                    out.push(Row::Note("There are no demo songs in this version.".into()));
                }
            }
        }
        out
    }

    fn devices(&self, s: &Stock, stars: &BTreeSet<String>, out: &mut Vec<Row>) {
        let Some(all) = s.products else {
            return out.push(Row::Note("Building the devices…".into()));
        };
        let effect = self.section == Section::Effects;
        let mut groups: BTreeMap<&str, Vec<&Product>> = BTreeMap::new();
        for p in all.iter().filter(|p| p.effect == effect) {
            if self.category.as_ref().is_none_or(|c| *c == p.category) {
                groups.entry(&p.category).or_default().push(p);
            }
        }
        for (category, products) in groups {
            let head = out.len();
            let mut count = 0;
            for p in products {
                let starred = |q: Option<&'static str>| star(stars, &Thing::Device { id: p.id, preset: q });
                let fits = |q: &(&'static str, &[&str])| {
                    self.tag.as_ref().is_none_or(|t| q.1.contains(&t.as_str()))
                        && (!self.favourites || starred(None) || starred(Some(q.0)))
                };
                // Filters on presets unfold what has any.
                let narrow = self.tag.is_some() || self.favourites && !starred(None);
                if narrow && !p.presets.iter().any(fits) {
                    continue;
                }
                let open = narrow || self.open.contains(p.id);
                out.push(product(p, (!p.presets.is_empty()).then_some(open)));
                count += 1;
                if open {
                    out.extend(p.presets.iter().filter(|q| fits(q)).map(|q| preset(p, q, 1)));
                }
            }
            if count > 0 && self.category.is_none() {
                out.insert(head, Row::Heading { text: category.into(), count, more: None });
            }
        }
        if out.is_empty() {
            let text = if self.favourites { "Nothing here has a star yet." } else { "Nothing fits these filters." };
            out.push(Row::Note(text.into()));
        }
    }

    fn mine(&self, s: &Stock, stars: &BTreeSet<String>, out: &mut Vec<Row>) {
        out.push(Row::Heading { text: "Saved devices".into(), count: s.own.len(), more: None });
        out.extend(s.own.iter().map(own));
        if s.own.is_empty() {
            out.push(Row::Note("Devices you change and save appear here.".into()));
        }
        let mut liked = Vec::new();
        for p in s.products.unwrap_or_default() {
            if star(stars, &Thing::Device { id: p.id, preset: None }) {
                liked.push(product(p, None));
            }
            let mine = p.presets.iter().filter(|q| star(stars, &Thing::Device { id: p.id, preset: Some(q.0) }));
            liked.extend(mine.map(|q| found_preset(p, q)));
        }
        liked.extend(factory::recipes().map(sample).filter(|r| matches!(r, Row::Thing { thing, .. } if star(stars, thing))));
        out.push(Row::Heading { text: "Favourites".into(), count: liked.len(), more: None });
        if liked.is_empty() {
            out.push(Row::Note("Click a star to find something again here.".into()));
        }
        out.extend(liked);
    }

    fn packs(&self, s: &Stock, out: &mut Vec<Row>) {
        for k in s.packs {
            let open = !self.folded.contains(&k.path);
            out.push(pack(k, Some(open)));
            if open {
                out.extend((0..k.organs.len()).map(|i| organ(k, i, 1)));
                out.extend(k.sounds.iter().map(|n| packed(k, n, 1)));
            }
        }
        if s.packs.is_empty() {
            out.push(Row::Note("Packs that you keep appear here.".into()));
        }
    }

    fn samples(&self, s: &Stock, stars: &BTreeSet<String>, out: &mut Vec<Row>) {
        if self.tag.is_none() && !self.favourites {
            if !s.pool.is_empty() {
                out.push(Row::Heading { text: "In this song".into(), count: s.pool.len(), more: None });
            }
            out.extend(s.pool.iter().map(|n| pool_sample(n)));
        }
        let mut groups: BTreeMap<&str, Vec<Row>> = BTreeMap::new();
        for r in factory::recipes() {
            let thing = Thing::Sample(format!("{}{}", innards_song::file::FACTORY, r.name));
            let fits = self.tag.as_ref().is_none_or(|t| r.tags.contains(&t.as_str()));
            if fits && (!self.favourites || star(stars, &thing)) {
                let group = r.name.rsplit_once('/').map_or("other", |g| g.0);
                groups.entry(group).or_default().push(sample(r));
            }
        }
        for (g, rows) in groups {
            out.push(Row::Heading { text: innards_song::proper_name(&g.replace('/', ", ")), count: rows.len(), more: None });
            out.extend(rows);
        }
        if out.is_empty() {
            let filtered = self.tag.is_some() || self.favourites;
            let text = if filtered { "Nothing fits these filters." } else { "Drop a WAV file on the song to bring in your own." };
            out.push(Row::Note(text.into()));
        }
    }

    /// Things with every word of the query, best names first.
    fn search(&self, s: &Stock, stars: &BTreeSet<String>, out: &mut Vec<Row>) {
        let words: Vec<String> = self.query.split_whitespace().map(str::to_lowercase).collect();
        let score = |name: &str, about: &str, thing: &Thing| {
            let (name, about) = (name.to_lowercase(), about.to_lowercase());
            // Devices before the presets that are called alike.
            let (device, also) = match thing {
                Thing::Device { id, preset } => (preset.is_none(), synonyms::of(id)),
                _ => (false, ""),
            };
            let mut sum = if star(stars, thing) { 3 } else { 0 };
            for w in &words {
                let named = match name.find(w.as_str()) {
                    Some(0) if name == *w => 18,
                    Some(0) => 12,
                    Some(i) if name[..i].ends_with(|c: char| !c.is_alphanumeric()) => 9,
                    Some(_) => 5,
                    None => 0,
                };
                let called = match (synonyms::fit(also, w), device) {
                    (2, true) => 13,
                    (1, true) => 7,
                    (n, _) => n,
                };
                // What it is comes first in `about`.
                let told = match about.split(' ').any(|a| a == w) {
                    true if device && about.starts_with(w.as_str()) => 19,
                    true => 3,
                    false if about.contains(w.as_str()) => 2,
                    false => 0,
                };
                match named.max(called).max(told) + if device && named > 5 { 2 } else { 0 } {
                    0 => return None,
                    n => sum += n,
                }
            }
            Some(sum)
        };
        let mut found: BTreeMap<usize, Vec<(i32, Row)>> = BTreeMap::new();
        let mut add = |section: Section, name: &str, about: &str, row: Row| {
            let Row::Thing { thing, .. } = &row else { return };
            if let Some(n) = score(name, about, thing) {
                found.entry(section as usize).or_default().push((n, row));
            }
        };
        for p in s.products.unwrap_or_default() {
            let section = if p.effect { Section::Effects } else { Section::Instruments };
            add(section, &p.name, &format!("{} {}", p.category, p.blurb), product(p, None));
            for q in &p.presets {
                add(section, q.0, &format!("{} {} {}", p.name, p.category, q.1.join(" ")), found_preset(p, q));
            }
        }
        for d in s.own {
            add(Section::Mine, &d.name, "", own(d));
        }
        for k in s.packs {
            add(Section::Packs, &k.card.name, &k.card.maker, pack(k, None));
            for (i, o) in k.organs.iter().enumerate() {
                let kind = o.chain.first().map_or("", |d| &d.patch.meta.category);
                add(Section::Packs, &o.name, &format!("{kind} {} {} {}", k.card.name, k.card.maker, o.words), found_in_pack(k, organ(k, i, 0)));
            }
            for n in &k.sounds {
                add(Section::Packs, n, &format!("{} {}", k.card.name, k.card.maker), found_in_pack(k, packed(k, n, 0)));
            }
        }
        for n in &s.pool {
            add(Section::Samples, n, "", pool_sample(n));
        }
        for r in factory::recipes() {
            add(Section::Samples, r.name, &r.tags.join(" "), found_sample(r));
        }
        for f in s.files {
            add(Section::Files, &file_name(f), "", file(f));
        }
        for d in s.songs {
            add(Section::Demos, d.title, &format!("{} {}", d.style, d.blurb), demo(d));
        }
        // What fits best is on top, whatever kind it is.
        let mut found: Vec<_> = found.into_iter().collect();
        for (_, hits) in &mut found {
            hits.sort_by_key(|h| -h.0);
        }
        found.sort_by_key(|(_, hits)| hits.first().map_or(0, |h| -h.0));
        for (section, hits) in found {
            let section = Section::ALL[section];
            let few = !self.all_of.contains(&section) && hits.len() > FEW + 1;
            let more = few.then_some(section);
            out.push(Row::Heading { text: section.name().into(), count: hits.len(), more });
            let n = if few { FEW } else { hits.len() };
            out.extend(hits.into_iter().take(n).map(|h| h.1));
        }
    }
}

fn star(stars: &BTreeSet<String>, t: &Thing) -> bool {
    t.mark().is_some_and(|m| stars.contains(&m))
}

fn product(p: &Product, expanded: Option<bool>) -> Row {
    let thing = Thing::Device { id: p.id, preset: None };
    let detail = if expanded.is_some() { p.presets.len().to_string() } else { p.category.clone() };
    Row::Thing { thing, text: p.name.clone(), detail, depth: 0, expanded, hue: Some(p.hue) }
}

fn preset(p: &Product, q: &(&'static str, &'static [&'static str]), depth: usize) -> Row {
    let thing = Thing::Device { id: p.id, preset: Some(q.0) };
    let detail = q.1.first().map_or(String::new(), |t| t.to_string());
    Row::Thing { thing, text: innards_song::proper_name(q.0), detail, depth, expanded: None, hue: Some(p.hue) }
}

/// A preset outside of its device: says which one it belongs to.
fn found_preset(p: &Product, q: &(&'static str, &'static [&'static str])) -> Row {
    match preset(p, q, 0) {
        Row::Thing { thing, text, depth, expanded, hue, .. } => {
            Row::Thing { thing, text, detail: p.name.clone(), depth, expanded, hue }
        }
        other => other,
    }
}

fn own(s: &Saved) -> Row {
    let thing = Thing::Own { name: s.name.clone(), path: s.path.clone() };
    Row::Thing { thing, text: s.name.clone(), detail: String::new(), depth: 0, expanded: None, hue: None }
}

fn pack(k: &Kept, expanded: Option<bool>) -> Row {
    let thing = Thing::Pack(k.path.clone());
    Row::Thing { thing, text: k.card.name.clone(), detail: k.card.maker.clone(), depth: 0, expanded, hue: Some(k.card.hue) }
}

fn organ(k: &Kept, i: usize, depth: usize) -> Row {
    let o = &k.organs[i];
    let device = o.chain.first();
    let detail = match o.chain.len() {
        0 | 1 => device.map_or(String::new(), |d| d.patch.meta.category.clone()),
        2 => "with an effect".into(),
        n => format!("with {} effects", n - 1),
    };
    let hue = device.map(|d| d.patch.meta.hue);
    Row::Thing { thing: Thing::Organ { pack: k.path.clone(), i }, text: o.name.clone(), detail, depth, expanded: None, hue }
}

fn packed(k: &Kept, name: &str, depth: usize) -> Row {
    let thing = Thing::Packed { pack: k.path.clone(), name: name.into() };
    Row::Thing { thing, text: crate::parts::sample_name(name), detail: String::new(), depth, expanded: None, hue: Some(k.card.hue) }
}

/// Outside of its pack: says which one it is from.
fn found_in_pack(k: &Kept, r: Row) -> Row {
    match r {
        Row::Thing { thing, text, depth, expanded, hue, .. } => Row::Thing { thing, text, detail: k.card.name.clone(), depth, expanded, hue },
        other => other,
    }
}

fn sample(r: &factory::Recipe) -> Row {
    let thing = Thing::Sample(format!("{}{}", innards_song::file::FACTORY, r.name));
    let text = innards_song::proper_name(r.name.rsplit('/').next().unwrap_or(r.name));
    // What the heading doesn't say already.
    let new = r.tags.iter().find(|t| !r.name.contains(t.trim_end_matches('s')));
    let detail = new.map_or(String::new(), |t| t.to_string());
    Row::Thing { thing, text, detail, depth: 0, expanded: None, hue: None }
}

/// Outside of its group: says which one it is from.
fn found_sample(r: &factory::Recipe) -> Row {
    match sample(r) {
        Row::Thing { thing, text, depth, expanded, hue, .. } => {
            let detail = r.name.rsplit_once('/').map_or(String::new(), |g| innards_song::proper_name(&g.0.replace('/', ", ")));
            Row::Thing { thing, text, detail, depth, expanded, hue }
        }
        other => other,
    }
}

fn pool_sample(name: &str) -> Row {
    let thing = Thing::Sample(name.into());
    Row::Thing { thing, text: crate::parts::sample_name(name), detail: String::new(), depth: 0, expanded: None, hue: None }
}

fn demo(s: &'static Song) -> Row {
    let thing = Thing::Demo(s.id);
    Row::Thing { thing, text: s.title.into(), detail: innards_song::proper_name(s.style), depth: 0, expanded: None, hue: Some(s.hue) }
}

pub fn file_name(p: &std::path::Path) -> String {
    p.file_name().map_or(String::new(), |s| s.to_string_lossy().into())
}

fn file(p: &Path) -> Row {
    let thing = Thing::File(p.to_path_buf());
    let text = p.file_stem().map_or(String::new(), |s| s.to_string_lossy().into());
    Row::Thing { thing, text, detail: String::new(), depth: 0, expanded: None, hue: None }
}

fn files(s: &Stock, out: &mut Vec<Row>) {
    out.extend(s.folders.iter().map(|p| {
        let thing = Thing::Folder(p.clone());
        Row::Thing { thing, text: file_name(p), detail: String::new(), depth: 0, expanded: None, hue: None }
    }));
    out.extend(s.files.iter().map(|p| file(p)));
    if s.files.is_empty() {
        out.push(Row::Note("No WAV files in this folder.".into()));
    }
}

/// The most common tags, most common first.
pub fn common_tags<'a>(tags: impl Iterator<Item = &'a str>, most: usize) -> Vec<String> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for t in tags {
        *count.entry(t).or_default() += 1;
    }
    let mut v: Vec<_> = count.into_iter().collect();
    v.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    v.into_iter().take(most).map(|(t, _)| t.to_string()).collect()
}
