//! The file panels of the system.

use crate::library::Library;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::mpsc::Sender;

use innards_song::file::EXTENSION;
use innards_song::pack::{ORGAN, TRANSPLANT};
use innards_ui::Waker;

/// What a file panel is for.
pub enum Panel {
    OpenSong { dir: PathBuf },
    SaveSong { dir: PathBuf, name: String },
    OpenAudio,
    SaveAudio { name: String },
    OpenPack,
    SavePack { name: String },
    OpenMidi,
    SaveMidi { name: String },
}

/// With the separators of the system: a panel of Windows doesn't know "/", and
/// then opens nowhere.
fn written_right(dir: &std::path::Path) -> std::path::PathBuf {
    dir.components().collect()
}

type Answer = Pin<Box<dyn Future<Output = Option<rfd::FileHandle>> + Send>>;

/// Panels must be created on the main thread but may be awaited anywhere.
pub fn open(panel: Panel, tell: Sender<Option<PathBuf>>, waker: Waker) {
    let new = || {
        let panel = rfd::AsyncFileDialog::new();
        // Others begin where the last one ended. Wine begins nowhere, and then
        // saves nothing.
        if innards_host::on_wine() { panel.set_directory(Library::songs_folder()) } else { panel }
    };
    // The first songs were folders, and are opened by what is in them.
    let song = || new().add_filter("Songs and packs", &[EXTENSION, "zip", "ron", ORGAN, TRANSPLANT]);
    let answer: Answer = match panel {
        Panel::OpenSong { dir } => Box::pin(song().set_title("Open song").set_directory(written_right(&dir)).pick_file()),
        Panel::SaveSong { dir, name } => Box::pin(new().add_filter("Songs", &[EXTENSION]).set_title("Save song").set_directory(written_right(&dir)).set_file_name(innards_host::file_name(&name)).save_file()),
        Panel::OpenAudio => Box::pin(new().set_title("Import audio").add_filter("WAV audio", &["wav"]).pick_file()),
        Panel::OpenPack => Box::pin(new().set_title("Open a pack").add_filter("Packs", &[ORGAN, TRANSPLANT, "zip"]).pick_file()),
        Panel::SavePack { name } => {
            Box::pin(new().set_title("Save the pack").add_filter("Packs", &[ORGAN, TRANSPLANT]).set_file_name(innards_host::file_name(&name)).save_file())
        }
        Panel::SaveAudio { name } => {
            Box::pin(new().set_title("Export audio").add_filter("WAV audio", &["wav"]).set_file_name(innards_host::file_name(&name)).save_file())
        }
        Panel::OpenMidi => {
            Box::pin(new().set_title("Import MIDI file").add_filter("MIDI files", &["mid", "midi", "kar", "smf", "rmi"]).pick_file())
        }
        Panel::SaveMidi { name } => {
            Box::pin(new().set_title("Export MIDI file").add_filter("MIDI files", &["mid"]).set_file_name(innards_host::file_name(&name)).save_file())
        }
    };
    std::thread::spawn(move || {
        let _ = tell.send(pollster::block_on(answer).map(|f| f.path().to_path_buf()));
        waker.wake();
    });
}
