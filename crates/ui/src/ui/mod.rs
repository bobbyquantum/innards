//! The immediate-mode context: ids, input routing, focus, animation, layers.

mod anim;
mod clipboard;
mod command;
mod id;
mod input;
mod popup;
mod response;
#[cfg_attr(target_family = "wasm", path = "system_clipboard_web.rs")]
#[cfg_attr(windows, path = "system_clipboard_windows.rs")]
mod system_clipboard;
mod toast;
mod tooltip;
mod touch;

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::Result;

pub use anim::Spring;
pub use clipboard::{Clipboard, MemoryClipboard};
pub use system_clipboard::SystemClipboard;
pub use command::{Command, CommandInfo};
pub use id::Id;
pub(crate) use id::IdSource;
pub(crate) use input::latin;
pub use input::{Cursor, Event, Key, KeyEvent, Mods, MouseButton, Shortcut};
pub use popup::Placement;
pub(crate) use popup::popup_plate;
pub use response::{Edit, Response, Sense};
pub use toast::{Toast, ToastKind};
pub use tooltip::Tip;
pub use touch::Touch;

use crate::color::Color;
use crate::geom::{Rect, Transform, Vec2, rect, vec2};
use crate::gfx::{Painter, layer};
use crate::theme::{self, Hue};

const DOUBLE_CLICK_TIME: f64 = 0.35;
const DOUBLE_TAP_TIME: f64 = 0.42;
const DRAG_THRESHOLD: f32 = 3.0;
/// Scrolling sticks to where it began until it pauses this long.
const SCROLL_STICK: f64 = 0.18;
const NOWHERE: Vec2 = vec2(-1e6, -1e6);

/// A rectangle that reacts to the pointer, in window coordinates.
#[derive(Clone, Copy, Debug)]
struct Area {
    id: Id,
    rect: Rect,
    layer: i32,
    sense: Sense,
}

/// The areas under the pointer, by what they are for.
#[derive(Default, PartialEq)]
struct Hot {
    press: Option<Id>,
    press_sense: Sense,
    hover: Vec<Id>,
    scroll: Option<Id>,
    drop: Option<Id>,
}

/// The widget that the pressed mouse button belongs to.
struct Active {
    id: Id,
    button: MouseButton,
    origin: Vec2,
    started: bool,
    just_started: bool,
    dragging: bool,
    delta: Vec2,
    released: bool,
    sense: Sense,
}

struct DragPayload {
    data: Rc<dyn Any>,
    label: String,
    hue: Hue,
    dropped: bool,
}

/// What the shell must do after a frame.
#[derive(Debug, Default)]
pub(crate) struct Output {
    pub cursor: Cursor,
    /// Time at which the next frame is wanted; `Some(0.0)` = at once.
    pub redraw_at: Option<f64>,
    pub ime: Option<Rect>,
    pub title: Option<String>,
    pub quit: bool,
    pub drag_window: bool,
    /// The pointer is on something in the title bar that is no handle for the
    /// window.
    pub hold_window: bool,
    pub zoom_window: bool,
    /// Fill the screen, or no longer.
    pub full_screen: Option<bool>,
    /// Offer to install the program.
    pub install: bool,
    /// Somebody watches without touching anything.
    pub stay_awake: bool,
}

/// Wakes the window from another thread, e.g. when the engine has news.
#[derive(Clone)]
pub struct Waker(pub(crate) std::sync::Arc<dyn Fn() + Send + Sync>);

impl Waker {
    pub fn new(f: impl Fn() + Send + Sync + 'static) -> Self {
        Self(std::sync::Arc::new(f))
    }

    pub fn wake(&self) {
        (self.0)();
    }
}

/// The context passed to every widget and view.
///
/// Draw through [`Ui::p`]. Changes of clip, transform and layer made there
/// also apply to hit testing.
pub struct Ui {
    pub p: Painter,
    // input
    pointer: Vec2,
    /// Where it was last, if it has left.
    pointer_last: Vec2,
    pointer_moved: bool,
    mods: Mods,
    /// Held by a switch on the screen.
    held_mods: Mods,
    fingers: touch::Fingers,
    keys: Vec<(KeyEvent, bool)>,
    keys_down: Vec<Key>,
    /// The same by position on the keyboard, whatever they type.
    places_down: Vec<char>,
    text: Vec<TextInput>,
    preedit: String,
    scroll: Vec2,
    scroll_precise: bool,
    pinch: f32,
    clicks: u32,
    last_press: (f64, Vec2),
    pressed_button: Option<MouseButton>,
    primary_down: bool,
    secondary_hit: Option<Id>,
    files_hovering: bool,
    files_dropped: Vec<PathBuf>,
    // routing
    areas: Vec<Area>,
    shown_areas: Vec<Area>,
    hot: Hot,
    active: Option<Active>,
    scroll_lock: Option<(Id, f64)>,
    focus: Option<Id>,
    focus_visible: bool,
    text_focus: Option<Id>,
    text_focus_seen: bool,
    digits_wanted: Option<Id>,
    digits_seen: bool,
    /// Names of keys count as numbers: "F#3".
    note_wanted: bool,
    drag: Option<DragPayload>,
    // identity and state
    ids: Vec<Id>,
    state: HashMap<(TypeId, Id), Box<dyn Any>>,
    springs: HashMap<Id, Spring>,
    names: HashMap<String, Rect>,
    popups: popup::Popups,
    commands: command::Registry,
    tooltip: tooltip::Tooltips,
    toasts: toast::Toasts,
    // time and output
    time: f64,
    dt: f32,
    asked_for_frame: bool,
    clipboard: Box<dyn Clipboard>,
    waker: Waker,
    titlebar: Rect,
    full_screen: Option<bool>,
    can_install: bool,
    pub(crate) out: Output,
}

/// A piece of keyboard input for the focused text field, in order.
#[derive(Clone, Debug)]
pub(crate) enum TextInput {
    Key(KeyEvent),
    Text(String),
}

impl Ui {
    pub(crate) fn new(clipboard: Box<dyn Clipboard>, waker: Waker) -> Result<Self> {
        Ok(Self {
            p: Painter::new()?,
            pointer: NOWHERE,
            pointer_last: NOWHERE,
            pointer_moved: false,
            mods: Mods::NONE,
            held_mods: Mods::NONE,
            fingers: Default::default(),
            keys: Vec::new(),
            keys_down: Vec::new(),
            places_down: Vec::new(),
            text: Vec::new(),
            preedit: String::new(),
            scroll: Vec2::ZERO,
            scroll_precise: true,
            pinch: 1.0,
            clicks: 0,
            last_press: (-1.0, NOWHERE),
            pressed_button: None,
            primary_down: false,
            secondary_hit: None,
            files_hovering: false,
            files_dropped: Vec::new(),
            areas: Vec::new(),
            shown_areas: Vec::new(),
            hot: Hot::default(),
            active: None,
            scroll_lock: None,
            focus: None,
            focus_visible: false,
            text_focus: None,
            text_focus_seen: false,
            digits_wanted: None,
            digits_seen: false,
            note_wanted: false,
            drag: None,
            ids: vec![Id::new("root")],
            state: HashMap::new(),
            springs: HashMap::new(),
            names: HashMap::new(),
            popups: Default::default(),
            commands: Default::default(),
            tooltip: Default::default(),
            toasts: Default::default(),
            time: 0.0,
            dt: 0.0,
            asked_for_frame: false,
            clipboard,
            waker,
            titlebar: Rect::ZERO,
            full_screen: None,
            can_install: false,
            out: Output::default(),
        })
    }

    // === frame ==========================================================

    /// Start a frame: take in events and find out which widgets, as they
    /// are on screen now, they belong to.
    pub(crate) fn begin(
        &mut self,
        size: Vec2,
        scale: f32,
        now: f64,
        events: impl IntoIterator<Item = Event>,
    ) {
        // After a pause there is no meaningful frame time.
        let longest = if self.asked_for_frame {
            1.0 / 15.0
        } else {
            1.0 / 60.0
        };
        self.dt = ((now - self.time) as f32).clamp(0.0, longest);
        self.time = now;
        self.out = Output::default();
        self.p.begin(size, scale);
        self.ids.truncate(1);
        self.names.clear();
        self.keys.clear();
        self.text.clear();
        self.scroll = Vec2::ZERO;
        self.pointer_moved = false;
        self.pinch = 1.0;
        self.pressed_button = None;
        self.secondary_hit = None;
        self.files_dropped.clear();
        self.commands.begin();
        self.popups.begin();
        if let Some(a) = &mut self.active {
            a.delta = Vec2::ZERO;
            a.just_started = false;
            a.started = false;
        }
        if self.active.as_ref().is_some_and(|a| a.released) {
            self.active = None;
        }
        self.text_focus = self.focus.filter(|_| self.text_focus_seen);
        self.text_focus_seen = false;
        self.digits_wanted = self.digits_wanted.filter(|_| self.digits_seen);
        self.digits_seen = false;
        for e in events {
            self.event(e);
        }
        self.hot = self.hit_test(self.pointer);
        self.route_special_keys();
    }

    fn event(&mut self, e: Event) {
        match e {
            Event::PointerMoved(p) => {
                let d = p - self.pointer;
                self.pointer = p;
                self.pointer_last = p;
                self.pointer_moved = true;
                if let Some(a) = &mut self.active {
                    a.delta += d;
                    let need = if a.sense.has(Sense(4)) {
                        0.0
                    } else {
                        DRAG_THRESHOLD
                    };
                    let moved = (p - a.origin).len() > need;
                    if !a.dragging && moved && a.sense.has(Sense::DRAG) {
                        a.dragging = true;
                        a.just_started = true;
                        // Nothing may get lost to the threshold.
                        a.delta = p - a.origin;
                    }
                }
            }
            Event::PointerLeft => {
                if self.active.is_none() {
                    self.pointer = NOWHERE;
                }
            }
            Event::Button { button, pressed } => self.button(button, pressed),
            Event::Scroll { delta, precise } => {
                self.scroll += delta;
                self.scroll_precise = precise;
                self.lock_scroll();
            }
            Event::Pinch(k) => {
                self.pinch *= k;
                self.lock_scroll();
            }
            Event::Mods(m) => self.mods = m,
            Event::Key(k) => {
                self.keys_down.retain(|d| *d != k.key);
                self.places_down.retain(|d| Some(*d) != k.position);
                if k.pressed {
                    self.keys_down.push(k.key);
                    self.places_down.extend(k.position);
                }
                self.keys.push((k, false));
                self.text.push(TextInput::Key(k));
            }
            Event::Text(t) => {
                self.preedit.clear();
                self.text.push(TextInput::Text(t));
            }
            Event::Preedit(t) => self.preedit = t,
            Event::FocusLost => {
                self.mods = Mods::NONE;
                self.keys_down.clear();
                self.places_down.clear();
                self.preedit.clear();
                self.fingers.forget();
                self.button(MouseButton::Primary, false);
                self.button(MouseButton::Middle, false);
            }
            // The driver has translated them.
            Event::Touch { .. } => {}
            Event::Fingers(on) => self.fingers.on = on,
            Event::FilesHovering(on) => self.files_hovering = on,
            Event::FilesDropped(files) => {
                self.files_hovering = false;
                self.files_dropped = files;
            }
        }
    }

    fn lock_scroll(&mut self) {
        let id = match self.scroll_lock {
            Some((id, until)) if self.time < until => Some(id),
            _ => self.hit_test(self.pointer).scroll,
        };
        self.scroll_lock = id.map(|id| (id, self.time + SCROLL_STICK));
    }

    fn button(&mut self, button: MouseButton, pressed: bool) {
        if !pressed {
            if button == MouseButton::Primary {
                self.primary_down = false;
            }
            if let Some(a) = &mut self.active
                && a.button == button
            {
                a.released = true;
            }
            if let Some(d) = &mut self.drag {
                d.dropped = true;
            }
            return;
        }
        // ctrl-click is the right button for one-button mice.
        let button = if button == MouseButton::Primary && self.mods.ctrl {
            MouseButton::Secondary
        } else {
            button
        };
        self.pressed_button = Some(button);
        let hot = self.hit_test(self.pointer);
        self.tooltip.dismiss();
        self.popups.press_outside(self.pointer);
        if button == MouseButton::Secondary {
            self.secondary_hit = hot.press;
            return;
        }
        let (at, pos) = self.last_press;
        let again = button == MouseButton::Primary
            && self.time - at < if self.fingers.on { DOUBLE_TAP_TIME } else { DOUBLE_CLICK_TIME }
            && pos.distance(self.pointer) < if self.fingers.on { 24.0 } else { 5.0 };
        self.clicks = if again { self.clicks + 1 } else { 1 };
        self.last_press = (self.time, self.pointer);
        if button == MouseButton::Primary {
            self.primary_down = true;
            self.focus_visible = false;
            let takes = hot.press_sense.has(Sense::FOCUS);
            if hot.press != self.focus {
                self.focus = hot.press.filter(|_| takes);
                self.text_focus = None;
            }
        }
        if self.active.is_none()
            && let Some(id) = hot.press
        {
            self.active = Some(Active {
                id,
                button,
                origin: self.pointer,
                started: true,
                just_started: false,
                dragging: false,
                delta: Vec2::ZERO,
                released: false,
                sense: hot.press_sense,
            });
        }
    }

    fn hit_test(&self, p: Vec2) -> Hot {
        let mut hot = Hot::default();
        // Topmost first: `shown_areas` is sorted by layer, then order.
        for a in self.shown_areas.iter().rev().filter(|a| a.rect.contains(p)) {
            if hot.press.is_none() && a.sense.has(Sense::CLICK | Sense::DRAG | Sense::BLOCK) {
                hot.press = Some(a.id);
                hot.press_sense = a.sense;
            }
            if !a.sense.has(Sense::CLICK | Sense::DRAG) {
                hot.hover.push(a.id);
            }
            if a.sense.has(Sense::SCROLL) && hot.scroll.is_none() {
                hot.scroll = Some(a.id);
            }
            if a.sense.has(Sense::DROP) && hot.drop.is_none() {
                hot.drop = Some(a.id);
            }
            if a.sense.has(Sense::BLOCK) {
                break;
            }
        }
        hot
    }

    /// Escape closes popups, Tab moves the focus.
    fn route_special_keys(&mut self) {
        for i in 0..self.keys.len() {
            let (k, _) = self.keys[i];
            if !k.pressed {
                continue;
            }
            if k.key == Key::Escape {
                if self.drag.take().is_some() || self.popups.pop() {
                    self.keys[i].1 = true;
                } else if self.focus.is_some() && self.text_focus.is_none() {
                    self.focus = None;
                    self.keys[i].1 = true;
                }
            }
            let plain = !k.mods.cmd && !k.mods.alt && !k.mods.ctrl;
            let taken = self.focus.is_none() && self.commands.uses(&k);
            if k.key == Key::Tab && plain && !taken {
                self.keys[i].1 = true;
                self.move_focus(k.mods.shift);
            }
        }
    }

    fn move_focus(&mut self, back: bool) {
        let floor = self.popups.top_layer().unwrap_or(i32::MIN);
        let stops: Vec<Id> = self
            .shown_areas
            .iter()
            .filter(|a| a.sense.has(Sense::FOCUS | Sense::TAB) && a.layer >= floor)
            .map(|a| a.id)
            .collect();
        if stops.is_empty() {
            return;
        }
        let n = stops.len();
        let at = self.focus.and_then(|f| stops.iter().position(|s| *s == f));
        let next = match (at, back) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        };
        self.focus = Some(stops[next]);
        self.focus_visible = true;
        self.text_focus = None;
    }

    /// Finish a frame: draw what floats above everything and take over the
    /// new layout for hit testing.
    pub(crate) fn end(&mut self) {
        self.draw_drag_ghost();
        self.end_tooltips();
        self.end_touch();
        self.end_toasts();
        if self.drag.as_ref().is_some_and(|d| d.dropped) {
            self.drag = None;
            self.request_redraw();
        }
        self.popups.end();
        self.commands.end();
        self.shown_areas = std::mem::take(&mut self.areas);
        self.shown_areas.sort_by_key(|a| a.layer);
        if let Some(a) = &self.active {
            // The widget is gone: so is the gesture.
            if !self.shown_areas.iter().any(|s| s.id == a.id) {
                self.active = None;
            }
        }
        if self
            .focus
            .is_some_and(|f| !self.shown_areas.iter().any(|s| s.id == f))
        {
            self.focus = None;
        }
        let settled = self.hit_test(self.pointer) == self.hot;
        if !settled || self.p.fonts.overflowed() || self.active.as_ref().is_some_and(|a| a.released)
        {
            self.request_redraw();
        }
        self.asked_for_frame = self
            .out
            .redraw_at
            .is_some_and(|t| t <= self.time + 1.0 / 30.0);
    }

    // === the window ======================================================

    /// The whole window in logical pixels.
    pub fn window(&self) -> Rect {
        let s = self.p.size();
        rect(0.0, 0.0, s.x, s.y)
    }
    /// Area taken by the window's close/minimise/zoom buttons, if they are
    /// drawn over the content: keep it free. Zero size otherwise.
    pub fn titlebar_buttons(&self) -> Rect {
        self.titlebar
    }
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn set_titlebar(&mut self, r: Rect) {
        self.titlebar = r;
    }
    /// Make `r` (typically the empty part of the top bar) move the window;
    /// call it *before* the widgets on it. Double-click zooms.
    pub fn window_drag_area(&mut self, r: Rect) {
        let id = self.id("window drag area");
        let resp = self.interact(id, r, Sense::CLICK);
        let free = resp.hovered || self.pointer().is_none_or(|p| !r.contains(p) || self.titlebar.contains(p));
        self.out.hold_window = !free;
        if resp.double_clicked {
            self.out.zoom_window = true;
        } else if resp.pressed {
            self.out.drag_window = true;
        }
    }
    /// Does the window fill the screen? `None` where it never can.
    pub fn full_screen(&self) -> Option<bool> {
        self.full_screen
    }
    pub(crate) fn set_full_screen(&mut self, on: Option<bool>) {
        self.full_screen = on;
    }
    /// Fill the screen, or stop that. In a web page only right after a click
    /// or a key.
    pub fn request_full_screen(&mut self, on: bool) {
        self.out.full_screen = Some(on);
    }
    /// Would the browser make a program of this page, with a window of its
    /// own? Never where it is one already.
    pub fn can_install(&self) -> bool {
        self.can_install
    }
    pub(crate) fn set_can_install(&mut self, yes: bool) {
        self.can_install = yes;
    }
    /// Let the browser ask whether to install it. Only right after a click or
    /// a key.
    pub fn request_install(&mut self) {
        self.out.install = true;
    }
    /// The screen stays on until a frame doesn't ask for it.
    pub fn stay_awake(&mut self) {
        self.out.stay_awake = true;
    }
    pub fn set_title(&mut self, title: impl Into<String>) {
        self.out.title = Some(title.into());
    }
    /// Close the window and return from `run_window`.
    pub fn quit(&mut self) {
        self.out.quit = true;
    }
    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }

    // === time ============================================================

    /// Seconds since the start. Virtual in the headless driver.
    pub fn time(&self) -> f64 {
        self.time
    }
    /// Seconds since the last frame (clamped after idling).
    pub fn dt(&self) -> f32 {
        self.dt
    }
    /// Ask for another frame right after this one. Without it, nothing is
    /// drawn until something happens.
    pub fn request_redraw(&mut self) {
        self.out.redraw_at = Some(0.0);
    }
    pub fn request_redraw_after(&mut self, seconds: f32) {
        let at = self.time + seconds as f64;
        self.out.redraw_at = Some(self.out.redraw_at.map_or(at, |t| t.min(at)));
    }

    /// The value for `id` springing towards `target`. The first call returns
    /// `target` at once.
    pub fn animate(&mut self, id: Id, target: f32) -> f32 {
        self.animate_with(id, target, target, Spring::NORMAL)
    }
    /// Like [`Ui::animate`] for a switch: 0 = off, 1 = on.
    pub fn animate_bool(&mut self, id: Id, on: bool) -> f32 {
        self.animate(id, if on { 1.0 } else { 0.0 })
    }
    /// Full control: `initial` is where the value starts when first seen,
    /// `omega` the stiffness ([`Spring::NORMAL`], [`Spring::SLOW`]).
    pub fn animate_with(&mut self, id: Id, initial: f32, target: f32, omega: f32) -> f32 {
        let s = self.springs.entry(id).or_insert(Spring::at(initial));
        if !target.is_finite() {
            return s.x;
        }
        s.step(target, omega, self.dt);
        let x = s.x;
        if !s.settled(target) {
            self.request_redraw();
        }
        x
    }
    /// Jump: the next [`Ui::animate`] of `id` continues from `x` at rest.
    pub fn set_animation(&mut self, id: Id, x: f32) {
        self.springs.insert(id, Spring::at(x));
    }
    /// Forget an animation, so that it starts afresh.
    pub fn clear_animation(&mut self, id: Id) {
        self.springs.remove(&id);
    }

    // === ids and state =====================================================

    /// The id for `source` within the current scope.
    pub fn id(&self, source: impl Hash) -> Id {
        self.ids.last().copied().unwrap_or(Id(0)).with(source)
    }
    /// Give all widgets inside a namespace, e.g. one per track.
    pub fn scope<R>(&mut self, source: impl Hash, f: impl FnOnce(&mut Ui) -> R) -> R {
        let id = self.id(source);
        self.ids.push(id);
        let r = f(self);
        self.ids.pop();
        r
    }
    /// State kept for a widget between frames.
    pub fn state<T: Default + 'static>(&mut self, id: Id) -> &mut T {
        let slot = self
            .state
            .entry((TypeId::of::<T>(), id))
            .or_insert_with(|| Box::new(T::default()));
        // The key contains the type.
        slot.downcast_mut().expect("state is keyed by type")
    }
    /// Register a widget's name, so that tests can find it with
    /// `Headless::find`.
    pub fn name(&mut self, name: &str, r: Rect) {
        let w = self.p.to_window().apply_rect(r);
        self.names.insert(name.to_string(), w);
    }
    pub(crate) fn names(&self) -> &HashMap<String, Rect> {
        &self.names
    }

    // === interaction =======================================================

    /// Make a rectangle react to the pointer. The basis of every widget;
    /// later and higher ones win where they overlap.
    pub fn interact(&mut self, id: Id, r: Rect, sense: Sense) -> Response {
        let to_window = self.p.to_window();
        let visible = to_window
            .apply_rect(r)
            .intersect(to_window.apply_rect(self.p.clip_bounds()));
        if !visible.is_empty() {
            self.areas.push(Area {
                id,
                rect: visible,
                layer: self.p.current_layer(),
                sense,
            });
        } else if self.active.as_ref().is_some_and(|a| a.id == id) {
            // Scrolled away during a drag: keep the gesture alive.
            self.areas.push(Area {
                id,
                rect: Rect::ZERO,
                layer: self.p.current_layer(),
                sense,
            });
        }
        let to_local = to_window.invert();
        let pointer = to_local.apply(self.pointer);
        let solid = sense.has(Sense::CLICK | Sense::DRAG);
        let over = if solid {
            self.hot.press == Some(id)
        } else {
            self.hot.hover.contains(&id)
        };
        let mine = self.active.as_ref().filter(|a| a.id == id);
        let busy_elsewhere = self.active.is_some() && mine.is_none();
        let primary = mine.filter(|a| a.button == MouseButton::Primary);
        let released = primary.is_some_and(|a| a.released);
        let dragging = primary.is_some_and(|a| a.dragging);
        let clicked = released && !dragging && over;
        Response {
            id,
            rect: r,
            hovered: over && !busy_elsewhere && self.drag.is_none(),
            pressed: primary.is_some_and(|a| a.started),
            held: primary.is_some_and(|a| !a.released),
            released,
            clicked,
            double_clicked: clicked && self.clicks == 2,
            secondary_clicked: self.secondary_hit == Some(id),
            drag_started: primary.is_some_and(|a| a.just_started),
            dragging,
            drag_stopped: released && dragging,
            drag: primary
                .filter(|a| a.dragging)
                .map_or(Vec2::ZERO, |a| a.delta * to_local.scale),
            drag_total: primary.map_or(Vec2::ZERO, |a| (self.pointer - a.origin) * to_local.scale),
            pointer,
            focused: self.focus == Some(id),
            edit: Edit::NONE,
        }
    }

    /// Whether the pointer is over `r` and nothing on a higher layer is in
    /// the way. Doesn't affect other widgets.
    pub fn hovers(&mut self, source: impl Hash, r: Rect) -> bool {
        let id = self.id((source, "hover"));
        self.interact(id, r, Sense::HOVER).hovered
    }

    /// Middle-button drag that began on `id`: movement in local units.
    pub fn middle_drag(&self, id: Id) -> Vec2 {
        self.active
            .as_ref()
            .filter(|a| a.id == id && a.button == MouseButton::Middle && a.dragging)
            .map_or(Vec2::ZERO, |a| a.delta / self.p.to_window().scale)
    }

    pub(crate) fn is_dragging_with(&self, id: Id, button: MouseButton) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.id == id && a.button == button)
    }

    /// Pointer in local coordinates, `None` when outside the window.
    pub fn pointer(&self) -> Option<Vec2> {
        (self.pointer != NOWHERE).then(|| self.p.to_window().invert().apply(self.pointer))
    }
    /// Where scrolling and zooming happen, in local coordinates: under the
    /// pointer. Fingers point at nothing while they scroll and once they are
    /// lifted, but what they did last still belongs to where they were.
    /// `area` is what scrolls.
    pub fn scroll_point(&self, area: Rect) -> Vec2 {
        let p = if self.pointer != NOWHERE { self.pointer } else { self.pointer_last };
        let local = self.p.to_window().invert().apply(p);
        if p != NOWHERE { local } else { area.center() }
    }
    /// The primary button is down, wherever it went down.
    pub fn pointer_down(&self) -> bool {
        self.primary_down
    }
    /// 1 for a click, 2 for a double-click, 3 … of the latest press.
    pub fn click_count(&self) -> u32 {
        self.clicks
    }
    pub fn mods(&self) -> Mods {
        let (a, b) = (self.mods, self.held_mods);
        Mods { cmd: a.cmd | b.cmd, shift: a.shift | b.shift, alt: a.alt | b.alt, ctrl: a.ctrl | b.ctrl }
    }
    /// Scroll meant for `id` (which must have [`Sense::SCROLL`]), in logical
    /// window pixels: positive = content moves right / down.
    pub fn scroll_on(&self, id: Id) -> Vec2 {
        if self.scroll_lock.is_some_and(|(l, _)| l == id) {
            self.scroll
        } else {
            Vec2::ZERO
        }
    }
    /// The scroll came from a trackpad (which has its own smoothness).
    pub fn scroll_is_precise(&self) -> bool {
        self.scroll_precise
    }
    /// Pinch zoom factor meant for `id`; 1 = none.
    pub fn pinch_on(&self, id: Id) -> f32 {
        if self.scroll_lock.is_some_and(|(l, _)| l == id) {
            self.pinch
        } else {
            1.0
        }
    }
    pub fn set_cursor(&mut self, c: Cursor) {
        self.out.cursor = c;
    }

    // === focus and keys ====================================================

    pub fn has_focus(&self, id: Id) -> bool {
        self.focus == Some(id)
    }
    pub fn set_focus(&mut self, id: Id) {
        if self.focus != Some(id) {
            self.text_focus = None;
            self.focus = Some(id);
            self.request_redraw();
        }
    }
    pub fn clear_focus(&mut self) {
        self.focus = None;
        self.text_focus = None;
    }
    /// Someone is typing text; plain keys are not for you.
    pub fn is_typing(&self) -> bool {
        self.text_focus.is_some()
    }
    /// Draw the focus ring around `r` if `resp` got the focus by keyboard.
    pub fn focus_ring(&mut self, resp: &Response, r: Rect, radius: f32) {
        if resp.focused && self.focus_visible {
            self.p.stroke(r.inset(-2.5), radius + 2.5, 1.0, theme::DYE);
        }
    }

    /// Keys only reach the topmost popup or dialog.
    fn keys_reach(&self) -> bool {
        self.popups
            .top_layer()
            .is_none_or(|top| self.p.current_layer() >= top)
    }

    /// `key` was pressed (or repeats) without cmd, alt or ctrl, and nobody
    /// else wanted it. For commands use [`Ui::command`] instead.
    pub fn key_pressed(&self, key: Key) -> bool {
        !self.is_typing()
            && self.keys_reach()
            && self.keys.iter().any(|(k, used)| {
                !used && k.pressed && k.key == key && !k.mods.cmd && !k.mods.alt && !k.mods.ctrl
            })
    }
    /// Take a plain key even from a text field that would use it.
    pub fn take_raw_key(&mut self, key: Key) -> bool {
        let before = self.text.len();
        self.text
            .retain(|t| !matches!(t, TextInput::Key(k) if k.key == key && k.pressed));
        self.text.len() != before
    }
    /// The pointer moved since the last frame.
    pub fn pointer_moved(&self) -> bool {
        self.pointer_moved
    }
    /// `key` is being held down.
    pub fn is_key_down(&self, key: Key) -> bool {
        self.keys_down.contains(&key)
    }
    /// The key at this position is being held down, whoever gets its events.
    pub fn is_place_down(&self, position: char) -> bool {
        self.places_down.contains(&position)
    }
    /// All unused key events of this frame, for playing notes. Empty while
    /// someone is typing text.
    pub fn key_events(&self) -> Vec<KeyEvent> {
        if self.is_typing() || !self.keys_reach() {
            return Vec::new();
        }
        let open = self.keys.iter().filter(|(_, used)| !used);
        open.map(|(k, _)| *k).collect()
    }
    /// Mark a key as used, so that later widgets don't see it.
    pub fn consume_key(&mut self, key: Key) {
        for (k, used) in &mut self.keys {
            *used |= k.key == key;
        }
    }
    /// Keyboard adjustments for a focused control, e.g. a knob: -1, 0 or 1
    /// steps from the arrow keys.
    pub fn arrow_steps(&mut self, resp: &Response) -> f32 {
        if !resp.focused || self.is_typing() {
            return 0.0;
        }
        let mut steps = 0.0;
        for (k, used) in self.keys.iter_mut().filter(|(k, used)| !used && k.pressed) {
            let s = match k.key {
                Key::Up | Key::Right => 1.0,
                Key::Down | Key::Left => -1.0,
                _ => continue,
            };
            steps += s;
            *used = true;
        }
        steps
    }
    /// Enter was pressed on a focused control.
    pub fn activated(&mut self, resp: &Response) -> bool {
        let hit = resp.focused && self.key_pressed(Key::Enter);
        if hit {
            self.consume_key(Key::Enter);
        }
        hit
    }

    /// The text input of this frame, for the widget that has the focus.
    pub(crate) fn take_text(&mut self, id: Id, caret: Rect) -> (Vec<TextInput>, String) {
        self.text_focus = Some(id);
        self.text_focus_seen = true;
        self.out.ime = Some(self.p.to_window().apply_rect(caret));
        (std::mem::take(&mut self.text), self.preedit.clone())
    }
    /// The hovered control `id` accepts typed numbers. Returns what was
    /// typed if it is a number's beginning, or with `note` that of a key.
    pub(crate) fn take_digits(&mut self, id: Id, note: bool) -> Option<String> {
        self.digits_seen = true;
        self.note_wanted = note;
        let ready = self.digits_wanted == Some(id);
        self.digits_wanted = Some(id);
        if !ready || self.is_typing() {
            return None;
        }
        let typed = self.text.iter().find_map(|t| match t {
            TextInput::Text(t)
                if t.starts_with(|c: char| {
                    "0123456789.-−+".contains(c) || note && "abcdefg".contains(c.to_ascii_lowercase())
                }) =>
            {
                Some(t.clone())
            }
            _ => None,
        });
        if typed.is_some() {
            self.text.clear();
            self.keys.clear();
        }
        typed
    }

    pub(crate) fn preedit_text(&self) -> String {
        self.preedit.clone()
    }
    /// Where input-method windows should appear.
    pub(crate) fn set_ime_rect(&mut self, r: Rect) {
        self.out.ime = Some(self.p.to_window().apply_rect(r));
    }
    pub(crate) fn with_clipboard<R>(&mut self, f: impl FnOnce(&mut dyn Clipboard) -> R) -> R {
        f(self.clipboard.as_mut())
    }
    pub fn clipboard_text(&mut self) -> String {
        self.clipboard.get()
    }
    pub fn set_clipboard_text(&mut self, text: &str) {
        self.clipboard.set(text);
    }

    // === drag and drop ======================================================

    /// Start dragging `payload` from a widget; call it when the widget's
    /// `drag_started` is set. `label` follows the pointer.
    pub fn start_drag<T: 'static>(&mut self, payload: T, label: impl Into<String>, hue: Hue) {
        self.drag = Some(DragPayload {
            data: Rc::new(payload),
            label: label.into(),
            hue,
            dropped: false,
        });
        self.request_redraw();
    }
    /// The payload being dragged, if it is a `T`.
    pub fn dragged<T: 'static>(&self) -> Option<Rc<T>> {
        self.drag.as_ref()?.data.clone().downcast().ok()
    }
    /// Let things of type `T` be dropped on `r`.
    ///
    /// ```no_run
    /// # use innards_ui::*;
    /// # struct Sample(usize);
    /// # fn demo(ui: &mut Ui, r: Rect) {
    /// let d = ui.drop_target::<Sample>("pad 1", r);
    /// if d.over.is_some() {
    ///     ui.p.stroke(r, 3.0, 1.0, theme::DYE);
    /// }
    /// if let Some(sample) = d.dropped {
    ///     println!("got sample {}", sample.0);
    /// }
    /// # }
    /// ```
    pub fn drop_target<T: 'static>(&mut self, source: impl Hash, r: Rect) -> Drop<T> {
        let id = self.id((source, "drop"));
        let mut out = Drop {
            over: None,
            dropped: None,
            pointer: self.pointer().unwrap_or(NOWHERE),
        };
        let Some(data) = self.dragged::<T>() else {
            return out;
        };
        self.interact(id, r, Sense::DROP);
        if self.hot.drop == Some(id) {
            if self.drag.as_ref().is_some_and(|d| d.dropped) {
                out.dropped = Some(data);
            } else {
                out.over = Some(data);
            }
        }
        out
    }
    /// Files from outside are being dragged over the window.
    pub fn files_hovering(&self) -> bool {
        self.files_hovering
    }
    /// Files dropped on `r` this frame that are `wanted` there. The others go
    /// on to whoever takes them.
    pub fn files_dropped_on(&mut self, r: Rect, wanted: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
        if !self.pointer().is_some_and(|p| r.contains(p)) {
            return Vec::new();
        }
        let (taken, left) = std::mem::take(&mut self.files_dropped).into_iter().partition(|f| wanted(f));
        self.files_dropped = left;
        taken
    }

    /// Files that nobody took this frame.
    pub(crate) fn take_dropped(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.files_dropped)
    }

    fn draw_drag_ghost(&mut self) {
        let Some(d) = &self.drag else { return };
        if d.dropped {
            return;
        }
        let (label, hue) = (d.label.clone(), d.hue);
        let at = self.pointer + vec2(12.0, 8.0);
        self.out.cursor = Cursor::Grabbing;
        self.overlay(layer::DRAG, |ui| {
            let style = theme::small().color(hue.base);
            let w = ui.p.text_width(&label, &style);
            let r = rect(at.x, at.y, w + 20.0, 24.0);
            ui.p.plate(r, theme::R_CONTROL, hue.ink.alpha(0.92), 1.0, hue.dim);
            ui.p.text_in(r.inset_xy(10.0, 0.0), crate::Align::Left, &label, &style);
        });
    }

    // === scoped drawing state ==============================================

    /// Clip drawing and hit testing.
    pub fn clip<R>(&mut self, r: Rect, radius: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.p.save();
        self.p.push_clip(r, radius);
        let out = f(self);
        self.p.restore();
        out
    }
    /// Zoom and move everything inside; hit testing follows.
    pub fn transform<R>(&mut self, t: Transform, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.p.save();
        self.p.push_transform(t);
        let out = f(self);
        self.p.restore();
        out
    }
    pub fn opacity<R>(&mut self, k: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.p.save();
        self.p.mul_opacity(k);
        let out = f(self);
        self.p.restore();
        out
    }
    /// Draw (and hit) above lower [`layer`]s, in window coordinates and
    /// without the current clip.
    pub fn overlay<R>(&mut self, z: i32, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.p.save();
        self.p.reset_to_window();
        self.p.set_layer(z);
        let out = f(self);
        self.p.restore();
        out
    }
    /// Everything inside is dimmed and doesn't react.
    pub fn disabled<R>(&mut self, disabled: bool, f: impl FnOnce(&mut Ui) -> R) -> R {
        if !disabled {
            return f(self);
        }
        let before = self.areas.len();
        let out = self.opacity(0.4, f);
        self.areas.truncate(before);
        out
    }

    /// Everything inside is only a picture: it doesn't react.
    pub fn inert<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> R {
        let before = self.areas.len();
        let out = f(self);
        self.areas.truncate(before);
        out
    }

    /// The colour of a surface that lights up when hovered.
    pub fn hover_mix(&mut self, resp: &Response, rest: Color, hover: Color) -> Color {
        let t = self.animate_bool(resp.id.with("hover"), resp.hovered || resp.held);
        rest.mix(hover, t)
    }
}

/// Result of [`Ui::drop_target`].
pub struct Drop<T> {
    /// Something acceptable is held over the target.
    pub over: Option<Rc<T>>,
    /// It was let go here, this frame.
    pub dropped: Option<Rc<T>>,
    /// Pointer in local coordinates.
    pub pointer: Vec2,
}
