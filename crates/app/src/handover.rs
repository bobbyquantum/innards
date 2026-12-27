//! Files on their way between the program and the user's computer. A program
//! of the system simply reads and writes them; in a browser they are chosen
//! or dropped, copied to the disk that the page keeps, and leave as downloads.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use innards_song::file::EXTENSION;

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

/// The place in `dir` for a song of this name, or of this name with a number
/// if others have it.
pub fn free(dir: &Path, name: &str) -> PathBuf {
    let all = std::iter::once(name.to_string()).chain((2..).map(|i| format!("{name} {i}")));
    let all = all.map(|n| dir.join(format!("{n}.{EXTENSION}")));
    all.into_iter().find(|p| !innards_host::fs::is_there(p)).unwrap_or_default()
}

/// A file for the user is finished, perhaps with a folder of stems beside it.
pub fn deliver(file: &Path) -> Result<(), String> {
    #[cfg(target_family = "wasm")]
    return web::deliver(file);
    #[cfg(not(target_family = "wasm"))]
    {
        let _ = file;
        Ok(())
    }
}

/// A file was read, or couldn't be: what was brought into the page only for
/// that would lie in its memory until the end.
pub fn done_with(file: &Path) {
    if innards_host::WEB && file.starts_with("/in") {
        let _ = innards_host::fs::remove_file(file);
    }
}

/// Is there room for files of so many bytes until they are handed over?
pub fn fits(bytes: u64) -> bool {
    // On a computer they go to a disk, which says so itself.
    !innards_host::WEB || usize::try_from(bytes).is_ok_and(|n| Vec::<u8>::new().try_reserve_exact(n).is_ok())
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
    use std::io::{BufWriter, Read};
    use std::path::{Path, PathBuf};

    use innards_dsp::words::plain;
    use innards_host::fs;
    use innards_host::web::Download;
    use innards_song::Project;
    use innards_song::file::{self, EXTENSION};
    use innards_song::zip;

    use crate::library::Library;
    use crate::desk::title_of;

    fn free(name: &str) -> PathBuf {
        super::free(&Library::songs_folder(), name)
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
        let mut all = zip::read(&fs::read(file).map_err(|e| plain(&e))?)?;
        let _ = fs::remove_file(file);
        let mut file = file.to_path_buf();
        // The folder may be in others, or the file may have only its insides.
        let is_project = |p: &Path| p.file_name().is_some_and(|n| n == "project.ron");
        if !all.iter().any(|f| is_project(Path::new(&f.0)))
            && let Some(i) = file::wrapped(all.iter().map(|f| f.0.as_str()))
        {
            let (name, one) = all.swap_remove(i);
            (file, all) = (name.into(), zip::read(&one)?);
        }
        let root = all.iter().map(|f| Path::new(&f.0)).find(|p| is_project(p)).and_then(Path::parent);
        let root = root.ok_or("there is no song in it")?;
        let to = free(&title_of(if root.as_os_str().is_empty() { &file } else { root }));
        for (name, data) in &all {
            let Ok(inside) = Path::new(name).strip_prefix(root) else { continue };
            let place = to.join(inside);
            place.parent().map_or(Ok(()), fs::create_dir_all).and_then(|_| fs::write(&place, data)).map_err(|e| plain(&e))?;
        }
        Ok(to)
    }

    /// Songs with stems are hundreds of megabytes: everything goes to the page
    /// bit by bit, and leaves our memory at once.
    pub fn deliver(file: &Path) -> Result<(), String> {
        let stems = file.with_extension("stems");
        let done = if fs::is_folder(&stems) { pack(&stems, file) } else { download(file) };
        let _ = fs::remove_dir_all(&stems);
        let _ = fs::remove_file(file);
        done
    }

    fn download(file: &Path) -> Result<(), String> {
        let mut to = BufWriter::with_capacity(1 << 20, Download::default());
        fs::File::open(file).and_then(|mut from| std::io::copy(&mut from, &mut to)).map_err(|e| plain(&e))?;
        hand_over(to, &file.file_name().unwrap_or_default().to_string_lossy())
    }

    /// The mix and its stems in one file.
    fn pack(stems: &Path, mix: &Path) -> Result<(), String> {
        let mut z = zip::Writer::new(BufWriter::new(Download::default()));
        let above = mix.parent().unwrap_or(mix);
        let mut data = Vec::new();
        for f in fs::all_below(stems).iter().map(PathBuf::as_path).chain([mix]) {
            data.clear();
            // The same room for all of them: they are of one length.
            let read = fs::File::open(f).and_then(|mut from| from.read_to_end(&mut data));
            read.map_err(|e| plain(&e))?;
            let _ = fs::remove_file(f);
            z.put(&f.strip_prefix(above).unwrap_or(f).to_string_lossy(), &data)?;
        }
        hand_over(z.finish()?, &mix.with_extension("zip").file_name().unwrap_or_default().to_string_lossy())
    }

    fn hand_over(to: BufWriter<Download>, name: &str) -> Result<(), String> {
        to.into_inner().map_err(|e| plain(e.error()))?.finish(name);
        Ok(())
    }

    pub fn download_song(p: &Project) -> Result<(), String> {
        let name = p.name.replace(['/', ':', '\\'], "-");
        hand_over(file::pack_to(p, BufWriter::new(Download::default()))?, &format!("{name}.{EXTENSION}"))
    }
}
