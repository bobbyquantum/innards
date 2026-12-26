//! innards in a web page. This is the thin layer between `page/main.js`,
//! which owns the loop, and the program: what happens on the page goes in,
//! and what the page has to do comes out. See docs/WEB.md.

#![cfg(target_family = "wasm")]

mod services;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use innards::library::Library;
use innards::midi::Access;
use innards::{Desk, Shell, audio, early};
use innards_host::fs::{self, disk};
use innards_host::time::{Duration, Instant};
use innards_host::{Storage, web, work};
use innards_ui::shell::page::{Page, Target};
use innards_ui::{Mods, Touch, vec2};
use js_sys::{Float32Array, Uint8Array};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use services::{Services, serve};

/// The program on its canvas.
#[wasm_bindgen]
pub struct Studio {
    page: Page<Shell>,
    title: Option<String>,
    cursor: &'static str,
    typing: Option<[f32; 4]>,
    full: Option<bool>,
    install: bool,
    awake: bool,
}

/// Say on the console what went wrong, before the program stops for good.
#[wasm_bindgen(start)]
fn start() {
    std::panic::set_hook(Box::new(|p| web_sys::console::error_1(&p.to_string().into())));
}

/// Make a factory sound, in a helper.
#[wasm_bindgen]
pub fn make_sound(name: &str) -> Option<Float32Array> {
    innards_content::factory::get(name).map(|s| Float32Array::from(&early::to_numbers(&s)[..]))
}

/// It has come from the helper; without `sound` it couldn't.
#[wasm_bindgen]
pub fn sound_made(name: &str, sound: Option<Vec<f32>>) {
    if let Some(s) = sound.and_then(|x| early::from_numbers(name, &x)) {
        innards_content::factory::put(s);
    }
    web::made(name);
}

// ---- storage -------------------------------------------------------------------

/// A file that is in the storage; without `data` it is only known to be there.
#[wasm_bindgen]
pub fn restore(path: &str, len: f64, modified: f64, data: Option<Vec<u8>>) {
    disk::restore(Path::new(path), len as u64, modified, data);
}

/// What the storage has to do.
#[wasm_bindgen(getter_with_clone)]
pub struct Change {
    pub path: String,
    /// Nothing if the file is gone.
    pub data: Option<Uint8Array>,
    pub modified: f64,
}

#[wasm_bindgen]
pub fn changes() -> Vec<Change> {
    let change = |c| match c {
        disk::Change::Put(p, data, modified) => Change { path: text(&p), data: Some(Uint8Array::from(&data[..])), modified },
        disk::Change::Remove(p) => Change { path: text(&p), data: None, modified: 0.0 },
    };
    disk::changes().into_iter().map(change).collect()
}

#[wasm_bindgen]
pub fn stored(path: &str, modified: f64) {
    disk::stored(Path::new(path), modified);
}

/// A change couldn't be stored; it is still to be done.
#[wasm_bindgen]
pub fn unstored(path: &str) {
    disk::unstored(Path::new(path));
}

/// Something in this folder isn't in the storage as it is here.
#[wasm_bindgen]
pub fn is_unsafe(folder: &str) -> bool {
    disk::is_unsafe(Path::new(folder))
}

/// How well the browser keeps files: they may be cleared away some day (0),
/// they stay (1), or nothing is kept (2).
#[wasm_bindgen]
pub fn storage_is(what: u8) {
    web::set_storage([Storage::MayGo, Storage::Stays, Storage::Nothing][what.min(2) as usize]);
}

/// Files that have to come from the storage now.
#[wasm_bindgen]
pub fn asked() -> Vec<String> {
    disk::asked().iter().map(|p| text(p)).collect()
}

#[wasm_bindgen]
pub fn arrived(path: &str, data: Option<Vec<u8>>) {
    disk::arrived(Path::new(path), data);
}

/// It can't be read at the moment.
#[wasm_bindgen]
pub fn is_stuck(path: &str) {
    disk::is_stuck(Path::new(path));
}

/// Put a file of the user where the program can open it.
#[wasm_bindgen]
pub fn bring(path: &str, data: &[u8]) -> bool {
    let path = Path::new(path);
    path.parent().is_some_and(|d| fs::create_dir_all(d).is_ok()) && fs::write(path, data).is_ok()
}

/// What the user has chosen, after `Services.choose`.
#[wasm_bindgen]
pub fn chosen(path: Option<String>) {
    services::answer(path.map(PathBuf::from));
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into()
}

/// What was found out about the demos when the page was made: a title or
/// name, the picture for the start screen, and the sounds.
fn know(demos: &str) {
    let mut pictures = String::new();
    for l in demos.lines() {
        let [kind, name, rest] = l.splitn(3, '\t').collect::<Vec<_>>()[..] else { continue };
        match kind {
            "sounds" => early::know(name, rest.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect()),
            _ => pictures += &format!("{name}\t0\t{rest}\n"),
        }
    }
    // Those of the user's songs, and of demos as they are in this version.
    let library = Library::user();
    let old = library.read(innards::PICTURES);
    let mine = old.lines().filter(|l| l.starts_with('/'));
    pictures.extend(mine.map(|l| format!("{l}\n")));
    if pictures != old {
        library.write(innards::PICTURES, &pictures);
    }
}

// ---- sound and work ---------------------------------------------------------------

/// The next piece of sound. `heard` says when, `now` is the time on the same
/// clock.
#[wasm_bindgen]
pub fn fill(now: f64, heard: f64, left: &mut [f32], right: &mut [f32]) {
    audio::fill(now, heard, left, right);
}

/// Before [`fill`] if there is more sound than has to be: something may have
/// changed that should be heard sooner. Returns how many of the `spare`
/// frames made last have to be thrown away.
#[wasm_bindgen]
pub fn revise(spare: usize) -> usize {
    audio::revise(spare)
}

/// Seconds since anybody played along or changed something, if a song plays
/// by itself.
#[wasm_bindgen]
pub fn calm() -> Option<f32> {
    audio::calm()
}

/// Help the thread that makes the sound, for ever.
#[wasm_bindgen]
pub fn help() {
    innards_song::help()
}

/// What the user wants: 0 leaves it to the page, 1 is full quality and 2 the
/// light one.
#[wasm_bindgen]
pub fn quality() -> u8 {
    audio::Quality::wanted(&Library::user()) as u8
}

/// A fixed piece of work, much like what devices do. The page takes the time.
#[wasm_bindgen]
pub fn exercise() -> f32 {
    let mut x = std::hint::black_box([[0.1f32; 4]; 16]);
    let mut state = [[0.0f32; 4]; 16];
    for i in 0..20_000 {
        for (x, s) in x.iter_mut().zip(&mut state) {
            for k in 0..4 {
                let low = s[k] + 0.13 * (x[k] - s[k]);
                x[k] = low * (27.0 + low * low) / (27.0 + 9.0 * low * low) + 1e-4 * i as f32;
                s[k] = low;
            }
        }
    }
    x.iter().flatten().sum()
}

/// Work for about so many milliseconds; `all` also does what nobody waits
/// for. False when there is nothing more to do now.
#[wasm_bindgen]
pub fn work_on(ms: f64, all: bool) -> bool {
    work::go_on(Instant::now() + Duration::from_secs_f64(ms / 1000.0), all);
    let busy = !work::is_idle();
    if !busy && !web::is_making() {
        disk::let_go();
    }
    busy
}

// ---- the interface ------------------------------------------------------------------

#[wasm_bindgen]
impl Studio {
    /// Needs the files that were [`restore`]d. `command_key`: shortcuts use
    /// that instead of ctrl. `helpers` threads will [`help`]. `webgl`: draw
    /// with that instead of WebGPU.
    #[allow(clippy::too_many_arguments)]
    pub async fn open(canvas: HtmlCanvasElement, services: Services, w: u32, h: u32, scale: f32, sample_rate: f32, helpers: usize, command_key: bool, demos: String, webgl: bool) -> Result<Studio, JsError> {
        serve(services, command_key);
        audio::set_sample_rate(sample_rate);
        audio::set_helpers(helpers);
        know(&demos);
        innards::parts::nodeface::layouts::in_background();
        // Everything stays on this thread.
        let canvas = Shared(canvas);
        let target = Target(Arc::new(move || wgpu::SurfaceTarget::Canvas(canvas.get())));
        let page = Page::open(Shell::new(Desk::live()), target, (w, h), scale, webgl).await;
        let page = page.map_err(|e| JsError::new(&format!("{e:#}")))?;
        Ok(Studio { page, title: None, cursor: "default", typing: None, full: None, install: false, awake: false })
    }

    pub fn resize(&mut self, w: u32, h: u32, scale: f32) {
        self.page.resize((w, h), scale);
    }

    pub fn is_woken(&self) -> bool {
        self.page.is_woken()
    }

    pub fn is_dark(&self) -> bool {
        self.page.is_dark()
    }

    /// Draw. Returns the seconds until the next frame, or nothing if it can
    /// wait until something happens.
    /// `heard` is the time of what is heard now, on the clock of [`fill`].
    pub fn frame(&mut self, now: f64, heard: f64) -> Option<f64> {
        self.page.app.desk.studio.look_at(heard);
        let w = self.page.frame(now);
        self.title = w.title.or(self.title.take());
        (self.cursor, self.typing, self.awake) = (w.cursor, w.typing, w.stay_awake);
        self.full = w.full_screen.or(self.full.take());
        self.install |= w.install;
        w.next
    }

    /// Is a song playing, as far as can be heard?
    pub fn is_playing(&self) -> bool {
        self.page.app.desk.playing()
    }

    /// Milliseconds that the graphics needed for the last picture.
    pub fn painting(&self) -> f32 {
        self.page.painting()
    }

    /// Go on with sound of another rate.
    pub fn change_rate(&mut self, sample_rate: f32) {
        audio::set_sample_rate(sample_rate);
        self.page.app.desk.reopen_audio();
    }

    /// Say something in passing.
    pub fn notice(&mut self, text: &str) {
        self.page.app.desk.notice(text);
    }

    /// A new title, once.
    pub fn title(&mut self) -> Option<String> {
        self.title.take()
    }

    /// Whether the page fills the screen; nothing if it can't.
    pub fn is_full_screen(&mut self, on: Option<bool>) {
        self.page.is_full_screen(on);
    }

    /// The wish to fill the screen or to stop that, once.
    pub fn full_screen(&mut self) -> Option<bool> {
        self.full.take()
    }

    /// Whether the browser offers to install the page.
    pub fn can_install(&mut self, yes: bool) {
        self.page.can_install(yes);
    }

    /// The wish to install it, once.
    pub fn install(&mut self) -> bool {
        std::mem::take(&mut self.install)
    }

    /// Somebody watches: the screen should stay on.
    pub fn stay_awake(&self) -> bool {
        self.awake
    }

    pub fn cursor(&self) -> String {
        self.cursor.into()
    }

    /// Where text is being typed: x, y, width and height.
    pub fn typing(&self) -> Option<Vec<f32>> {
        self.typing.map(|t| t.to_vec())
    }

    pub fn mods(&mut self, shift: bool, ctrl: bool, alt: bool, meta: bool) {
        // Elsewhere shortcuts are made with ctrl.
        let mac = innards_host::has_command_key();
        self.page.mods(Mods { shift, alt, cmd: if mac { meta } else { ctrl }, ctrl: if mac { ctrl } else { meta } });
    }

    pub fn pointer(&mut self, x: f32, y: f32) {
        self.page.pointer(Some(vec2(x, y)));
    }

    pub fn pointer_left(&mut self) {
        self.page.pointer(None);
    }

    /// A finger came down (0), moved (1), went up (2) or was taken away (3).
    pub fn touch(&mut self, finger: i32, what: u8, x: f32, y: f32) {
        let what = match what {
            0 => Touch::Down,
            1 => Touch::Moved,
            2 => Touch::Up,
            _ => Touch::Cancelled,
        };
        self.page.touch(finger as u32 as u64, what, vec2(x, y));
    }

    /// This screen is made for fingers.
    pub fn fingers(&mut self, on: bool) {
        self.page.fingers(on);
    }

    pub fn button(&mut self, button: u8, pressed: bool) {
        self.page.button(button, pressed);
    }

    pub fn scroll(&mut self, x: f32, y: f32, precise: bool) {
        self.page.scroll(vec2(x, y), precise);
    }

    pub fn pinch(&mut self, by: f32) {
        self.page.pinch(by);
    }

    pub fn key(&mut self, key: &str, code: &str, pressed: bool, repeat: bool) {
        self.page.key(key, code, pressed, repeat);
    }

    pub fn text(&mut self, text: &str) {
        self.page.text(text);
    }

    /// Text that an input method is still working on; empty when it is done.
    pub fn preedit(&mut self, text: &str) {
        self.page.preedit(text);
    }

    pub fn paste(&mut self, text: &str) {
        self.page.paste(text);
    }

    pub fn focus_lost(&mut self) {
        self.page.focus_lost();
    }

    pub fn files_hovering(&mut self, on: bool) {
        self.page.files_hovering(on);
    }

    pub fn files_dropped(&mut self, paths: Vec<String>, x: f32, y: f32) {
        self.page.files_dropped(paths.into_iter().map(PathBuf::from).collect(), vec2(x, y));
    }

    // ---- keyboards and controllers ----

    /// They were allowed once: they may be used without asking.
    pub fn midi_remembered(&self) -> bool {
        audio::Midi::remembered(&self.page.app.desk.library)
    }

    /// The wish to use them (true) or to stop that (false), once.
    pub fn midi_wish(&mut self) -> Option<bool> {
        self.page.app.desk.midi()?.wish()
    }

    /// What the browser says: it has nothing of the kind (0), nobody has asked
    /// (1), they may be used (2), they may not (3).
    pub fn midi_is(&mut self, what: u8) {
        let access = [Access::Missing, Access::Off, Access::On, Access::Refused][what.min(3) as usize];
        if let Some(m) = self.page.app.desk.midi() {
            m.answer(access);
        }
    }

    /// All that are connected, by id and name.
    pub fn midi_ports(&mut self, ids: Vec<String>, names: Vec<String>) {
        if let Some(m) = self.page.app.desk.midi() {
            m.plugged(&ids.into_iter().zip(names).collect::<Vec<_>>());
        }
    }

    pub fn midi_message(&mut self, id: &str, msg: &[u8]) {
        if let Some(m) = self.page.app.desk.midi() {
            m.hear(id, msg);
        }
    }

    // ---- the microphone ----

    /// See `Way`: what has become of it, what it is called and how many
    /// seconds the browser thinks that it is late.
    pub fn mic_is(&mut self, what: u8, name: String, guess: f32) {
        let way = audio::Way::ALL[(what as usize).min(audio::Way::ALL.len() - 1)];
        let desk = &mut self.page.app.desk;
        if let Some(why) = audio::microphone_is(way, name, guess, &desk.library) {
            desk.complain(why);
        }
    }

    /// Nobody wants it (0), somebody does (1), and wants to be heard by the
    /// page (2).
    pub fn mic_wish(&self) -> u8 {
        let (wanted, plain) = audio::microphone_wish();
        wanted as u8 + (wanted && plain) as u8
    }

    /// `when` is the time of the first frame, on the clock of [`fill`].
    pub fn mic_heard(&mut self, when: f64, rate: f32, left: &[f32], right: &[f32]) {
        audio::microphone_heard(when, rate, left, right);
    }

    /// While it is open. See [`audio::sound_is`].
    pub fn mic_sound(&mut self, out: f32, ahead: f32, gaps: u32) {
        audio::sound_is(out, ahead, gaps);
    }

    /// The speakers feed it.
    pub fn mic_howls(&mut self) {
        audio::microphone_howls();
    }

    /// Something to play while it listens, once.
    pub fn mic_chirps(&mut self) -> Option<Vec<f32>> {
        audio::chirps()
    }

    /// What it heard, from the moment on when that began. `known`: seconds
    /// from the page to the ear.
    pub fn mic_measured(&mut self, heard: &[f32], rate: f32, known: f32) {
        let desk = &mut self.page.app.desk;
        match audio::measured(heard, rate, known, &desk.library) {
            Ok(text) => desk.notice(text),
            Err(why) => desk.complain(why),
        }
    }

    /// A take of it goes on.
    pub fn is_taping(&self) -> bool {
        self.page.app.desk.is_taping()
    }

    // ---- the page is going away ----

    pub fn is_dirty(&self) -> bool {
        self.page.app.desk.is_dirty()
    }

    /// Keep a copy of unsaved work now.
    pub fn keep(&mut self) {
        if self.is_dirty() {
            self.page.app.desk.autosave_now();
            self.page.app.desk.finish_copy();
        }
    }

    /// Tell the user that something went wrong.
    pub fn complain(&mut self, text: &str) {
        self.page.app.desk.complain(text);
    }

    // ---- for tests ----

    /// Where we are, in words.
    pub fn state(&self) -> String {
        self.page.app.state()
    }

    /// Where something with a name was drawn: x, y, width and height.
    pub fn place_of(&self, name: &str) -> Option<Vec<f32>> {
        self.page.place_of(name).map(|r| r.to_vec())
    }
}

/// Bytes that files take in memory.
#[wasm_bindgen]
pub fn file_memory() -> f64 {
    disk::memory() as f64
}

/// A canvas is no [`Send`], but there is only one thread.
struct Shared(HtmlCanvasElement);

impl Shared {
    fn get(&self) -> HtmlCanvasElement {
        self.0.clone()
    }
}
