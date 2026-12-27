use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;

use anyhow::Result;

use crate::geom::{Rect, Vec2, vec2};
use crate::gfx::{Offscreen, write_png};
use crate::shell::{App, Driver};
use crate::ui::{Event, Key, KeyEvent, MemoryClipboard, Mods, MouseButton, Shortcut, Touch, Ui, Waker};

/// Length of a virtual frame.
const FRAME: f64 = 1.0 / 60.0;

enum Step {
    Event(Event),
    Wait(f64),
}

/// Runs an [`App`] without a window: scripted input, a virtual clock, and
/// screenshots. Animations are deterministic.
///
/// Script methods queue input; [`Headless::frame`] plays it.
///
/// ```no_run
/// # use innards_ui::*;
/// # fn main() -> anyhow::Result<()> {
/// # let mut app = View(|_: &mut Ui| ());
/// let mut h = Headless::new(1280, 800, 2.0)?;
/// h.frame(&mut app); // lay out
/// h.click(vec2(40.0, 20.0)).wait(200).key("cmd+k").type_text("rev");
/// h.frame(&mut app);
/// h.screenshot("/tmp/palette.png".as_ref())?;
/// # Ok(())
/// # }
/// ```
pub struct Headless {
    driver: Driver,
    steps: VecDeque<Step>,
    size: Vec2,
    scale: f32,
    now: f64,
    pointer: Vec2,
    gpu: Option<Offscreen>,
}

impl Headless {
    /// `width`×`height` logical pixels at `scale` physical pixels each. The
    /// GPU is only touched by the first screenshot.
    pub fn new(width: u32, height: u32, scale: f32) -> Result<Self> {
        let waker = Waker(Arc::new(|| {}));
        Ok(Self {
            driver: Driver::new(Box::<MemoryClipboard>::default(), waker)?,
            steps: VecDeque::new(),
            size: vec2(width as f32, height as f32),
            scale,
            now: 1.0,
            pointer: vec2(-1e6, -1e6),
            gpu: None,
        })
    }

    /// Change the size of the "window".
    pub fn resize(&mut self, width: u32, height: u32) {
        self.size = vec2(width as f32, height as f32);
    }

    // --- script ----------------------------------------------------------

    /// Queue any event.
    pub fn event(&mut self, e: Event) -> &mut Self {
        self.steps.push_back(Step::Event(e));
        self
    }
    pub fn move_to(&mut self, p: impl Into<Vec2>) -> &mut Self {
        self.pointer = p.into();
        self.event(Event::PointerMoved(self.pointer))
    }
    pub fn press(&mut self, button: MouseButton) -> &mut Self {
        let pressed = true;
        self.event(Event::Button { button, pressed })
    }
    pub fn release(&mut self, button: MouseButton) -> &mut Self {
        let pressed = false;
        self.event(Event::Button { button, pressed })
    }
    pub fn click(&mut self, p: impl Into<Vec2>) -> &mut Self {
        self.move_to(p);
        self.press(MouseButton::Primary)
            .release(MouseButton::Primary)
    }
    pub fn double_click(&mut self, p: impl Into<Vec2>) -> &mut Self {
        let p = p.into();
        self.click(p).click(p)
    }
    pub fn right_click(&mut self, p: impl Into<Vec2>) -> &mut Self {
        self.move_to(p);
        self.press(MouseButton::Secondary)
            .release(MouseButton::Secondary)
    }
    /// Press at `from`, move to `to` in steps, release.
    pub fn drag(&mut self, from: impl Into<Vec2>, to: impl Into<Vec2>) -> &mut Self {
        self.drag_hold(from, to).release(MouseButton::Primary)
    }
    /// Like [`Headless::drag`] without releasing, to look at the middle.
    pub fn drag_hold(&mut self, from: impl Into<Vec2>, to: impl Into<Vec2>) -> &mut Self {
        let (from, to) = (from.into(), to.into());
        self.move_to(from).press(MouseButton::Primary);
        for i in 1..=8 {
            self.move_to(from.lerp(to, i as f32 / 8.0)).wait(16);
        }
        self
    }
    /// Hold modifiers for what follows; `mods(Mods::NONE)` lets go.
    pub fn mods(&mut self, mods: Mods) -> &mut Self {
        self.event(Event::Mods(mods))
    }
    /// Press and release a key, e.g. `"cmd+shift+z"`, `"space"`, `"a"`.
    ///
    /// # Panics
    /// If the notation is wrong.
    pub fn key(&mut self, shortcut: &str) -> &mut Self {
        let s = Shortcut::parse(shortcut).unwrap_or_else(|| panic!("bad key {shortcut:?}"));
        self.event(Event::Mods(s.mods));
        self.key_event(s.key, true, s.mods);
        // Like the system, plain keys also type their character.
        if !s.mods.cmd && !s.mods.ctrl {
            let typed = match s.key {
                Key::Char(c) if s.mods.shift => Some(c.to_uppercase().to_string()),
                Key::Char(c) => Some(c.to_string()),
                Key::Space => Some(" ".into()),
                _ => None,
            };
            if let Some(t) = typed {
                self.event(Event::Text(t));
            }
        }
        self.key_event(s.key, false, s.mods);
        self.event(Event::Mods(Mods::NONE))
    }
    /// A single key going down or up, for holding notes.
    pub fn key_event(&mut self, key: Key, pressed: bool, mods: Mods) -> &mut Self {
        let position = match key {
            Key::Char(c) => Some(c),
            _ => None,
        };
        self.event(Event::Key(KeyEvent {
            key,
            pressed,
            repeat: false,
            mods,
            position,
        }))
    }
    pub fn type_text(&mut self, text: &str) -> &mut Self {
        for c in text.chars() {
            let key = if c == ' ' {
                Key::Space
            } else {
                Key::Char(c.to_ascii_lowercase())
            };
            self.key_event(key, true, Mods::NONE);
            self.event(Event::Text(c.to_string()));
            self.key_event(key, false, Mods::NONE);
        }
        self
    }
    /// Two-finger scroll at the pointer; positive = content moves right /
    /// down, as with natural scrolling.
    pub fn scroll(&mut self, dx: f32, dy: f32) -> &mut Self {
        self.event(Event::Scroll {
            delta: vec2(dx, dy),
            precise: true,
        })
    }
    pub fn pinch(&mut self, factor: f32) -> &mut Self {
        self.event(Event::Pinch(factor))
    }
    // Fingers: numbered from 0, each down until it goes up.
    pub fn finger(&mut self, finger: u64, what: Touch, at: impl Into<Vec2>) -> &mut Self {
        self.event(Event::Touch { finger, what, at: at.into() })
    }
    pub fn tap(&mut self, p: impl Into<Vec2>) -> &mut Self {
        let p = p.into();
        self.finger(0, Touch::Down, p).wait(60).finger(0, Touch::Up, p).wait(16)
    }
    pub fn double_tap(&mut self, p: impl Into<Vec2>) -> &mut Self {
        let p = p.into();
        self.tap(p).wait(60).tap(p)
    }
    /// Rest on `p` until the ring closes, and let go.
    pub fn long_press(&mut self, p: impl Into<Vec2>) -> &mut Self {
        let p = p.into();
        self.finger(0, Touch::Down, p).wait(500).finger(0, Touch::Up, p).wait(16)
    }
    /// One finger from `from` to `to`, stopping there; `rest` makes it pick up
    /// what it is on first.
    pub fn swipe(&mut self, from: impl Into<Vec2>, to: impl Into<Vec2>, rest: bool) -> &mut Self {
        let to = to.into();
        self.swipe_hold(from, to, rest).finger(0, Touch::Up, to).wait(16)
    }
    /// Like [`Headless::swipe`] without lifting the finger.
    pub fn swipe_hold(&mut self, from: impl Into<Vec2>, to: impl Into<Vec2>, rest: bool) -> &mut Self {
        let (from, to) = (from.into(), to.into());
        self.finger(0, Touch::Down, from).wait(if rest { 500 } else { 16 });
        for i in 1..=10 {
            self.finger(0, Touch::Moved, from.lerp(to, i as f32 / 10.0)).wait(16);
        }
        self.wait(120)
    }
    /// Two fingers, each from one point to another.
    pub fn two_fingers(&mut self, a: (Vec2, Vec2), b: (Vec2, Vec2)) -> &mut Self {
        self.finger(0, Touch::Down, a.0).finger(1, Touch::Down, b.0).wait(16);
        for i in 1..=10 {
            let t = i as f32 / 10.0;
            self.finger(0, Touch::Moved, a.0.lerp(a.1, t)).finger(1, Touch::Moved, b.0.lerp(b.1, t)).wait(16);
        }
        self.wait(120).finger(0, Touch::Up, a.1).finger(1, Touch::Up, b.1).wait(16)
    }
    /// A short tap with `n` fingers around `p`.
    pub fn tap_with(&mut self, n: u64, p: impl Into<Vec2>) -> &mut Self {
        let p = p.into();
        let at = |i: u64| p + vec2(70.0 * i as f32 - 35.0 * (n - 1) as f32, 0.0);
        for i in 0..n {
            self.finger(i, Touch::Down, at(i)).wait(16);
        }
        self.wait(30);
        for i in 0..n {
            self.finger(i, Touch::Up, at(i));
        }
        self.wait(16)
    }
    /// Let virtual time pass at 60 frames per second.
    pub fn wait(&mut self, ms: u32) -> &mut Self {
        self.steps.push_back(Step::Wait(ms as f64 / 1000.0));
        self
    }

    // --- running ------------------------------------------------------------

    /// Play the queued script, then draw one more frame.
    pub fn frame(&mut self, app: &mut dyn App) -> &mut Self {
        while let Some(step) = self.steps.pop_front() {
            match step {
                Step::Event(e) => self.driver.push(e),
                Step::Wait(seconds) => {
                    let until = self.now + seconds;
                    while self.now + 1e-9 < until {
                        self.now = (self.now + FRAME).min(until);
                        self.step(app);
                    }
                }
            }
        }
        self.now += FRAME;
        self.step(app);
        self
    }

    fn step(&mut self, app: &mut dyn App) {
        self.driver.run(app, self.size, self.scale, self.now);
    }

    /// Run frames until nothing asks to be redrawn, at most `ms`. Returns
    /// whether it came to rest.
    pub fn settle(&mut self, app: &mut dyn App, ms: u32) -> bool {
        self.frame(app);
        let until = self.now + ms as f64 / 1000.0;
        while self.now < until {
            if !self.wants_redraw() {
                return true;
            }
            self.now += FRAME;
            self.step(app);
        }
        !self.wants_redraw()
    }

    /// The last frame asked for another one right away.
    pub fn wants_redraw(&self) -> bool {
        let at = self.driver.ui.out.redraw_at;
        at.is_some_and(|t| t <= self.now + FRAME)
    }

    // --- looking --------------------------------------------------------------

    /// Save the last frame as a PNG.
    pub fn screenshot(&mut self, path: &Path) -> Result<()> {
        let size = self.pixel_size();
        let pixels = self.pixels()?;
        write_png(path, &pixels, size)
    }
    pub fn pixel_size(&self) -> (u32, u32) {
        let px = |v: f32| (v * self.scale).round() as u32;
        (px(self.size.x), px(self.size.y))
    }
    /// Draw the last frame on the GPU without looking at it, and wait for it.
    /// Returns the GPU's time in milliseconds, if it can tell.
    pub fn render(&mut self) -> Result<Option<f32>> {
        let size = self.pixel_size();
        let gpu = match &mut self.gpu {
            Some(g) => g,
            None => self.gpu.insert(Offscreen::new()?),
        };
        gpu.draw(&mut self.driver.ui.p, size);
        Ok(gpu.gpu_time_ms())
    }
    /// RGBA pixels of the last frame.
    pub fn pixels(&mut self) -> Result<Vec<u8>> {
        let size = self.pixel_size();
        let gpu = match &mut self.gpu {
            Some(g) => g,
            None => self.gpu.insert(Offscreen::new()?),
        };
        gpu.pixels(&mut self.driver.ui.p, size)
    }
    /// Where the widget with this label was in the last frame.
    pub fn find(&self, name: &str) -> Option<Rect> {
        self.driver.ui.names().get(name).copied()
    }
    /// What the last picture asked of the window: to fill the screen, or no
    /// longer.
    pub fn wants_full_screen(&self) -> Option<bool> {
        self.driver.ui.out.full_screen
    }
    /// Would the window stay where it is if something were dragged now?
    pub fn holds_window(&self) -> bool {
        self.driver.ui.out.hold_window
    }
    /// As in a browser that offers to install the page.
    pub fn can_install(&mut self, yes: bool) {
        self.driver.ui.set_can_install(yes);
    }
    /// Did the last picture ask to install the program?
    pub fn wants_install(&self) -> bool {
        self.driver.ui.out.install
    }
    /// Labels and places of all widgets of the last frame.
    pub fn names(&self) -> impl Iterator<Item = (&str, Rect)> {
        self.driver.ui.names().iter().map(|(n, r)| (n.as_str(), *r))
    }
    /// Click the widget with this label.
    ///
    /// # Panics
    /// If the last frame had no such widget.
    pub fn click_on(&mut self, name: &str) -> &mut Self {
        let r = self.find(name).unwrap_or_else(|| {
            let mut known: Vec<_> = self.driver.ui.names().keys().collect();
            known.sort();
            panic!("no widget {name:?}; there are {known:?}")
        });
        self.click(r.center())
    }
    /// The context, e.g. to look at the cursor or clipboard.
    pub fn ui(&mut self) -> &mut Ui {
        &mut self.driver.ui
    }
    pub fn cursor(&self) -> crate::ui::Cursor {
        self.driver.ui.out.cursor
    }
    pub fn quit_requested(&self) -> bool {
        self.driver.ui.out.quit
    }
}
