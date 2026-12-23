//! The file panels of the system.

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::mpsc::Sender;

use innards_ui::Waker;

/// What a file panel is for.
pub enum Panel {
    OpenSong { dir: PathBuf },
    SaveSong { dir: PathBuf, name: String },
    OpenAudio,
    SaveAudio { name: String },
}

type Answer = Pin<Box<dyn Future<Output = Option<rfd::FileHandle>> + Send>>;

/// Panels must be created on the main thread but may be awaited anywhere.
pub fn open(panel: Panel, tell: Sender<Option<PathBuf>>, waker: Waker) {
    let new = rfd::AsyncFileDialog::new;
    let answer: Answer = match panel {
        Panel::OpenSong { dir } => Box::pin(new().set_title("Open song").set_directory(dir).pick_folder()),
        Panel::SaveSong { dir, name } => Box::pin(new().set_title("Save song").set_directory(dir).set_file_name(name).save_file()),
        Panel::OpenAudio => Box::pin(new().set_title("Import audio").add_filter("WAV audio", &["wav"]).pick_file()),
        Panel::SaveAudio { name } => {
            Box::pin(new().set_title("Export audio").add_filter("WAV audio", &["wav"]).set_file_name(name).save_file())
        }
    };
    std::thread::spawn(move || {
        let _ = tell.send(pollster::block_on(answer).map(|f| f.path().to_path_buf()));
        waker.wake();
    });
}
