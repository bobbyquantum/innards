//! Pieces that several views share.

pub mod bounce;
pub mod catalogue;
pub mod drums;
pub mod ear;
pub mod groups;
pub mod hand;
pub mod bust;
pub mod head;
pub mod jobs;
pub mod lanes;
pub mod links;
pub mod looks;
pub mod miniature;
pub mod nodeface;
pub mod payload;
pub mod peaks;
pub mod pick;
pub mod schematic;
pub mod plate;
pub mod probes;
pub mod spares;
pub mod supply;
pub mod synonyms;
pub mod thumb;
pub mod travel;
pub mod xray;
pub mod zones;

use innards_song::{MASTER, Track, TrackKind};
use innards_ui::theme::{self, Hue, NEUTRAL};
use innards_ui::{Align, Icon, Rect, TextStyle, Ui, rect};

use crate::desk::{Desk, Place};

/// Go deeper into the thing drawn at `r` (local coordinates): the new view
/// grows out of it.
pub fn dive(ui: &Ui, desk: &mut Desk, to: Place, r: Rect) {
    desk.dive_from = Some(ui.p.to_window().apply_rect(r));
    desk.dive(to);
}

/// Hue of a track; the master belongs to none.
pub fn hue_of(t: &Track) -> Hue {
    if t.id == MASTER { NEUTRAL } else { theme::hue(t.hue) }
}

/// A name in a narrow place. Rather than cut it off it is made smaller, down
/// to what can still be read, or broken into two lines.
pub fn tight_name(ui: &mut Ui, r: Rect, name: &str, style: &TextStyle) {
    const LEAST: f32 = 10.0;
    let mut st = *style;
    while ui.p.text_width(name, &st) > r.w && st.size > LEAST {
        st = st.size((st.size - 0.5).max(LEAST));
    }
    if ui.p.text_width(name, &st) <= r.w {
        ui.p.text_in(r, Align::Left, name, &st);
        return;
    }
    let lines = ui.p.wrap(name, &st, r.w);
    let h = LEAST + 1.0;
    if lines.len() < 2 || r.h < 2.0 * h {
        // One long word, or too low for two.
        ui.p.text_in(r, Align::Left, name, &st);
        return;
    }
    let top = r.center().y - h;
    ui.p.text_in(rect(r.x, top, r.w, h), Align::Left, &lines[0], &st);
    ui.p.text_in(rect(r.x, top + h, r.w, h), Align::Left, &lines[1..].join(" "), &st);
}

/// The hue of the track a place belongs to.
pub fn place_hue(desk: &Desk, place: &Place) -> Hue {
    let track = match place {
        Place::Clip(c) => desk.p.clip(*c).map(|c| c.0),
        Place::Track(t) => desk.p.track(*t),
        Place::Patch { device, .. } | Place::Circuit { device, .. } | Place::Zones { device, .. } => desk.p.device(*device).map(|d| d.0),
        _ => None,
    };
    track.map_or(NEUTRAL, |t| hue_of(t))
}

/// Knobs that ask for the key of the song: named so, with a choice for each.
pub fn asks_for_key(s: &innards_engine::ParamSpec) -> bool {
    match s.name.as_str() {
        "key" => s.choices.len() == 12,
        "scale" => s.choices.len() == innards_song::SCALES.len(),
        _ => false,
    }
}

/// Set a device up for a song: the preset, and the song's key where the
/// device wants to know it and the preset has no wish of its own.
pub fn dress(d: &mut innards_song::Device, preset: Option<&innards_devices::Preset>, key: innards_song::Key) {
    if let Some(p) = preset {
        innards_content::compose::apply(d, p);
    }
    for s in d.param_specs().iter().filter(|s| asks_for_key(s)) {
        let v = if s.name == "key" { key.root } else { key.scale };
        d.params.entry(s.name.clone()).or_insert(v as f32);
    }
}

/// A setting that listens to a side chain needs one: the drums, unless a track
/// was chosen. Without it such a setting would do nothing at all.
pub fn listen(p: &mut innards_song::Project, id: u64) {
    let Some((track, d)) = p.device(id) else { return };
    if d.sidechain.is_some() || !d.has_sidechain() || d.params.get("sidechain").is_none_or(|v| *v < 0.5) {
        return;
    }
    let me = track.id;
    let drums = p.tracks.iter().find(|t| {
        let kit = t.instrument.as_ref().is_some_and(|d| d.patch.meta.category == "drums");
        // It must not listen to us in turn.
        kit && t.id != me && t.devices().all(|d| d.sidechain != Some(me))
    });
    let drums = drums.map(|t| t.id);
    if let Some(d) = p.device_mut(id) {
        d.sidechain = drums;
    }
}

/// Space in an empty search is not a word but the wish to hear the song, as
/// everywhere else.
pub fn space_plays(desk: &mut Desk, query: &mut String) {
    if !query.is_empty() && query.trim().is_empty() {
        query.clear();
        desk.toggle_play();
    }
}

/// What people call a sample: factory sounds are files in folders, but read
/// as names; the user's own keep their spelling.
pub fn sample_name(name: &str) -> String {
    let last = name.rsplit('/').next().unwrap_or(name);
    if name.starts_with(innards_song::file::FACTORY) { innards_song::proper_name(last) } else { last.into() }
}

/// A name as a title: it begins with a capital, whoever wrote it.
pub fn title(name: &str) -> String {
    let mut c = name.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// A stock circuit's name as everything else is written: "Diode Clipper" is
/// a "Diode clipper", but "RC Low-Pass" stays an "RC low-pass".
pub fn sentence(name: &str) -> String {
    let word = |w: &str| {
        let mut c = w.chars();
        let plain = c.next().is_some_and(char::is_uppercase) && w.len() > 1 && c.all(|c| !c.is_uppercase());
        if plain { w.to_lowercase() } else { w.to_string() }
    };
    let words = name.split_inclusive([' ', '-']).enumerate();
    words.map(|(i, w)| if i == 0 || w.trim_end_matches([' ', '-']).len() < 2 { w.to_string() } else { word(w) }).collect()
}

pub fn place_name(desk: &Desk, place: &Place) -> String {
    let device = |d: &u64| desk.p.device(*d).map(|d| d.1);
    match place {
        Place::Home => "Home".into(),
        Place::Song => "Song".into(),
        Place::Mixer => "Mixer".into(),
        Place::Clip(c) => desk.p.clip(*c).map_or(String::new(), |c| c.1.name.clone()),
        Place::Track(t) => desk.p.track(*t).map_or(String::new(), |t| t.name.clone()),
        Place::Patch { device: d, path } => match path.split_last() {
            None => device(d).map_or(String::new(), |d| title(&d.name)),
            Some((last, up)) => node_label(desk, *d, up, *last),
        },
        Place::Circuit { device: d, path, node } => node_label(desk, *d, path, *node),
        Place::Zones { .. } => "Sounds on the keys".into(),
        Place::Sample(s) => sample_name(s),
    }
}

fn node_label(desk: &Desk, device: u64, path: &[innards_engine::NodeId], node: innards_engine::NodeId) -> String {
    let patch = desk.p.device(device).and_then(|d| innards_engine::patch_at(&d.1.patch, path));
    patch.and_then(|p| p.node(node)).map_or(String::new(), |n| innards_song::proper_name(&n.label))
}

pub fn place_icon(desk: &Desk, place: &Place) -> Icon {
    match place {
        Place::Home => Icon::Menu,
        Place::Song => Icon::Synth,
        Place::Mixer => Icon::Mixer,
        Place::Clip(c) if desk.p.clip(*c).is_some_and(|c| c.1.notes().is_none()) => Icon::Waveform,
        Place::Clip(_) => Icon::Piano,
        Place::Track(_) => Icon::Fx,
        Place::Patch { .. } => Icon::Cable,
        Place::Circuit { .. } => Icon::Circuit,
        Place::Zones { .. } => Icon::Piano,
        Place::Sample(_) => Icon::Waveform,
    }
}

pub fn track_icon(t: &Track) -> Icon {
    match t.kind {
        TrackKind::Instrument => t.instrument.as_ref().map_or(Icon::Piano, |d| patch_icon(&d.patch)),
        TrackKind::Audio => Icon::Waveform,
        TrackKind::Bus => Icon::Mixer,
    }
}

/// What an instrument looks like. A sampler looks like what was sampled.
pub fn patch_icon(p: &innards_engine::Patch) -> Icon {
    let kinds = [
        ("choir", "voice"),
        ("vocal", "voice"),
        ("voice", "voice"),
        ("guitar", "guitar"),
        ("string", "strings"),
        ("brass", "brass"),
        ("upright", "bass"),
        ("flute", "winds"),
    ];
    let category = p.meta.category.as_str();
    let name = p.name.to_lowercase();
    let sampled = kinds.iter().find(|k| category == "sampler" && name.contains(k.0));
    category_icon(sampled.map_or(category, |k| k.1))
}

/// Icon for a device category as in `Meta::category`.
pub fn category_icon(category: &str) -> Icon {
    match category {
        "drums" => Icon::Drum,
        "sampler" => Icon::Sampler,
        "keys" => Icon::Piano,
        "acoustic" | "physical" => Icon::Sine,
        "voice" | "vocal" => Icon::Voice,
        "strings" => Icon::Strings,
        "guitar" => Icon::Guitar,
        "brass" => Icon::Brass,
        "winds" => Icon::Winds,
        "bells" => Icon::Bell,
        "mallets" => Icon::Mallets,
        "circuit" => Icon::Circuit,
        "synth" => Icon::Synth,
        "bass" => Icon::Bass,
        "eq" | "filter" => Icon::Fader,
        "dynamics" => Icon::Envelope,
        "amps" => Icon::Speaker,
        "colour" | "distortion" => Icon::Diode,
        "delay" => Icon::Steps,
        "reverb" => Icon::Layers,
        "movement" => Icon::Sine,
        "pitch" => Icon::Note,
        "performance" => Icon::Pads,
        "spectral" => Icon::Waveform,
        "mixing" => Icon::Mixer,
        "utility" => Icon::Knob,
        _ => Icon::Fx,
    }
}

/// On an end of something chosen that a finger can pull.
pub fn pull_tab(p: &mut innards_ui::Painter, at: innards_ui::Vec2, height: f32) {
    let r = Rect::from_center(at, 5.0, (height * 0.45).clamp(8.0, 24.0));
    p.plate(r, 2.5, theme::BONE, 1.0, theme::FILM);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circuits_are_named_like_everything_else() {
        let names = ["Diode Clipper", "RC Low-Pass", "OTA Two-Pole", "Bridged-T Kick", "FET Compressor, Stereo Pair", "Snare"];
        let read = names.map(sentence);
        assert_eq!(read, ["Diode clipper", "RC low-pass", "OTA two-pole", "Bridged-T kick", "FET compressor, stereo pair", "Snare"]);
        assert_eq!((title("strum, close to the amp"), title("")), ("Strum, close to the amp".into(), String::new()));
    }
}
