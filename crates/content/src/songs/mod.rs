//! Demo songs. One module per song, each with a `SONG`.

use innards_song::Project;

mod ambient;
mod americana;
mod anthem;
mod chip;
mod cinema;
mod dub;
mod dubstep;
mod funk;
mod jungle;
mod lofi;
mod moths;
mod mouths;
mod neuro;
mod pop;
mod porch;
mod rock;
mod ska;
mod synthwave;
mod techno;

#[derive(Clone, Copy)]
pub struct Song {
    /// Lower case, used on the command line.
    pub id: &'static str,
    pub title: &'static str,
    pub style: &'static str,
    /// One sentence for the start screen: what to listen for or open up.
    pub blurb: &'static str,
    pub hue: f32,
    pub build: fn() -> Project,
}

/// In start screen order.
pub const SONGS: &[Song] = &[
    synthwave::SONG,
    funk::SONG,
    pop::SONG,
    lofi::SONG,
    ambient::SONG,
    techno::SONG,
    cinema::SONG,
    dub::SONG,
    moths::SONG,
    jungle::SONG,
    anthem::SONG,
    neuro::SONG,
    dubstep::SONG,
    rock::SONG,
    chip::SONG,
    americana::SONG,
    porch::SONG,
    ska::SONG,
    mouths::SONG,
];

pub fn find(id: &str) -> Option<&'static Song> {
    SONGS.iter().find(|s| s.id == id)
}
