//! A browser has no file panels: see `kept.rs` for what stands in for them.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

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

pub fn open(_: Panel, tell: Sender<Option<PathBuf>>, _: Waker) {
    let _ = tell.send(None);
}
