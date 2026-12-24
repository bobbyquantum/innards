//! One module per view. See `docs/APP.md`.

pub mod arrange;
pub mod bench;
pub mod browser;
pub mod home;
pub mod mixer;
pub mod patch;
pub mod rack;
pub mod roll;
pub mod sample;
pub mod show;
pub mod zones;

use std::path::{Path, PathBuf};

use innards_song::{Content, TrackKind};
use innards_ui::widgets::Button;
use innards_ui::{Icon, Rect, Ui, Vec2, theme, vec2};

use crate::desk::midi_file::is_midi;
use crate::desk::{Desk, Dock, Place, Wish};

#[derive(Default)]
pub struct Views {
    pub home: home::Home,
    pub arrange: arrange::Arrange,
    pub roll: roll::Roll,
    pub sample: sample::SampleView,
    pub rack: rack::Rack,
    pub mixer: mixer::Mixer,
    pub patch: patch::PatchView,
    pub bench: bench::Bench,
    pub zones: zones::Zones,
    pub browser: browser::Browser,
}

impl Views {
    /// A place that fills the stage. What it shows may have just vanished
    /// (undo): views then draw nothing.
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, place: &Place) {
        match place {
            Place::Home => self.home.show(ui, desk, r),
            Place::Song => {}
            Place::Mixer => self.mixer.show(ui, desk, r),
            Place::Clip(id) => self.clip(ui, desk, r, *id),
            Place::Track(id) => self.rack.show(ui, desk, r, *id, true),
            Place::Patch { device, path } => self.patch.show(ui, desk, r, *device, path),
            Place::Circuit { device, path, node } => self.bench.show(ui, desk, r, *device, path, *node),
            Place::Zones { device, path, node } => self.zones.show(ui, desk, r, *device, path, *node),
            Place::Sample(name) => self.sample.show(ui, desk, r, name),
        }
    }

    fn clip(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, id: u64) {
        match desk.p.clip(id).map(|c| matches!(c.1.content, Content::Audio(_))) {
            Some(true) => self.sample.show_clip(ui, desk, r, id),
            Some(false) => self.roll.show(ui, desk, r, id),
            None => {}
        }
    }

    fn dock_clip(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, head: Rect, id: u64) {
        match desk.p.clip(id).map(|c| matches!(c.1.content, Content::Audio(_))) {
            Some(false) => self.roll.dock(ui, desk, r, head, id),
            _ => self.clip(ui, desk, r, id),
        }
    }

    /// The dock under the arrangement; `head` is free space beside the tabs
    /// for the view's own controls.
    pub fn dock(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, head: Rect) {
        ui.scope("dock", |ui| match desk.dock {
            Dock::Devices => match desk.sel.track {
                Some(t) => {
                    self.rack.head(ui, desk, head, t);
                    self.rack.show(ui, desk, r, t, false);
                }
                None if desk.p.tracks.is_empty() => hint(ui, r, "The instrument and effects of a track will be here."),
                None => hint(ui, r, "Select a track to see its instrument and effects."),
            },
            Dock::Clip => match clip_shown(desk) {
                Some(c) => self.dock_clip(ui, desk, r, head, c),
                None => no_clip(ui, desk, r),
            },
            Dock::Mixer => self.mixer.show(ui, desk, r),
        });
    }

    /// The current view has something to let go of before Esc goes up.
    pub fn wants_escape(&self, desk: &Desk) -> bool {
        match desk.place() {
            Place::Clip(id) => match desk.p.clip(*id).map(|c| &c.1.content) {
                Some(Content::Audio(_)) => self.sample.wants_escape(),
                _ => self.roll.wants_escape(),
            },
            Place::Sample(_) => self.sample.wants_escape(),
            Place::Patch { .. } => self.patch.wants_escape(),
            Place::Circuit { .. } => self.bench.wants_escape(),
            Place::Zones { .. } => self.zones.wants_escape(),
            Place::Track(_) => self.rack.wants_escape(),
            Place::Mixer => self.mixer.wants_escape(),
            Place::Song => self.rack.wants_escape() || self.mixer.busy(),
            _ => false,
        }
    }

    /// Files from outside: dropped `at` a place in the window, or handed over
    /// by the system, which means no place.
    pub fn files_dropped(&mut self, desk: &mut Desk, files: &[PathBuf], at: Option<Vec2>) {
        let mut here = Vec::new();
        for f in files {
            if innards_song::pack::is_pack(f) {
                desk.arrived.push_back(f.clone());
                continue;
            }
            match crate::handover::come_in(f) {
                Ok(f) => here.push(f),
                Err(e) => desk.complain(format!("Can't open {}: {e}", crate::desk::shown(f))),
            }
        }
        if here.is_empty() {
            return;
        }
        let files = &here[..];
        let home = desk.depth().len() < 2;
        // Songs are single files, so somebody may well drop one on another.
        if let Some(f) = files.iter().find(|f| innards_song::file::is_song(f)) {
            leave_out(desk, f, files.len() - 1);
            // Somebody wants to get back to it. It goes on as it is.
            if at.is_none() && desk.is_open(f) {
                if home {
                    desk.go([]);
                }
                return;
            }
            // Asks first if there is unsaved work.
            return desk.wishes.push(Wish::File(f.clone()));
        }
        // A song of its own, unless it is dropped on one.
        if let Some(f) = files.iter().find(|f| is_midi(f)).filter(|_| home || at.is_none()) {
            leave_out(desk, f, files.len() - 1);
            return desk.wishes.push(Wish::File(f.clone()));
        }
        if home {
            if desk.has_song() {
                desk.go([]);
            } else {
                desk.new_song();
            }
        }
        let (track, mut tick) = at.and_then(|at| self.arrange.at(desk, at)).unwrap_or((desk.sel.track, desk.cursor));
        for f in files {
            if is_midi(f) {
                desk.import_midi(f, tick);
                continue;
            }
            let clip = desk.import(f, track, tick);
            // Several files on one track follow each other.
            if let Some((t, c)) = clip.and_then(|c| desk.p.clip(c))
                && Some(t.id) == track
            {
                tick = c.end();
            }
        }
    }
}

fn leave_out(desk: &mut Desk, this: &Path, others: usize) {
    let left = match others {
        0 => return,
        1 => "the other file was".to_string(),
        n => format!("the other {n} files were"),
    };
    desk.notice(format!("One song at a time: this is about {}, {left} left out", crate::desk::title_of(this)));
}

/// What the clip tab is about: a selected clip, best on the selected track,
/// or else one of that track.
fn clip_shown(desk: &Desk) -> Option<u64> {
    let picked = |c: &&u64| desk.p.clip(**c).is_some_and(|c| Some(c.0.id) == desk.sel.track);
    let clips = &desk.sel.clips;
    clips.iter().find(picked).copied().or_else(|| clip_here(desk)).or_else(|| clips.first().copied().filter(|_| desk.sel.track.is_none()))
}

/// Nothing to edit yet: make something.
fn no_clip(ui: &mut Ui, desk: &mut Desk, r: Rect) {
    let writes = desk.sel.track.and_then(|t| desk.p.track(t)).is_some_and(|t| t.kind == TrackKind::Instrument);
    if !writes {
        return hint(ui, r, "Select a clip to edit it here.");
    }
    hint(ui, r.translate(vec2(0.0, -14.0)), "This track has no notes yet.");
    let b = Button::new("Write notes").primary().with_icon(Icon::Pencil).tip("New clip", "Puts an empty clip at the cursor and opens it here.");
    let at = Rect::from_center(r.center() + vec2(0.0, 26.0), b.width(ui, theme::H_CONTROL), theme::H_CONTROL);
    if b.show(ui, at).clicked {
        arrange::new_clip(desk);
    }
}

/// The clip of the selected track that plays now, or is the next to.
fn clip_here(desk: &Desk) -> Option<u64> {
    let (t, now) = (desk.p.track(desk.sel.track?)?, desk.now());
    let ahead = t.clips.iter().filter(|c| c.end() as f64 > now);
    ahead.min_by_key(|c| c.start).or(t.clips.last()).map(|c| c.id)
}

/// One quiet sentence where something could be.
pub fn hint(ui: &mut Ui, r: Rect, text: &str) {
    ui.p.icon(Icon::Info, r.center() - vec2(0.0, 16.0), 18.0, theme::BONE_FAINT);
    let line = r.translate(vec2(0.0, 10.0));
    ui.p.text_in(line, innards_ui::Align::Center, text, &theme::body().color(theme::BONE_DIM));
}
