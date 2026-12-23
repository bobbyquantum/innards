//! What only a page can do. The page says how when it starts.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

/// Which files the user may choose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// WAV files.
    Audio,
    /// A song that was downloaded before, as one file.
    Song,
}

/// The services of the page.
pub trait Page {
    /// Hand a file to the user, the way downloads arrive in this browser.
    fn download(&self, file: &Path);
    /// Let the user choose a file of their computer. The answer is a copy of
    /// it, or nothing. Only works shortly after a click or a key.
    fn choose(&self, kind: Kind, answer: Sender<Option<PathBuf>>);
}

thread_local! {
    static PAGE: RefCell<Option<Box<dyn Page>>> = const { RefCell::new(None) };
    static COMMAND_KEY: Cell<bool> = const { Cell::new(false) };
}

pub fn set_page(p: impl Page + 'static, command_key: bool) {
    PAGE.set(Some(Box::new(p)));
    COMMAND_KEY.set(command_key);
}

pub fn has_command_key() -> bool {
    COMMAND_KEY.get()
}

pub fn download(file: &Path) {
    PAGE.with_borrow(|p| p.iter().for_each(|p| p.download(file)));
}

pub fn choose(kind: Kind, answer: Sender<Option<PathBuf>>) {
    PAGE.with_borrow(|p| match p {
        Some(p) => p.choose(kind, answer),
        None => _ = answer.send(None),
    });
}
