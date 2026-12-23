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

use std::path::PathBuf;

use innards_song::Content;
use innards_ui::{Icon, Rect, Ui, Vec2, theme};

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
                None => hint(ui, r, "Select a track to see its instrument and effects."),
            },
            Dock::Clip => match desk.sel.clips.first().copied().or_else(|| clip_here(desk)) {
                Some(c) => self.dock_clip(ui, desk, r, head, c),
                None => hint(ui, r, "Select a clip to edit it here."),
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
            Place::Track(_) => self.rack.wants_escape(),
            Place::Mixer => self.mixer.wants_escape(),
            Place::Song => self.rack.wants_escape() || self.mixer.busy(),
            _ => false,
        }
    }

    pub fn files_dropped(&mut self, desk: &mut Desk, files: &[PathBuf], at: Vec2) {
        if desk.depth().len() < 2 {
            if let Some(f) = files.iter().find(|f| f.join("project.ron").exists()) {
                // Asks first if there is unsaved work.
                return desk.wishes.push(Wish::File(f.clone()));
            }
            if desk.has_song() {
                desk.go([]);
            } else {
                desk.new_song();
            }
        }
        let (track, mut tick) = self.arrange.at(desk, at).unwrap_or((desk.sel.track, desk.cursor));
        for f in files {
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

/// The clip of the selected track that plays now, or is the next to.
fn clip_here(desk: &Desk) -> Option<u64> {
    let (t, now) = (desk.p.track(desk.sel.track?)?, desk.now());
    let ahead = t.clips.iter().filter(|c| c.end() as f64 > now);
    ahead.min_by_key(|c| c.start).or(t.clips.last()).map(|c| c.id)
}

/// One quiet sentence where something could be.
pub fn hint(ui: &mut Ui, r: Rect, text: &str) {
    ui.p.icon(Icon::Info, r.center() - innards_ui::vec2(0.0, 16.0), 18.0, theme::BONE_FAINT);
    let line = r.translate(innards_ui::vec2(0.0, 10.0));
    ui.p.text_in(line, innards_ui::Align::Center, text, &theme::body().color(theme::BONE_DIM));
}
