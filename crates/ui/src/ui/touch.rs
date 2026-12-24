//! Fingers. What they do is translated into what a mouse and a trackpad would
//! have done, before any widget sees it, so that nothing has to be built
//! twice. The rules:
//!
//! * A tap is a click, two are a double-click.
//! * One finger scrolls, whatever it started on. Only controls and handles
//!   ([`Sense::DRAG_NOW`], [`Sense::GRIP`]) follow it at once.
//! * Things are picked up by holding the finger still for a moment; a ring
//!   closes around it. Then dragging moves the thing (or, on empty ground,
//!   chooses with a frame), and letting go without moving is a right-click.
//! * Two fingers scroll and zoom, like on a trackpad. A tap with two is undo,
//!   with three redo.
//! * Areas with [`Sense::FINGERS`] get every finger by itself: keyboards.

use std::borrow::Cow;

use crate::geom::{Rect, Vec2, vec2};
use crate::gfx::layer;
use crate::theme;
use crate::ui::{Event, Id, Key, KeyEvent, Mods, MouseButton, Response, Sense, Ui};

/// A finger moves this far before it means anything but a tap.
const SLOP: f32 = 9.0;
/// Once it has picked something up, less is enough.
const HELD_SLOP: f32 = 4.0;
/// So long it has to rest to pick something up.
pub(super) const HOLD: f64 = 0.38;
/// The ring begins to close after this: quick taps don't show it.
const RING_FROM: f64 = 0.12;
/// Fingers of one tap come down and go up within this time.
const TAP: f64 = 0.32;
/// What a finger hits is at least this big, in logical pixels.
const FINGER: f32 = 40.0;
/// How long scrolling runs on: the time in which it gets slower by e.
const GLIDE: f32 = 0.32;
/// Slower is standing still, in pixels a second.
const STILL: f32 = 24.0;
/// Two fingers that come closer or part by less than this don't zoom.
const PINCH_SLOP: f32 = 14.0;

/// The earlier ones contain some of the later ones.
const WORDS: [(&str, &str); 33] = [
    ("Double-click", "Double-tap"),
    ("double-click", "double-tap"),
    ("Right-click to", "Hold it to"),
    ("right-click to", "hold it to"),
    ("right-click.", "hold it."),
    ("Right-click", "Hold"),
    ("⌥-click", "tap with “Copy” on"),
    ("Click ", "Tap "),
    ("Click, ", "Tap, "),
    (" click ", " tap "),
    ("Click:", "Tap:"),
    ("Rest the pointer", "Hold a finger"),
    (", or press R to record", ""),
    (", or press B and draw", ""),
    (", or point at it and type", ""),
    ("Hold ⌥", "Turn on “Copy”"),
    ("hold ⌥", "turn on “Copy”"),
    ("With ⌥", "With “Copy” on,"),
    ("with ⌥", "with “Copy” on"),
    ("with ⇧ or ⌘ for several", "with “Several” on for more than one"),
    ("; ⇧ for fine steps", ""),
    (", with ⇧ in finer steps", ""),
    ("⌘-scroll or pinch", "Pinch"),
    ("Scroll or drag", "Drag"),
    ("scroll for its width; ", ""),
    // What isn't a control has to be picked up first.
    ("; drag to paint", "; hold, then drag to paint"),
    (", drag to move", ", hold and drag to move"),
    ("Drag to move it", "Hold, then drag to move it"),
    ("Drag to draw", "Hold, then drag to draw"),
    ("Drag to change the order", "Hold, then drag to change the order"),
    ("Drag to set the loop", "Hold, then drag to set the loop"),
    ("Drag over the ruler", "Hold, then drag over the ruler"),
    ("Drag it to another place", "Hold and drag it to another place"),
];

/// What a finger did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Down,
    Moved,
    Up,
    /// The system has taken it away, e.g. for a gesture of its own.
    Cancelled,
}

#[derive(Clone, Copy)]
struct Finger {
    id: u64,
    from: Vec2,
    at: Vec2,
}

/// A finger that plays a keyboard.
struct Player {
    finger: u64,
    area: Id,
    at: Vec2,
    /// Gone after the next frame, which has to see it: not even a short tap
    /// may get lost.
    up: bool,
}

/// What the fingers are doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Doing {
    #[default]
    Nothing,
    /// One is down and it isn't clear yet what it wants. `quiet`: it has
    /// stopped a movement, and that was all.
    Resting { held: bool, quiet: bool },
    /// One moves what it has taken hold of: the mouse button is down.
    Dragging,
    /// One scrolls. `only` is the axis it is kept to, if any.
    Scrolling { only: Vec2 },
    Two { zooming: bool, moved: bool },
    /// Whatever they do now, it doesn't count.
    Spent,
}

#[derive(Default)]
pub(super) struct Fingers {
    /// The last thing that pointed was a finger.
    pub on: bool,
    down: Vec<Finger>,
    players: Vec<Player>,
    doing: Doing,
    /// Since when, and with how many at most.
    since: f64,
    most: usize,
    /// From the first finger to the place it means.
    shift: Vec2,
    /// Middle and distance of two fingers, as last passed on.
    pair: (Vec2, f32),
    /// They were one above the other when they came down.
    upright: bool,
    /// Where it was when it took hold of something by resting.
    ring: Option<(Vec2, f64)>,
    /// Movement of the last moments with its times, for the speed when the
    /// finger is lifted.
    trail: Vec<(f64, Vec2)>,
    /// Scrolling that goes on by itself, in pixels a second.
    speed: Vec2,
    ticked: f64,
    /// The control moved last, for typing its value.
    pub control: Option<Id>,
    pub type_into: Option<Id>,
}

impl Fingers {
    /// Something is under way that hovering has nothing to do with.
    pub fn is_scrolling(&self) -> bool {
        matches!(self.doing, Doing::Scrolling { .. } | Doing::Two { .. })
    }

    fn middle(&self) -> Vec2 {
        let n = self.down.len().max(1) as f32;
        self.down.iter().fold(Vec2::ZERO, |a, f| a + f.at) / n
    }

    fn span(&self) -> f32 {
        match &self.down[..] {
            [a, b, ..] => a.at.distance(b.at),
            _ => 0.0,
        }
    }

    /// The window has lost sight of them.
    pub fn forget(&mut self) {
        *self = Self { on: self.on, control: self.control, ..Self::default() };
    }

    fn go(&mut self, now: f64, by: Vec2) {
        self.trail.retain(|t| now - t.0 < 0.1);
        self.trail.push((now, by));
    }

    /// Speed over the last tenth of a second.
    fn throw(&mut self, now: f64) {
        let since = self.trail.iter().filter(|t| now - t.0 < 0.1);
        let way = since.fold(Vec2::ZERO, |a, t| a + t.1);
        let v = way / 0.1;
        // A finger that stopped before it was lifted throws nothing.
        let stopped = self.trail.last().is_none_or(|t| now - t.0 > 0.06);
        self.speed = if stopped || v.len() < 120.0 { Vec2::ZERO } else { v };
        self.trail.clear();
    }
}

fn press(button: MouseButton) -> [Event; 2] {
    [true, false].map(|pressed| Event::Button { button, pressed })
}

/// Undo, or with shift redo.
fn undo(shift: bool) -> [Event; 2] {
    let mods = Mods { cmd: true, shift, ..Mods::NONE };
    [true, false].map(|pressed| Event::Key(KeyEvent { key: Key::Char('z'), pressed, repeat: false, mods, position: Some('z') }))
}

impl Ui {
    /// The interface is being used with fingers.
    pub fn is_touch(&self) -> bool {
        self.fingers.on
    }
    /// How near to a small thing counts as on it: `near` pixels for a mouse,
    /// more for a finger.
    pub fn reach(&self, near: f32) -> f32 {
        if self.fingers.on { near.max(FINGER * 0.45) } else { near }
    }
    /// Two fingers zoom, one above the other: they mean the height.
    pub fn is_pinch_upright(&self) -> bool {
        self.fingers.on && self.fingers.upright
    }
    /// The height of a row in a list or menu: enough for a finger, if one is
    /// used.
    pub fn row_height(&self, normal: f32) -> f32 {
        if self.fingers.on { normal.max(FINGER) } else { normal }
    }
    /// Keep modifiers held for everything that points: the switches for those
    /// without a keyboard. Keys are not affected.
    pub fn hold_mods(&mut self, mods: Mods) {
        self.held_mods = mods;
    }
    /// The fingers on `id` (which must have [`Sense::FINGERS`]), each with its
    /// number and place in local coordinates.
    pub fn fingers_on(&self, id: Id) -> Vec<(u64, Vec2)> {
        let local = self.p.to_window().invert();
        let mine = self.fingers.players.iter().filter(|p| p.area == id);
        mine.map(|p| (p.finger, local.apply(p.at))).collect()
    }
    /// A finger has moved a control whose value could also be typed.
    pub fn can_type_value(&self) -> bool {
        self.fingers.on && self.fingers.control.is_some()
    }
    /// Open the field to type the value of the control moved last.
    pub fn type_value(&mut self) {
        self.fingers.type_into = self.fingers.control;
        self.request_redraw();
    }
    /// Remember a value control that a finger was on.
    pub(crate) fn note_control(&mut self, resp: &Response) {
        if resp.pressed {
            self.fingers.control = Some(resp.id);
        }
    }
    pub(crate) fn wants_typing(&mut self, id: Id) -> bool {
        self.fingers.type_into.take_if(|i| *i == id).is_some()
    }

    /// Texts say what to do with a mouse and the keyboard of a Mac; this is
    /// the same for fingers and for other keyboards.
    pub fn hands<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let mut text = Cow::from(text);
        if self.fingers.on && WORDS.iter().any(|w| text.contains(w.0)) {
            text = WORDS.iter().fold(text.into_owned(), |t, (mouse, finger)| t.replace(mouse, finger)).into();
        }
        if !innards_host::has_command_key() && text.contains(['⌘', '⌥', '⇧']) {
            text = super::input::in_words(&text).into();
        }
        text
    }

    /// A mouse is in use.
    pub(crate) fn mouse_used(&mut self) {
        self.fingers.on = false;
        self.held_mods = Mods::NONE;
    }

    /// Finger events become those of a mouse and a trackpad.
    pub(crate) fn touched(&mut self, finger: u64, what: Touch, at: Vec2, now: f64) -> Vec<Event> {
        self.fingers.on = true;
        if let Some(p) = self.fingers.players.iter_mut().find(|p| p.finger == finger) {
            if matches!(what, Touch::Down | Touch::Moved) {
                p.at = at;
            } else {
                p.up = true;
            }
            return Vec::new();
        }
        match what {
            Touch::Down => self.finger_down(finger, at, now),
            Touch::Moved => self.finger_moved(finger, at, now),
            Touch::Up => self.finger_up(finger, now, true),
            Touch::Cancelled => self.finger_up(finger, now, false),
        }
    }

    fn finger_down(&mut self, id: u64, at: Vec2, now: f64) -> Vec<Event> {
        if let Some(area) = self.keyboard_at(at) {
            self.fingers.players.push(Player { finger: id, area, at, up: false });
            return Vec::new();
        }
        let f = &mut self.fingers;
        let gliding = f.speed != Vec2::ZERO;
        f.speed = Vec2::ZERO;
        f.down.retain(|d| d.id != id);
        f.down.push(Finger { id, from: at, at });
        f.most = f.most.max(f.down.len());
        match f.down.len() {
            1 => {
                (f.since, f.most, f.ring) = (now, 1, None);
                f.doing = Doing::Resting { held: false, quiet: gliding };
                let to = self.aim(at);
                self.fingers.shift = to - at;
                vec![Event::PointerMoved(to)]
            }
            _ if f.doing == Doing::Dragging => Vec::new(),
            2 if !matches!(f.doing, Doing::Spent | Doing::Resting { held: true, .. }) => {
                let moved = !matches!(f.doing, Doing::Resting { .. });
                f.doing = Doing::Two { zooming: false, moved };
                f.trail.clear();
                let middle = f.middle();
                for d in &mut f.down {
                    d.from = d.at;
                }
                f.pair = (middle, f.span());
                let apart = f.down[0].at - f.down[1].at;
                f.upright = apart.y.abs() > 1.5 * apart.x.abs();
                self.hold_scroll(middle, Vec2::ZERO);
                vec![Event::PointerMoved(middle)]
            }
            _ => Vec::new(),
        }
    }

    fn finger_moved(&mut self, id: u64, at: Vec2, now: f64) -> Vec<Event> {
        let Some(i) = self.fingers.down.iter().position(|d| d.id == id) else { return Vec::new() };
        let before = self.fingers.down[i].at;
        self.fingers.down[i].at = at;
        let from = self.fingers.down[i].from;
        match self.fingers.doing {
            Doing::Resting { held, quiet } => self.decide(from, at, held, quiet, now),
            Doing::Dragging if i == 0 => vec![Event::PointerMoved(at + self.fingers.shift)],
            Doing::Scrolling { only } if i == 0 => {
                let d = at - before;
                let d = vec2(d.x * only.x, d.y * only.y);
                self.fingers.go(now, d);
                vec![Event::Scroll { delta: d, precise: true }]
            }
            _ => Vec::new(),
        }
    }

    /// What two fingers did since the last time. They report one after the
    /// other, but what they do together is one movement.
    fn pair_moved(&mut self, now: f64) -> Vec<Event> {
        let f = &mut self.fingers;
        let (Doing::Two { zooming, moved }, [a, b, ..]) = (f.doing, &f.down[..]) else { return Vec::new() };
        let ((middle, span), (to, wide)) = (f.pair, (f.middle(), f.span()));
        let zooming = zooming || (wide - a.from.distance(b.from)).abs() > PINCH_SLOP;
        let moved = moved || f.down.iter().any(|d| d.at.distance(d.from) > SLOP);
        f.doing = Doing::Two { zooming, moved };
        if !moved || (to, wide) == (middle, span) {
            return Vec::new();
        }
        f.pair = (to, wide);
        f.go(now, to - middle);
        // What the fingers are on stays under them.
        let mut out = vec![Event::PointerMoved(to), Event::Scroll { delta: to - middle, precise: true }];
        if zooming && span > 1.0 {
            out.push(Event::Pinch((wide / span).clamp(0.5, 2.0)));
        }
        out
    }

    /// The first finger has moved: does it take hold of something, or scroll?
    fn decide(&mut self, from: Vec2, at: Vec2, held: bool, quiet: bool, now: f64) -> Vec<Event> {
        let d = at - from;
        if d.len() < if held { HELD_SLOP } else { SLOP } {
            return Vec::new();
        }
        let start = from + self.fingers.shift;
        let sense = self.hit_test(start).press_sense;
        // Controls and handles are there to be moved.
        let grip = sense.has(Sense::GRIP_ONLY) && !quiet;
        let along = if d.x.abs() > d.y.abs() { vec2(1.0, 0.0) } else { vec2(0.0, 1.0) };
        let scrolls = !held && !grip && self.hold_scroll(from, along);
        if scrolls {
            // Straight as long as it is meant to be: hands draw arcs.
            let (long, short) = (d.x.abs().max(d.y.abs()), d.x.abs().min(d.y.abs()));
            let only = if long > 1.7 * short { along } else { vec2(1.0, 1.0) };
            self.fingers.doing = Doing::Scrolling { only };
            self.fingers.trail.clear();
            let d = vec2(d.x * only.x, d.y * only.y);
            self.fingers.go(now, d);
            return vec![Event::PointerLeft, Event::Scroll { delta: d, precise: true }];
        }
        if !sense.has(Sense::DRAG) || quiet {
            self.fingers.doing = Doing::Spent;
            return vec![Event::PointerLeft];
        }
        self.fingers.doing = Doing::Dragging;
        self.fingers.ring = None;
        let mut out = vec![Event::PointerMoved(start), Event::Button { button: MouseButton::Primary, pressed: true }];
        if !held && !sense.has(Sense::HANDLE_ONLY) {
            // Controls don't jump by the way it took to be sure.
            self.fingers.shift -= d * (SLOP / d.len());
        }
        out.push(Event::PointerMoved(at + self.fingers.shift));
        out
    }

    fn finger_up(&mut self, id: u64, now: f64, wanted: bool) -> Vec<Event> {
        let Some(i) = self.fingers.down.iter().position(|d| d.id == id) else { return Vec::new() };
        let mut out = self.pair_moved(now);
        let f = &mut self.fingers;
        f.down.remove(i);
        let quick = now - f.since < TAP;
        match f.doing {
            Doing::Resting { quiet: true, .. } => {}
            Doing::Resting { held: true, .. } if wanted => out.extend(press(MouseButton::Secondary)),
            Doing::Resting { .. } if wanted => out.extend(press(MouseButton::Primary)),
            Doing::Dragging if i == 0 => {
                out.push(Event::Button { button: MouseButton::Primary, pressed: false });
            }
            Doing::Dragging => return Vec::new(),
            Doing::Scrolling { .. } if i == 0 => f.throw(now),
            Doing::Two { moved: false, .. } if wanted && quick => {
                // All of them have to go for it to be a tap.
                if !f.down.is_empty() {
                    return Vec::new();
                }
                out.extend(undo(f.most > 2));
            }
            Doing::Two { zooming: false, .. } => f.throw(now),
            _ => {}
        }
        f.doing = if f.down.is_empty() { Doing::Nothing } else { Doing::Spent };
        f.ring = None;
        if self.fingers.speed == Vec2::ZERO {
            self.scroll_lock = self.scroll_lock.map(|(id, _)| (id, now));
        }
        out.push(Event::PointerLeft);
        out
    }

    /// What time brings: a finger that rests long enough, scrolling that runs
    /// on. Once per picture.
    pub(crate) fn touch_tick(&mut self, now: f64) -> Vec<Event> {
        let f = &mut self.fingers;
        if let Doing::Resting { held: false, quiet: false } = f.doing
            && now - f.since >= HOLD
        {
            f.doing = Doing::Resting { held: true, quiet: false };
            f.ring = f.down.first().map(|d| (d.at, now));
        }
        let dt = ((now - std::mem::replace(&mut f.ticked, now)) as f32).clamp(0.0, 0.05);
        if f.speed == Vec2::ZERO || dt == 0.0 {
            return self.pair_moved(now);
        }
        let delta = f.speed * dt;
        f.speed = f.speed * (-dt / GLIDE).exp();
        if f.speed.len() < STILL {
            f.speed = Vec2::ZERO;
            self.scroll_lock = self.scroll_lock.map(|(id, _)| (id, now + 0.05));
        }
        vec![Event::Scroll { delta, precise: true }]
    }

    /// Scrolling belongs to what is at `p` until the fingers are gone.
    /// Whether there is anything.
    fn hold_scroll(&mut self, p: Vec2, along: Vec2) -> bool {
        let id = self.scroller(p, along);
        self.scroll_lock = id.map(|id| (id, f64::INFINITY));
        id.is_some()
    }

    /// What scrolls at `p`, preferably in this direction: a row that only goes
    /// sideways leaves up and down to the page it is on.
    fn scroller(&self, p: Vec2, along: Vec2) -> Option<Id> {
        let mut other = None;
        for a in self.shown_areas.iter().rev().filter(|a| a.rect.contains(p)) {
            if a.sense.has(Sense::SCROLL) && !a.sense.has(Sense::NUDGE_ONLY) {
                let crosswise = (a.sense.has(Sense::SIDEWAYS_ONLY) && along.y > 0.0) || (a.sense.has(Sense::UPRIGHT_ONLY) && along.x > 0.0);
                if !crosswise {
                    return Some(a.id);
                }
                other = other.or(Some(a.id));
            }
            if a.sense.has(Sense::BLOCK) {
                break;
            }
        }
        other
    }

    fn keyboard_at(&self, p: Vec2) -> Option<Id> {
        let hot = self.hit_test(p);
        hot.press.filter(|_| hot.press_sense.has(Sense::FINGERS))
    }

    /// The point a finger at `p` means: on a small thing beside it, if it is
    /// on nothing small itself.
    fn aim(&self, p: Vec2) -> Vec2 {
        const TAKES: Sense = Sense(Sense::CLICK.0 | Sense::DRAG.0);
        let small = |r: &Rect| r.w.min(r.h) < FINGER * 0.8;
        // What isn't mere ground is meant by whoever is on it.
        let own = |r: &Rect| r.w.min(r.h) < FINGER * 1.5;
        let ground = Sense(TAKES.0 | Sense::BLOCK.0);
        let ground = self.shown_areas.iter().rev().find(|a| a.sense.has(ground) && a.rect.contains(p)).map(|a| a.rect);
        let mut best: Option<(f32, Vec2)> = None;
        for a in self.shown_areas.iter().rev() {
            if a.sense.has(TAKES) && !a.rect.is_empty() {
                if a.rect.contains(p) && own(&a.rect) {
                    return p;
                }
                let grown = |have: f32| ((FINGER - have) * 0.5).max(0.0);
                let near = a.rect.inset_xy(-grown(a.rect.w), -grown(a.rect.h));
                if small(&a.rect) && near.contains(p) {
                    let edge = a.rect.inset_xy((a.rect.w * 0.5).min(2.0), (a.rect.h * 0.5).min(2.0));
                    let q = vec2(p.x.clamp(edge.x, edge.right()), p.y.clamp(edge.y, edge.bottom()));
                    let far = q.distance(p);
                    // What lies on something else must not take its edge.
                    let mine = far < FINGER * 0.25 || ground.is_none_or(|g| g.contains(q));
                    if mine && best.is_none_or(|b| far < b.0) && self.hit_test(q).press == Some(a.id) {
                        best = Some((far, q));
                    }
                }
            }
            if a.sense.has(Sense::BLOCK) && a.rect.contains(p) {
                break;
            }
        }
        best.map_or(p, |b| b.1)
    }

    /// Finish a frame: players that were lifted are gone, the ring is drawn.
    pub(super) fn end_touch(&mut self) {
        let f = &mut self.fingers;
        let lifted = f.players.iter().any(|p| p.up);
        f.players.retain(|p| !p.up);
        let rest = matches!(f.doing, Doing::Resting { held: false, quiet: false });
        let since = f.since;
        let at = f.down.first().map(|d| d.at);
        let ring = f.ring;
        if lifted || f.speed != Vec2::ZERO || rest {
            self.request_redraw();
        }
        let t = ((self.time - since - RING_FROM) / (HOLD - RING_FROM)).clamp(0.0, 1.0) as f32;
        match (rest, at, ring) {
            (true, Some(at), _) if t > 0.0 => self.draw_ring(at, t, 0.0),
            (_, Some(at), Some((_, held))) => {
                let done = ((self.time - held) / 0.25) as f32;
                if done < 1.0 {
                    self.request_redraw();
                }
                self.draw_ring(at, 1.0, 1.0 - done.clamp(0.0, 1.0));
            }
            _ => {}
        }
    }

    /// Closes around a resting finger, big enough to be seen beside it. `lit`
    /// is the moment it has closed.
    fn draw_ring(&mut self, at: Vec2, t: f32, lit: f32) {
        const TOP: f32 = -std::f32::consts::FRAC_PI_2;
        let r = 34.0 + 4.0 * lit;
        self.overlay(layer::TOOLTIP, |ui| {
            let c = theme::BONE.alpha(0.25 + 0.5 * t);
            if t < 1.0 {
                ui.p.arc(at, r, TOP, TOP + std::f32::consts::TAU * t, (2.0, c));
            } else {
                ui.p.with_glow(0.4 + lit, |p| p.ring(at, r, 2.0, c.mix(theme::BONE, lit)));
            }
        });
    }
}
