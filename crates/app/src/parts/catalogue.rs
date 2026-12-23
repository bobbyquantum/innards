//! Everything that can be added or opened, by name: stock devices, presets,
//! the user's own devices, songs, tracks.

use innards_content::songs;
use innards_song::TrackKind;
use innards_ui::Icon;
use innards_ui::widgets::PaletteItem;

use crate::desk::{Desk, Place};

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// Stock device, optionally with a preset.
    Device { id: &'static str, name: String, category: String, preset: Option<&'static str> },
    Demo(&'static str),
    Track { id: u64, name: String },
}

impl Entry {
    pub fn item(&self) -> PaletteItem {
        let (name, category, icon) = match self {
            Entry::Device { name, category, preset, .. } => match preset {
                Some(p) => (format!("{p} ({name})"), "Preset".into(), super::category_icon(category)),
                None => (name.clone(), "Add device".into(), super::category_icon(category)),
            },
            Entry::Demo(id) => (songs::find(id).map_or("", |s| s.title).into(), "Open demo".into(), Icon::Waveform),
            Entry::Track { name, .. } => (name.clone(), "Go to track".to_string(), Icon::Mixer),
        };
        PaletteItem { name, category, icon: Some(icon) }
    }

    pub fn run(&self, desk: &mut Desk) {
        match self {
            Entry::Device { id, preset, .. } => desk.add_stock(id, *preset),
            Entry::Demo(id) => {
                if let Some(s) = songs::find(id) {
                    desk.open_demo(s, true);
                }
            }
            Entry::Track { id, .. } => {
                desk.select_track(*id);
                desk.go([Place::Track(*id)]);
            }
        }
    }
}

/// All stock devices and presets.
pub fn devices() -> Vec<Entry> {
    let mut out = Vec::new();
    for d in innards_devices::devices() {
        let Some(p) = innards_devices::patch(d.id) else { continue };
        let entry = |preset| Entry::Device { id: d.id, name: p.name.clone(), category: p.meta.category.clone(), preset };
        out.push(entry(None));
        out.extend((d.presets)().into_iter().map(|q| entry(Some(q.name))));
    }
    out
}

pub fn entries(desk: &Desk) -> Vec<Entry> {
    let open = desk.depth().len() > 1;
    let mut out: Vec<Entry> = songs::SONGS.iter().map(|s| Entry::Demo(s.id)).collect();
    if open {
        out.extend(desk.p.all_tracks().map(|t| Entry::Track { id: t.id, name: t.name.clone() }));
        out.extend(devices());
    }
    out
}

/// Whether a device can sit on this kind of track as its instrument.
pub fn wants_instrument(kind: TrackKind) -> bool {
    kind == TrackKind::Instrument
}
