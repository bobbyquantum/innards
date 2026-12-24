//! Everything that can be added or opened, by name: stock devices, presets,
//! the user's own devices, songs, tracks.

use std::sync::OnceLock;

use innards_content::songs;
use innards_song::{TrackKind, proper_name};
use innards_ui::Icon;
use innards_ui::widgets::PaletteItem;

use crate::desk::{Desk, Place, Wish};

/// A stock device as it stands on the shelf.
#[derive(Clone, Debug)]
pub struct Product {
    pub id: &'static str,
    pub name: String,
    pub category: String,
    pub blurb: String,
    pub hue: f32,
    pub effect: bool,
    /// Name and tags.
    pub presets: Vec<(&'static str, &'static [&'static str])>,
}

static SHELF: OnceLock<Vec<Product>> = OnceLock::new();

/// All stock devices. The first call builds every one of them, which takes a
/// moment: see [`ready`].
pub fn stock() -> &'static [Product] {
    SHELF.get_or_init(|| {
        let product = |d: &'static innards_devices::DeviceDef| {
            let p = innards_devices::patch(d.id)?;
            Some(Product {
                id: d.id,
                name: p.name.clone(),
                category: p.meta.category.clone(),
                blurb: p.meta.blurb.clone(),
                hue: p.meta.hue,
                effect: !p.inputs.is_empty(),
                presets: (d.presets)().iter().map(|q| (q.name, q.tags)).collect(),
            })
        };
        innards_devices::devices().filter_map(product).collect()
    })
}

/// [`stock`] without waiting: `None` while it is being built elsewhere.
pub fn ready() -> Option<&'static [Product]> {
    static ASKED: OnceLock<()> = OnceLock::new();
    ASKED.get_or_init(|| {
        innards_host::work::spare(|| _ = stock());
    });
    SHELF.get().map(Vec::as_slice)
}

pub fn product(id: &str) -> Option<&'static Product> {
    stock().iter().find(|p| p.id == id)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// Stock device, optionally with a preset.
    Device { id: &'static str, name: &'static str, category: &'static str, preset: Option<&'static str> },
    /// Saved by the user.
    Own(crate::library::Saved),
    /// One of a pack that the user keeps.
    Organ { pack: std::path::PathBuf, i: usize, name: String, from: String },
    Demo(&'static str),
    Track { id: u64, name: String },
}

impl Entry {
    pub fn item(&self) -> PaletteItem {
        let (name, category, icon) = match self {
            Entry::Device { name, category, preset, .. } => match preset {
                Some(p) => (format!("{} ({name})", proper_name(p)), "Preset".into(), super::category_icon(category)),
                None => (name.to_string(), "Add device".into(), super::category_icon(category)),
            },
            Entry::Own(s) => (s.name.clone(), "Add my device".into(), Icon::Star),
            Entry::Organ { name, from, .. } => (name.clone(), format!("From {from}"), Icon::Organ),
            Entry::Demo(id) => (songs::find(id).map_or("", |s| s.title).into(), "Open demo".into(), Icon::Waveform),
            Entry::Track { name, .. } => (name.clone(), "Go to track".to_string(), Icon::Mixer),
        };
        let also = match self {
            Entry::Device { id, category, preset: None, .. } => format!("{} {category}", super::synonyms::of(id)),
            Entry::Demo(id) => {
                let style = songs::find(id).map_or("", |s| s.style);
                let short = if style.contains("drum & bass") || style.contains("jungle") || style.contains("neuro") { " dnb d&b" } else { "" };
                format!("{style}{short} {id}")
            }
            _ => String::new(),
        };
        PaletteItem { name, category, icon: Some(icon), also }
    }

    pub fn run(&self, desk: &mut Desk) {
        match self {
            Entry::Device { id, preset, .. } => desk.add_stock(id, *preset),
            Entry::Own(s) => desk.add_own(s),
            Entry::Organ { pack, i, .. } => desk.put_organ(pack, *i, crate::desk::Room::Free),
            Entry::Demo(id) => desk.wishes.extend(songs::find(id).map(Wish::Demo)),
            Entry::Track { id, .. } => {
                desk.select_track(*id);
                desk.go([Place::Track(*id)]);
            }
        }
    }
}

/// All stock devices and presets.
pub fn devices() -> impl Iterator<Item = Entry> {
    stock().iter().flat_map(|d| {
        let entry = |preset| Entry::Device { id: d.id, name: &d.name, category: &d.category, preset };
        std::iter::once(entry(None)).chain(d.presets.iter().map(move |q| entry(Some(q.0))))
    })
}

pub fn entries(desk: &Desk) -> Vec<Entry> {
    let open = desk.depth().len() > 1;
    let mut out: Vec<Entry> = songs::SONGS.iter().map(|s| Entry::Demo(s.id)).collect();
    if open {
        out.extend(desk.p.all_tracks().map(|t| Entry::Track { id: t.id, name: t.name.clone() }));
        out.extend(desk.library.devices().into_iter().map(Entry::Own));
        for k in desk.packs.all() {
            let organ = |(i, o): (usize, &innards_song::pack::Organ)| Entry::Organ { pack: k.path.clone(), i, name: o.name.clone(), from: k.card.name.clone() };
            out.extend(k.organs.iter().enumerate().map(organ));
        }
        out.extend(devices());
    }
    out
}

/// Whether a device can sit on this kind of track as its instrument.
pub fn wants_instrument(kind: TrackKind) -> bool {
    kind == TrackKind::Instrument
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_ui::widgets::by_another_name;

    #[test]
    fn demos_are_found_by_their_style() {
        let found = |q: &str| -> Vec<&str> {
            songs::SONGS.iter().filter(|s| by_another_name(q, &Entry::Demo(s.id).item().also).is_some()).map(|s| s.id).collect()
        };
        assert_eq!(found("drum"), ["anthem"]);
        assert_eq!(found("dnb"), ["jungle", "anthem", "neuro"]);
        assert_eq!(found("jungle"), ["jungle"]);
        assert!(found("reggae").contains(&"dub") && found("techno").contains(&"techno"));
    }
}
