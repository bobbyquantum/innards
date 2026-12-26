//! The app in a web page. The page owns the loop: it passes on what happens
//! (`crates/web/page/main.js`), asks for frames and for how long the next one
//! can wait.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use anyhow::Result;
use innards_host::time::Instant;

use crate::geom::{Vec2, vec2};
use crate::shell::surface::{Shown, Surface};
use crate::shell::{App, Driver};
use crate::ui::{Cursor, Event, Key, KeyEvent, Mods, MouseButton, SystemClipboard, Touch, Waker, latin};

/// A canvas of the page.
type Canvas = wgpu::SurfaceTarget<'static>;

/// Makes a [`Canvas`] as often as one is needed.
#[derive(Clone)]
pub struct Target(pub Arc<dyn Fn() -> Canvas>);

impl From<Target> for Canvas {
    fn from(t: Target) -> Self {
        (t.0)()
    }
}

/// Before the next try to draw when the browser refused, in seconds.
const BREATH: f64 = 0.05;

/// An [`App`] on a canvas.
pub struct Page<A> {
    pub app: A,
    driver: Driver,
    surface: Surface<Target>,
    /// In physical pixels, and how many of them are one of ours.
    size: (u32, u32),
    scale: f32,
    mods: Mods,
    woken: Arc<AtomicBool>,
    dark: Arc<AtomicBool>,
    /// How long the graphics took for the last picture, in microseconds.
    painting: Arc<AtomicU32>,
    /// With WebGL, which doesn't tell when it has painted something.
    webgl: bool,
    /// Text on the clipboard, as the last paste brought it.
    clipboard: Arc<std::sync::Mutex<String>>,
}

/// What the page has to do after a frame.
pub struct Wants {
    /// Seconds until the next frame; none is needed if nothing happens.
    pub next: Option<f64>,
    pub title: Option<String>,
    /// As CSS calls it.
    pub cursor: &'static str,
    /// Where text is being typed, if it is.
    pub typing: Option<[f32; 4]>,
    pub quit: bool,
    /// Fill the screen, or no longer.
    pub full_screen: Option<bool>,
    /// Offer to install the program.
    pub install: bool,
    /// Don't let the screen go dark.
    pub stay_awake: bool,
}

impl<A: App> Page<A> {
    /// `webgl`: draw with that, since there is no WebGPU.
    pub async fn open(app: A, target: Target, size: (u32, u32), scale: f32, webgl: bool) -> Result<Self> {
        let woken = Arc::new(AtomicBool::new(false));
        let flag = woken.clone();
        let waker = Waker::new(move || flag.store(true, Ordering::Relaxed));
        let clipboard = Arc::<std::sync::Mutex<String>>::default();
        let driver = Driver::new(Box::new(SystemClipboard::of(clipboard.clone())), waker)?;
        let backends = if webgl { wgpu::Backends::GL } else { wgpu::Backends::BROWSER_WEBGPU };
        let surface = Surface::open(target, size, backends).await?;
        let dark = Arc::new(AtomicBool::new(false));
        let flag = dark.clone();
        surface.on_lost(move || flag.store(true, Ordering::Relaxed));
        Ok(Self { app, driver, surface, size, scale, mods: Mods::NONE, woken, dark, painting: Arc::default(), webgl, clipboard })
    }

    pub fn resize(&mut self, size: (u32, u32), scale: f32) {
        if (size, scale) != (self.size, self.scale) {
            (self.size, self.scale) = (size, scale);
            self.surface.resize(size.0, size.1);
        }
    }

    /// Work beside the interface has news to show.
    pub fn is_woken(&self) -> bool {
        self.woken.load(Ordering::Relaxed)
    }

    /// Nothing can be drawn any more; only a new page helps.
    pub fn is_dark(&self) -> bool {
        self.dark.load(Ordering::Relaxed)
    }

    /// Milliseconds from the commands for the last picture until it was
    /// painted. That is longer when the page was busy meanwhile. 0 if nobody
    /// can tell.
    pub fn painting(&self) -> f32 {
        self.painting.load(Ordering::Relaxed) as f32 / 1000.0
    }

    /// Whether the page fills the screen; `None` if it can't.
    pub fn is_full_screen(&mut self, on: Option<bool>) {
        self.driver.ui.set_full_screen(on);
    }

    /// Whether the browser offers to install the page.
    pub fn can_install(&mut self, yes: bool) {
        self.driver.ui.set_can_install(yes);
    }

    /// Draw; `now` is in seconds.
    pub fn frame(&mut self, now: f64) -> Wants {
        self.woken.store(false, Ordering::Relaxed);
        let size = vec2(self.size.0 as f32 / self.scale, self.size.1 as f32 / self.scale);
        self.driver.run(&mut self.app, size, self.scale, now);
        let start = Instant::now();
        let drawn = self.surface.present(&mut self.driver, || ()) != Shown::Again;
        if !self.webgl {
            let painting = self.painting.clone();
            self.surface.on_painted(move || painting.store(start.elapsed().as_micros() as u32, Ordering::Relaxed));
        }
        let out = &mut self.driver.ui.out;
        let mut next = out.redraw_at.map(|t| (t - now).max(0.0));
        if !drawn {
            next = Some(next.map_or(BREATH, |t| t.min(BREATH)));
        }
        Wants {
            next,
            title: out.title.take(),
            cursor: css(out.cursor),
            typing: out.ime.map(|r| [r.x, r.y, r.w, r.h]),
            quit: out.quit,
            full_screen: out.full_screen,
            install: out.install,
            stay_awake: out.stay_awake,
        }
    }

    /// Where something with a name is, for tests that press it.
    pub fn place_of(&self, name: &str) -> Option<[f32; 4]> {
        self.driver.ui.names().get(name).map(|r| [r.x, r.y, r.w, r.h])
    }

    fn push(&mut self, e: Event) {
        self.driver.push(e);
    }

    /// The modifier keys as every event of the page reports them.
    pub fn mods(&mut self, mods: Mods) {
        if mods != self.mods {
            self.mods = mods;
            self.push(Event::Mods(mods));
        }
    }

    pub fn pointer(&mut self, at: Option<Vec2>) {
        self.push(at.map_or(Event::PointerLeft, Event::PointerMoved));
    }

    pub fn touch(&mut self, finger: u64, what: Touch, at: Vec2) {
        self.push(Event::Touch { finger, what, at });
    }

    /// The screen is made for fingers.
    pub fn fingers(&mut self, on: bool) {
        self.push(Event::Fingers(on));
    }

    /// Numbered as in the DOM.
    pub fn button(&mut self, button: u8, pressed: bool) {
        let button = match button {
            0 => MouseButton::Primary,
            1 => MouseButton::Middle,
            2 => MouseButton::Secondary,
            _ => return,
        };
        self.push(Event::Button { button, pressed });
    }

    pub fn scroll(&mut self, delta: Vec2, precise: bool) {
        if delta != Vec2::ZERO {
            self.push(Event::Scroll { delta, precise });
        }
    }

    pub fn pinch(&mut self, by: f32) {
        if by.is_finite() && by > 0.0 && by != 1.0 {
            self.push(Event::Pinch(by));
        }
    }

    /// `key` and `code` as in the DOM.
    pub fn key(&mut self, key: &str, code: &str, pressed: bool, repeat: bool) {
        let mods = self.mods;
        if let Some(k) = translate(key, code, mods) {
            let e = KeyEvent { key: k, pressed, repeat, mods, position: position(code) };
            self.push(Event::Key(e));
        }
        // Named keys have longer names.
        let typed = key.chars().count() == 1;
        if typed && pressed && !mods.cmd && !mods.ctrl {
            self.push(Event::Text(key.into()));
        }
    }

    /// Text that an input method is still working on.
    pub fn preedit(&mut self, text: &str) {
        self.push(Event::Preedit(text.into()));
    }

    /// Text from an input method.
    pub fn text(&mut self, text: &str) {
        self.push(Event::Text(text.into()));
    }

    /// The browser shows its clipboard only when the user pastes: then it
    /// comes with the keys.
    pub fn paste(&mut self, text: &str) {
        if let Ok(mut c) = self.clipboard.lock() {
            *c = text.into();
        }
        let mods = Mods { cmd: true, ..Mods::NONE };
        for pressed in [true, false] {
            self.push(Event::Key(KeyEvent { key: Key::Char('v'), pressed, repeat: false, mods, position: Some('v') }));
        }
    }

    pub fn focus_lost(&mut self) {
        self.mods = Mods::NONE;
        self.push(Event::FocusLost);
    }

    pub fn files_hovering(&mut self, on: bool) {
        self.push(Event::FilesHovering(on));
    }

    pub fn files_dropped(&mut self, files: Vec<PathBuf>, at: Vec2) {
        self.push(Event::PointerMoved(at));
        self.push(Event::FilesDropped(files));
    }
}

fn css(c: Cursor) -> &'static str {
    match c {
        Cursor::Default => "default",
        Cursor::None => "none",
        Cursor::Pointer => "pointer",
        Cursor::Text => "text",
        Cursor::Grab => "grab",
        Cursor::Grabbing => "grabbing",
        Cursor::Crosshair => "crosshair",
        Cursor::Move => "move",
        Cursor::ResizeX => "ew-resize",
        Cursor::ResizeY => "ns-resize",
        Cursor::ResizeXY => "nwse-resize",
        Cursor::NotAllowed => "not-allowed",
        Cursor::ZoomIn => "zoom-in",
        Cursor::ZoomOut => "zoom-out",
        Cursor::Copy => "copy",
    }
}

/// Letters and digits are what is on the key, also with ⌥, which makes other
/// characters of them; symbols are what is typed.
fn translate(key: &str, code: &str, mods: Mods) -> Option<Key> {
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c == ' ' {
            return Some(Key::Space);
        }
        let on_key = position(code).filter(|c| c.is_ascii_alphanumeric());
        let c = if mods.alt || (mods.shift && c.is_ascii_punctuation() && mods.cmd) { on_key.unwrap_or(c) } else { c };
        return Some(Key::Char(latin(c, position(code))));
    }
    Some(match key {
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        "Tab" => Key::Tab,
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "ArrowLeft" => Key::Left,
        "ArrowRight" => Key::Right,
        "ArrowUp" => Key::Up,
        "ArrowDown" => Key::Down,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "Dead" => Key::Char(position(code)?),
        f => Key::F(f.strip_prefix('F')?.parse().ok()?),
    })
}

/// The character on a US keyboard, for musical typing.
fn position(code: &str) -> Option<char> {
    Some(match code {
        "Semicolon" => ';',
        "Quote" => '\'',
        "Comma" => ',',
        "Period" => '.',
        "Slash" => '/',
        "BracketLeft" => '[',
        "BracketRight" => ']',
        "Minus" => '-',
        "Equal" => '=',
        name => {
            let c = name.strip_prefix("Key").or(name.strip_prefix("Digit")).filter(|c| c.len() == 1)?;
            c.chars().next()?.to_ascii_lowercase()
        }
    })
}
