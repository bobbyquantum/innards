//! Files on their way between the program and the user's computer. A program
//! of the system simply reads and writes them; in a browser they are chosen
//! or dropped, copied to the disk that the page keeps, and leave as downloads.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use crate::desk::Desk;

type Tell = Sender<Option<PathBuf>>;

/// Where files wait to be downloaded.
#[cfg(target_family = "wasm")]
const OUT: &str = "/out";

/// What was chosen or dropped is about to be opened: where is it now? Songs
/// move in with the others, unpacked if they come in one file.
pub fn come_in(file: &Path) -> Result<PathBuf, String> {
    #[cfg(target_family = "wasm")]
    return web::come_in(file);
    #[cfg(not(target_family = "wasm"))]
    return Ok(innards_song::file::whole(file.into()));
}

/// A file for the user is finished, perhaps with a folder of stems beside it.
pub fn deliver(file: &Path) {
    #[cfg(target_family = "wasm")]
    web::deliver(file);
    #[cfg(not(target_family = "wasm"))]
    let _ = file;
}

/// Where to write a file that the user gets.
pub fn way_out(name: &str) -> PathBuf {
    #[cfg(target_family = "wasm")]
    let dir = PathBuf::from(OUT);
    #[cfg(not(target_family = "wasm"))]
    let dir = std::env::temp_dir();
    let _ = innards_host::fs::create_dir_all(&dir);
    dir.join(name)
}

pub fn choose_audio(tell: Tell) {
    #[cfg(target_family = "wasm")]
    innards_host::web::choose(innards_host::web::Kind::Audio, tell);
    #[cfg(not(target_family = "wasm"))]
    let _ = tell.send(None);
}

pub fn choose_midi(tell: Tell) {
    #[cfg(target_family = "wasm")]
    innards_host::web::choose(innards_host::web::Kind::Midi, tell);
    #[cfg(not(target_family = "wasm"))]
    let _ = tell.send(None);
}

pub fn choose_song(tell: Tell) {
    #[cfg(target_family = "wasm")]
    innards_host::web::choose(innards_host::web::Kind::Song, tell);
    #[cfg(not(target_family = "wasm"))]
    let _ = tell.send(None);
}

/// The open song as one file, as innards on a computer saves it.
pub fn download_song(desk: &mut Desk) {
    #[cfg(target_family = "wasm")]
    if let Err(e) = web::download_song(&desk.p) {
        desk.complain(format!("Can't download the song: {e}"));
    }
    #[cfg(not(target_family = "wasm"))]
    let _ = desk;
}

#[cfg(target_family = "wasm")]
mod web {
    use std::path::{Path, PathBuf};

    use innards_dsp::words::plain;
    use innards_host::{fs, web};
    use innards_song::Project;
    use innards_song::file::{self, EXTENSION};
    use innards_song::zip;

    use crate::library::Library;
    use crate::desk::title_of;

    /// A place among the songs that is still free.
    fn free(name: &str) -> PathBuf {
        let dir = Library::songs_folder();
        let all = (2..).map(|i| format!("{name} {i}"));
        let all = std::iter::once(name.to_string()).chain(all).map(|n| dir.join(format!("{n}.{EXTENSION}")));
        all.into_iter().find(|p| !fs::is_there(p)).unwrap_or_default()
    }

    pub fn come_in(file: &Path) -> Result<PathBuf, String> {
        let _ = fs::create_dir_all(Library::songs_folder());
        if fs::is_there(&file.join("project.ron")) {
            if file.starts_with(Library::songs_folder()) {
                return Ok(file.into());
            }
            let to = free(&title_of(file));
            fs::rename(file, &to).map_err(|e| plain(&e))?;
            return Ok(to);
        }
        let named = |n: &str| file.extension().is_some_and(|e| e.eq_ignore_ascii_case(n));
        if !named("zip") && !named(EXTENSION) {
            return Ok(file.into());
        }
        let all = zip::read(&fs::read(file).map_err(|e| plain(&e))?)?;
        let _ = fs::remove_file(file);
        // The folder may be in others, or the file may have only its insides.
        let is_project = |p: &Path| p.file_name().is_some_and(|n| n == "project.ron");
        let root = all.iter().map(|f| Path::new(&f.0)).find(|p| is_project(p)).and_then(Path::parent);
        let root = root.ok_or("there is no song in it")?;
        let to = free(&title_of(if root.as_os_str().is_empty() { file } else { root }));
        for (name, data) in &all {
            let Ok(inside) = Path::new(name).strip_prefix(root) else { continue };
            let place = to.join(inside);
            place.parent().map_or(Ok(()), fs::create_dir_all).and_then(|_| fs::write(&place, data)).map_err(|e| plain(&e))?;
        }
        Ok(to)
    }

    pub fn deliver(file: &Path) {
        let stems = file.with_extension("stems");
        if !fs::is_folder(&stems) {
            web::download(file);
            let _ = fs::remove_file(file);
            return;
        }
        let packed = file.with_extension("zip");
        let done = pack(&[&stems, file], &packed);
        let _ = fs::remove_dir_all(&stems);
        let _ = fs::remove_file(file);
        if done.is_ok() {
            web::download(&packed);
        }
        let _ = fs::remove_file(&packed);
    }

    /// Files and folders into one file.
    fn pack(what: &[&Path], to: &Path) -> Result<(), String> {
        let mut all = Vec::new();
        for w in what {
            let from = w.parent().unwrap_or(w);
            let files = if fs::is_folder(w) { fs::all_below(w) } else { vec![w.to_path_buf()] };
            for f in files {
                let name = f.strip_prefix(from).unwrap_or(&f).to_string_lossy().to_string();
                all.push((name, fs::read(&f).map_err(|e| plain(&e))?));
            }
        }
        fs::write(to, zip::write(&all)?).map_err(|e| plain(&e))
    }

    pub fn download_song(p: &Project) -> Result<(), String> {
        let name = p.name.replace(['/', ':', '\\'], "-");
        let packed = super::way_out(&format!("{name}.{EXTENSION}"));
        let done = fs::write(&packed, file::pack(p)?).map_err(|e| plain(&e));
        if done.is_ok() {
            web::download(&packed);
        }
        let _ = fs::remove_file(&packed);
        done
    }
}
