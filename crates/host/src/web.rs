//! What only a page can do. The page says how when it starts.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use crate::Storage;

/// Which files the user may choose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// WAV files.
    Audio,
    /// A song that was downloaded before, as one file.
    Song,
    /// Notes from another music program.
    Midi,
}

/// The services of the page.
pub trait Page {
    /// The next part of a file for the user. The page has room for it that
    /// the program doesn't have.
    fn part(&self, data: &[u8]);
    /// That was all of it, or with no name: it isn't wanted any more. It goes
    /// to the user the way downloads arrive in this browser.
    fn hand_over(&self, name: Option<&str>);
    /// Let the user choose a file of their computer. The answer is a copy of
    /// it, or nothing. Only works shortly after a click or a key.
    fn choose(&self, kind: Kind, answer: Sender<Option<PathBuf>>);
    /// Have helpers make these, and say of each when that is over: [`made`].
    fn make(&self, what: &[String]);
    /// Put text on the clipboard.
    fn copy(&self, text: &str);
    /// Open another page beside this one. Only works shortly after a click or
    /// a key.
    fn visit(&self, url: &str);
    /// How wide the text is, in em.
    fn text_width(&self, weight: &str, families: &str, text: &str) -> f32;
    /// Height of a capital letter, in em.
    fn cap_height(&self, weight: &str, families: &str) -> f32;
    /// Draw text `px` pixels large, with the pen `shift` pixels to the right.
    fn draw_text(&self, weight: &str, families: &str, text: &str, px: f32, shift: f32) -> Glyph;
}

/// Drawn text as coverage of pixels; `left` and `top` are relative to the pen,
/// y up.
#[derive(Default)]
pub struct Glyph {
    pub w: usize,
    pub h: usize,
    pub left: i32,
    pub top: i32,
    pub data: Vec<u8>,
    /// Instead of `data`, if the browser lets nobody read what was drawn:
    /// white on black, for the graphics.
    pub picture: Option<web_sys::ImageBitmap>,
}

thread_local! {
    static PAGE: RefCell<Option<Box<dyn Page>>> = const { RefCell::new(None) };
    static COMMAND_KEY: Cell<bool> = const { Cell::new(false) };
    static STORAGE: Cell<Storage> = const { Cell::new(Storage::MayGo) };
}

pub fn set_page(p: impl Page + 'static, command_key: bool) {
    PAGE.set(Some(Box::new(p)));
    COMMAND_KEY.set(command_key);
}

pub fn has_command_key() -> bool {
    COMMAND_KEY.get()
}

pub fn set_storage(s: Storage) {
    STORAGE.set(s);
}

pub fn storage() -> Storage {
    STORAGE.get()
}

/// A file on its way to the user, written bit by bit. Nothing arrives unless
/// it is finished.
#[derive(Default)]
pub struct Download {
    done: bool,
}

impl Download {
    pub fn finish(mut self, name: &str) {
        self.done = true;
        ask(|p| p.hand_over(Some(name)));
    }
}

impl std::io::Write for Download {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        ask(|p| p.part(data));
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        if !self.done {
            ask(|p| p.hand_over(None));
        }
    }
}

pub fn choose(kind: Kind, answer: Sender<Option<PathBuf>>) {
    PAGE.with_borrow(|p| match p {
        Some(p) => p.choose(kind, answer),
        None => _ = answer.send(None),
    });
}

type Task = Box<dyn FnOnce()>;

thread_local! {
    /// Work, and what of the things it needs isn't there yet.
    static WAITING: RefCell<Vec<(HashSet<String>, Task)>> = const { RefCell::new(Vec::new()) };
}

/// Have these made, then do `f`.
pub(crate) fn make(needs: Vec<String>, f: Task) {
    if needs.is_empty() {
        return crate::work::add(f);
    }
    WAITING.with_borrow_mut(|w| w.push((needs.iter().cloned().collect(), f)));
    ask(|p| p.make(&needs));
}

/// This has been made, or can't be.
pub fn made(what: &str) {
    let ready = WAITING.with_borrow_mut(|w| {
        w.iter_mut().for_each(|x| _ = x.0.remove(what));
        w.extract_if(.., |x| x.0.is_empty()).collect::<Vec<_>>()
    });
    ready.into_iter().for_each(|x| crate::work::add(x.1));
}

/// Somebody waits for things to be made.
pub fn is_making() -> bool {
    WAITING.with_borrow(|w| !w.is_empty())
}

fn ask<R: Default>(f: impl FnOnce(&dyn Page) -> R) -> R {
    PAGE.with_borrow(|p| p.as_deref().map(f).unwrap_or_default())
}

pub fn copy(text: &str) {
    ask(|p| p.copy(text));
}

pub fn visit(url: &str) {
    ask(|p| p.visit(url));
}

pub fn text_width(weight: &str, families: &str, text: &str) -> f32 {
    ask(|p| p.text_width(weight, families, text))
}

pub fn cap_height(weight: &str, families: &str) -> f32 {
    ask(|p| p.cap_height(weight, families))
}

pub fn draw_text(weight: &str, families: &str, text: &str, px: f32, shift: f32) -> Glyph {
    ask(|p| p.draw_text(weight, families, text, px, shift))
}
