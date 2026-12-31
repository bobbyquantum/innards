//! Commands that work everywhere. Views declare their own.

use innards_song::TrackKind;
use innards_ui::widgets::Palette;
use innards_ui::{Command, Icon, Key, Ui};

use super::{KEEP, SHOW_KEY, Shell};
use super::dialogs::Ask;
use crate::desk::{Dock, Place, Wish};
use crate::links;

impl Shell {
    pub(super) fn commands(&mut self, ui: &mut Ui) {
        self.file_commands(ui);
        self.edit_commands(ui);
        self.transport_commands(ui);
        self.view_commands(ui);
        // Last: nobody who looks around in the palette should meet it early.
        if !innards_host::WEB && ui.command(Command::new("Quit").category("App").shortcut("cmd+q").icon(Icon::Close)) {
            self.dialogs.guard(&mut self.desk, Ask::Quit);
        }
    }

    fn file_commands(&mut self, ui: &mut Ui) {
        let file = |name| Command::new(name).category("File");
        if ui.command(file("New song").shortcut("cmd+n").icon(Icon::File)) {
            self.dialogs.guard(&mut self.desk, Ask::New);
        }
        if ui.command(file("Open…").shortcut("cmd+o").icon(Icon::Folder)) {
            self.dialogs.guard(&mut self.desk, Ask::Open(Wish::Browse));
        }
        if ui.command(file("Open a pack…").icon(Icon::Organ)) {
            self.desk.wants_pack = true;
        }
        if ui.command(file("Import MIDI file…").icon(Icon::Piano)) {
            self.dialogs.import_midi(&self.desk, ui.waker());
        }
        let app = |name| Command::new(name).category("App");
        if ui.command(app("Settings").shortcut("cmd+,").icon(Icon::Settings)) {
            self.dialogs.settings_open = true;
        }
        let sheet = if ui.is_touch() { "What fingers do" } else { "Keyboard shortcuts" };
        if ui.command(app(sheet).shortcut("?").icon(Icon::Keyboard)) {
            self.dialogs.sheet_open = true;
        }
        if ui.command(app("What's new").icon(Icon::Bell)) {
            self.desk.news.read();
        }
        if !innards_host::WEB && ui.command(app("Check for updates").icon(Icon::Bell)) {
            self.desk.check_for_updates(ui.waker());
            self.dialogs.settings_open = true;
        }
        #[cfg(not(target_family = "wasm"))]
        if self.desk.plugin.is_here() && ui.command(app("Plugin for other music programs").icon(Icon::Settings)) {
            self.dialogs.settings_open = true;
        }
        if ui.command(app("Report an issue").icon(Icon::Warning)) {
            self.desk.visit(&links::report());
        }
        if ui.command(app("innards on GitHub").icon(Icon::Export)) {
            self.desk.visit(links::HOME);
        }
        if self.desk.depth().len() < 2 {
            return;
        }
        if ui.command(file("Save").shortcut("cmd+s").icon(Icon::Save)) {
            self.dialogs.save(&mut self.desk, ui.waker());
        }
        if ui.command(file("Save as…").shortcut("cmd+shift+s").icon(Icon::Save)) {
            self.dialogs.save_as(&self.desk, ui.waker());
        }
        if ui.command(file("About this song").icon(Icon::Info)) {
            self.about.open = true;
        }
        if innards_host::WEB && ui.command(file("Download song").icon(Icon::Export)) {
            crate::handover::download_song(&mut self.desk);
        }
        #[cfg(target_family = "wasm")]
        if ui.command(app("Microphone check").icon(Icon::Info)) {
            self.check.open = true;
        }
        if ui.command(file("Export audio…").shortcut("cmd+e").icon(Icon::Export)) {
            self.dialogs.export_open = true;
        }
        if ui.command(file("Make a pack…").icon(Icon::Organ)) {
            self.desk.giving = Some(crate::desk::Giving::Several);
        }
        if ui.command(file("Export MIDI file…").icon(Icon::Piano)) {
            self.dialogs.export_midi(&self.desk, ui.waker());
        }
        if ui.command(file("Import audio…").shortcut("cmd+shift+i").icon(Icon::Waveform)) {
            self.dialogs.import(&self.desk, ui.waker());
        }
    }

    fn edit_commands(&mut self, ui: &mut Ui) {
        let edit = |name| Command::new(name).category("Edit");
        let undo = self.desk.can_undo().is_some();
        if ui.command(edit("Undo").shortcut("cmd+z").icon(Icon::Undo).enabled(undo).repeats()) {
            self.desk.undo();
        }
        let redo = self.desk.can_redo().is_some();
        if ui.command(edit("Redo").shortcut("cmd+shift+z").icon(Icon::Redo).enabled(redo).repeats()) {
            self.desk.redo();
        }
        for (name, effect) in [("New empty instrument", false), ("New empty effect", true)] {
            let c = Command::new(name).category("Patch").icon(Icon::XRay);
            if ui.command(c.enabled(self.desk.depth().len() > 1)) {
                self.desk.from_scratch(effect);
            }
        }
        let track = |name| Command::new(name).category("Track").icon(Icon::Plus);
        for (name, key, kind) in [
            ("Add instrument track", "cmd+t", TrackKind::Instrument),
            ("Add audio track", "cmd+shift+t", TrackKind::Audio),
            ("Add bus", "cmd+alt+t", TrackKind::Bus),
        ] {
            if ui.command(track(name).shortcut(key).enabled(self.desk.depth().len() > 1)) {
                self.add_track(kind);
            }
        }
    }

    fn add_track(&mut self, kind: TrackKind) {
        let hue = self.desk.next_hue();
        let n = self.desk.p.tracks.iter().filter(|t| t.kind == kind).count() + 1;
        let name = match kind {
            TrackKind::Instrument => format!("Track {n}"),
            TrackKind::Audio => format!("Audio {n}"),
            TrackKind::Bus => format!("Bus {n}"),
        };
        let id = self.desk.edit("Add track", |p| p.add_track(&name, kind, hue));
        self.desk.select_track(id);
        if kind == TrackKind::Instrument {
            // Next, one needs an instrument.
            self.browser_open = true;
            self.desk.dock = Dock::Devices;
            self.dock_open = true;
        }
    }

    fn transport_commands(&mut self, ui: &mut Ui) {
        if self.desk.depth().len() < 2 {
            return;
        }
        let t = |name| Command::new(name).category("Transport");
        // There, Enter adds what is chosen.
        let busy = self.browser_open && self.views.browser.wants_keys(ui);
        if ui.command(t("Play / stop").shortcut("space").icon(Icon::Play)) {
            self.desk.toggle_play();
        }
        if ui.command(t("Record").shortcut("r").icon(Icon::Record)) {
            self.desk.record();
        }
        if ui.command(t("Go to start").shortcut("enter").icon(Icon::Rewind).enabled(!busy)) {
            self.desk.locate(0);
        }
        let (from, to) = self.desk.p.loop_range;
        if ui.command(t("Go to loop start").shortcut("1").icon(Icon::Loop).enabled(from < to)) {
            self.desk.locate(from);
        }
        if ui.command(t("Go to loop end").shortcut("2").icon(Icon::Loop).enabled(from < to)) {
            self.desk.locate(to);
        }
        if ui.command(Command::new(KEEP).category("Edit").icon(Icon::Automation).enabled(self.desk.can_keep())) {
            self.desk.keep_setting();
        }
        if ui.command(t("Loop on / off").shortcut("l").icon(Icon::Loop)) {
            self.desk.toggle_loop();
        }
        if ui.command(t("Metronome").shortcut("k").icon(Icon::Metronome)) {
            self.desk.set_metronome(!self.desk.metronome);
        }
        for (i, name) in ["Count-in: none", "Count-in: 1 bar", "Count-in: 2 bars"].into_iter().enumerate() {
            if ui.command(t(name).icon(Icon::Metronome).enabled(self.desk.count_in() as usize != i)) {
                self.desk.set_count_in(i as u8);
            }
        }
        if ui.command(t("Tap tempo").shortcut("shift+t").icon(Icon::Tempo)) {
            self.tap(ui.time());
        }
        if ui.command(t("Change tempo here").icon(Icon::Tempo)) {
            self.change_tempo_here(ui);
        }
        if ui.command(t("Follow playhead").shortcut("f").icon(Icon::Follow)) {
            self.desk.follow = !self.desk.follow;
        }
        if ui.command(t("All sound off").shortcut("cmd+.").icon(Icon::Mute)) {
            self.desk.silence();
        }
        if ui.command(t("Play notes with the letter keys").shortcut("cmd+shift+k").icon(Icon::Piano)) {
            self.keys.on = !self.keys.on;
        }
    }

    fn view_commands(&mut self, ui: &mut Ui) {
        if ui.command(Command::new("Command palette").shortcut("cmd+k").hidden()) {
            Palette::open(ui);
        }
        self.pin_commands(ui);
        if self.desk.depth().len() < 2 {
            return;
        }
        let v = |name| Command::new(name).category("View");
        if ui.command(v("Browser").shortcut("cmd+b").icon(Icon::Search)) {
            self.browser_open = !self.browser_open;
            self.views.browser.find = self.browser_open;
        }
        if ui.command(v("Visualiser").shortcut(SHOW_KEY).icon(Icon::Eye)) {
            self.show.toggle(ui);
        }
        if ui.command(v("Dock").shortcut("cmd+j").icon(Icon::ChevronDown)) {
            self.dock_open = !self.dock_open;
        }
        for (name, key, dock) in [
            ("Dock: devices", "cmd+1", Dock::Devices),
            ("Dock: clip", "cmd+2", Dock::Clip),
            ("Dock: mixer", "cmd+3", Dock::Mixer),
        ] {
            if ui.command(v(name).shortcut(key)) {
                self.desk.dock = dock;
                (self.dock_open, self.paged) = (true, true);
                self.desk.go([]);
            }
        }
        if ui.command(v("Mixer, full size").shortcut("cmd+shift+m").icon(Icon::Mixer)) {
            self.desk.go([Place::Mixer]);
        }
        if ui.command(v("Up one level").shortcut("cmd+up").icon(Icon::ChevronUp)) {
            self.desk.surface();
        }
        // Views use Esc first, to let go of a selection.
        let deep = self.desk.depth().len() > 2;
        if deep && !ui.any_popup_open() && !ui.is_typing() && ui.key_pressed(Key::Escape) && !self.views.wants_escape(&self.desk) {
            // One level is enough: what is selected up there stays so.
            ui.consume_key(Key::Escape);
            self.desk.surface();
        }
    }
}
