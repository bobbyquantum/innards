//! First steps: four small notes the first time a song is open, one after
//! the other, each gone for good once its thing has been done.

use innards_ui::theme;
use innards_ui::{Align, Icon, Rect, Sense, Shortcut, Ui, Vec2, layer, rect, smoothstep, vec2};

use crate::library::Library;

const FILE: &str = "first-steps.txt";
const TEXTS: [(&str, &str, &str); 4] = [
    ("Hear it", "Plays and stops, wherever you are.", "space"),
    ("Go deeper", "Double-click anything to look inside: a clip, a device, the parts in it. Esc comes back up.", ""),
    ("Play it yourself", "Turns your letter keys into a piano for the selected track.", "cmd+shift+k"),
    ("Do anything", "Every command, device and song by name.", "cmd+k"),
];
/// The same for fingers.
const TOUCH: [&str; 4] = [
    TEXTS[0].1,
    "Tap anything twice to look inside: a clip, a device, the parts in it. Hold a finger on it to move it, or for its menu.",
    "Shows a keyboard for the selected track.",
    TEXTS[3].1,
];

#[derive(Default)]
pub struct Steps {
    /// `None` until looked up. All of them = nothing left to say.
    done: Option<usize>,
    /// Off for tests and pictures.
    on: bool,
    /// When the present note may appear.
    from: Option<f64>,
    was_playing: Option<bool>,
}

/// What a note needs to know about the rest.
pub struct Scene {
    pub playing: bool,
    pub depth: usize,
    pub palette: bool,
    /// The letter keys play notes.
    pub keys: bool,
    /// Where the play button, the piano button, the arrangement and the
    /// search button are.
    pub play: Option<Rect>,
    pub piano: Option<Rect>,
    pub stage: Rect,
    /// One of the clips.
    pub clip: Option<Rect>,
    pub search: Option<Rect>,
}

impl Steps {
    pub fn new(on: bool) -> Self {
        Self { on, ..Default::default() }
    }

    pub fn again(&mut self, library: &Library) {
        self.done = Some(0);
        self.on = true;
        library.write(FILE, "0");
    }

    fn next(&mut self, library: &Library, now: f64) {
        let done = self.done.unwrap_or(0) + 1;
        self.done = Some(done);
        // Not all at once.
        self.from = Some(now + 1.6);
        library.write(FILE, &done.to_string());
    }

    pub fn show(&mut self, ui: &mut Ui, library: &Library, s: &Scene) {
        if !self.on {
            return;
        }
        let step = *self.done.get_or_insert_with(|| library.read(FILE).trim().parse().unwrap_or(0));
        if step >= TEXTS.len() || s.depth < 2 {
            return;
        }
        let now = ui.time();
        let from = *self.from.get_or_insert(now + 1.2);
        let played = self.was_playing.replace(s.playing).is_some_and(|p| p != s.playing);
        let did = match step {
            // A demo that plays already has shown it.
            0 => s.playing || now > from && played,
            1 => s.depth > 2,
            2 => s.keys,
            _ => s.palette,
        };
        if did {
            return self.next(library, now);
        }
        if now < from {
            return ui.request_redraw_after((from - now) as f32);
        }
        if ui.any_popup_open() {
            return;
        }
        let near = match step {
            0 => s.play,
            2 => s.piano,
            1 => s.clip.map(|r| rect(r.center().x, r.bottom() - 4.0, 0.0, 0.0)).or(Some(rect(s.stage.center().x, s.stage.y + s.stage.h * 0.28, 0.0, 0.0))),
            _ => s.search,
        };
        let age = ((now - from) as f32 * 3.0).min(1.0);
        if age < 1.0 {
            ui.request_redraw();
        }
        if near.is_some_and(|r| note(ui, step, r, smoothstep(0.0, 1.0, age))) {
            self.next(library, now);
        }
    }
}

/// One note below `near`; true if it was sent away.
fn note(ui: &mut Ui, step: usize, near: Rect, age: f32) -> bool {
    let (title, text, key) = TEXTS[step];
    let (text, key) = if ui.is_touch() { (TOUCH[step], "") } else { (text, key) };
    let st = theme::small().color(theme::BONE_DIM.mix(theme::BONE, 0.4));
    let w = 236.0;
    let lines = ui.p.wrap(text, &st, w - 28.0);
    let h = 46.0 + lines.len() as f32 * 16.0;
    let window = ui.window();
    let x = (near.center().x - w / 2.0).clamp(8.0, window.w - w - 8.0);
    let above = near.bottom() + 14.0 + h > window.h;
    let y = if above { near.y - 14.0 - h - 6.0 * (1.0 - age) } else { near.bottom() + 14.0 + 6.0 * (1.0 - age) };
    let r = rect(x, y, w, h);
    let wire = if above { (near.y - 3.0, r.bottom()) } else { (near.bottom() + 3.0, r.y) };
    let mut away = false;
    ui.overlay(layer::POPUP, |ui| {
        ui.opacity(age, |ui| {
            ui.interact(ui.id("note"), r, Sense::BLOCK);
            ui.p.frosted(r, theme::R_PLATE, theme::PLATE_HI.alpha(0.82), theme::BONE_FAINT);
            pointer(ui, near.center().x.clamp(r.x + 16.0, r.right() - 16.0), wire.0, wire.1);
            let mut x = r.inset_xy(14.0, 0.0);
            x.skip_top(9.0);
            let mut head = x.take_top(20.0);
            let close = head.take_right(20.0);
            let c = ui.interact(ui.id("away"), close, Sense::CLICK);
            ui.name("Got it", close);
            ui.p.icon(Icon::Close, close.center(), 11.0, if c.hovered { theme::BONE } else { theme::BONE_DIM });
            ui.tooltip(&c, || innards_ui::Tip::new("Got it"));
            away = c.clicked;
            let tw = ui.p.text_in(head, Align::Left, title, &theme::strong());
            if let Some(k) = Shortcut::parse(key).filter(|_| !key.is_empty()) {
                head.take_left(tw + 8.0);
                key_cap(ui, head, &k.to_string());
            }
            for i in 0..TEXTS.len() {
                let at = vec2(close.x - 12.0 - 7.0 * (TEXTS.len() - 1 - i) as f32, close.center().y);
                ui.p.circle(at, 1.6, if i == step { theme::DYE } else { theme::BONE_FAINT });
            }
            x.skip_top(4.0);
            for l in &lines {
                ui.p.text_in(x.take_top(16.0), Align::Left, l, &st);
            }
        });
    });
    away
}

/// A thin wire from the note to what it is about.
fn pointer(ui: &mut Ui, x: f32, from: f32, to: f32) {
    let beat = (ui.time() * 0.9).fract() as f32;
    ui.request_redraw_after(1.0 / 30.0);
    let (a, b): (Vec2, Vec2) = (vec2(x, from), vec2(x, to));
    ui.p.line(a, b, (1.0, theme::DYE.alpha(0.55)));
    ui.p.with_glow(1.0, |p| {
        p.circle(a, 2.2, theme::DYE);
        p.circle(b.lerp(a, beat), 1.6, theme::DYE.alpha(1.0 - beat));
    });
}

/// A key as it looks on the keyboard; returns its width.
pub fn key_cap(ui: &mut Ui, r: Rect, text: &str) -> f32 {
    let st = theme::small().size(11.0).color(theme::BONE);
    let w = (ui.p.text_width(text, &st) + 10.0).max(18.0);
    let cap = rect(r.x, r.center().y - 9.0, w, 18.0);
    ui.p.plate(cap, 3.0, theme::BONE.alpha(0.07), ui.p.hair(), theme::BONE_FAINT);
    ui.p.text_in(cap, Align::Center, text, &st);
    w
}
