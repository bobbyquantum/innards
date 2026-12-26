//! What is kept at hand: places pinned to the bottom of the bar that shows how
//! deep one is. The bar is the way in; a pin is a way straight there.

use innards_song::MASTER;
use innards_song::pins::Pin;
use innards_ui::widgets::{Button, Depth, Menu, Rail, TILE_H, rail_tile};
use innards_ui::{Command, Icon, Rect, Response, Sense, Tip, Ui, rect, theme};

use super::Shell;
use crate::desk::{Desk, Place};
use crate::parts::{place_hue, place_icon, place_name, thumb};

/// From one pin to the next.
const STEP: f32 = TILE_H + 8.0;
/// The line above them.
const LINE: f32 = 14.0;
const MORE_H: f32 = 26.0;

/// What a pin leads to, on the screen.
pub fn place_of(pin: &Pin) -> Place {
    match pin.clone() {
        Pin::Mixer => Place::Mixer,
        Pin::Track(t) => Place::Track(t),
        Pin::Clip(c) => Place::Clip(c),
        Pin::Wiring { device, path } => Place::Patch { device, path },
        Pin::Circuit { device, path, node } => Place::Circuit { device, path, node },
        Pin::Keys { device, path, node } => Place::Zones { device, path, node },
        Pin::Sample(s) => Place::Sample(s),
    }
}

/// Home and the song are at the top of the bar at all times.
pub fn pin_to(place: &Place) -> Option<Pin> {
    Some(match place.clone() {
        Place::Home | Place::Song => return None,
        Place::Mixer => Pin::Mixer,
        Place::Track(t) => Pin::Track(t),
        Place::Clip(c) => Pin::Clip(c),
        Place::Patch { device, path } => Pin::Wiring { device, path },
        Place::Circuit { device, path, node } => Pin::Circuit { device, path, node },
        Place::Zones { device, path, node } => Pin::Keys { device, path, node },
        Place::Sample(s) => Pin::Sample(s),
    })
}

/// How a pin is called where there is no picture beside it.
fn full_name(desk: &Desk, place: &Place) -> String {
    let name = place_name(desk, place);
    match place {
        Place::Track(t) if *t != MASTER => format!("{name}, devices"),
        Place::Patch { .. } => format!("{name}, wiring"),
        Place::Clip(c) => match desk.p.clip(*c) {
            Some((t, _)) if t.name != name => format!("{name}, {}", t.name),
            _ => format!("{name}, clip"),
        },
        _ => name,
    }
}

/// A row for menus that pins what the menu is about, or lets go of it.
pub fn menu_row(m: &mut Menu, desk: &Desk, place: &Place) -> bool {
    m.item_with(Icon::Pin, pin_text(desk.is_pinned(place)), "")
}

pub fn pin_text(pinned: bool) -> &'static str {
    if pinned { "Unpin from the side bar" } else { "Pin to the side bar" }
}

enum Wish {
    Go(Place, Rect),
    Toggle(Place),
    /// To this position among those that are shown.
    Move(Pin, usize),
    Seal,
}

impl Shell {
    /// Below the levels of the rail.
    pub(super) fn pins(&mut self, ui: &mut Ui, r: Rect, rail: &Rail, levels: &[Place]) {
        let mut wish = None;
        for (i, (resp, at)) in rail.tiles.iter().enumerate() {
            let place = &levels[i];
            if pin_to(place).is_none() {
                continue;
            }
            ui.context_menu(resp, |m| {
                if menu_row(m, &self.desk, place) {
                    wish = Some(Wish::Toggle(place.clone()));
                }
            });
            // Where one is, it is there to see that there are pins at all.
            if i + 1 == levels.len() && self.badge(ui, ("pin", i), *at, place) {
                wish = Some(Wish::Toggle(place.clone()));
            }
        }
        let shown: Vec<Pin> = self.desk.pins().cloned().collect();
        let room = r.bottom() - 8.0 - rail.end - LINE;
        if !shown.is_empty() && room >= MORE_H {
            wish = self.pin_tiles(ui, r, &shown, room).or(wish);
        }
        match wish {
            Some(Wish::Go(place, from)) => self.go_to_pin(ui, &place, Some(from)),
            Some(Wish::Toggle(place)) => self.desk.toggle_pin(&place),
            Some(Wish::Move(pin, to)) => self.desk.move_pin(&pin, to),
            Some(Wish::Seal) => self.desk.seal(),
            None => {}
        }
    }

    fn pin_tiles(&self, ui: &mut Ui, r: Rect, shown: &[Pin], room: f32) -> Option<Wish> {
        let mut wish = None;
        let all = shown.len();
        let fit = if all as f32 * STEP <= room { all } else { ((room - MORE_H) / STEP).max(0.0) as usize };
        let h = fit as f32 * STEP + if fit < all { MORE_H } else { 0.0 };
        let top = r.bottom() - 8.0 - h;
        let cx = r.center().x;
        ui.p.hline(cx - 14.0, cx + 14.0, top - LINE * 0.5 - 2.0, 1.0, theme::BONE_FAINT.alpha(0.7));
        for (i, pin) in shown.iter().take(fit).enumerate() {
            let place = place_of(pin);
            let name = place_name(&self.desk, &place);
            let at = rect(r.x, top + i as f32 * STEP, r.w, TILE_H);
            // By what it is, so that it is still held when it has moved.
            let resp = ui.interact(ui.id(("pinned", format!("{pin:?}"))), at, Sense::CLICK | Sense::DRAG | Sense::TAB);
            ui.name(&format!("pinned {name}"), at);
            let look = Depth { label: &name, hue: place_hue(&self.desk, &place), icon: place_icon(&self.desk, &place) };
            let here = *self.desk.place() == place;
            let picture = rail_tile(ui, &resp, at, &look, here || resp.dragging, |ui, r| thumb::place(ui, &self.desk, &place, r));
            ui.focus_ring(&resp, picture, theme::R_CONTROL);
            let key = if i < 9 { format!("alt+{}", i + 1) } else { String::new() };
            ui.tooltip(&resp, || {
                let tip = Tip::new(full_name(&self.desk, &place)).text("Straight there. Drag it up or down to sort, right-click to unpin it.");
                if key.is_empty() { tip } else { tip.shortcut(&key) }
            });
            if resp.clicked || ui.activated(&resp) {
                wish = Some(Wish::Go(place.clone(), picture));
            }
            if resp.dragging {
                let to = ((resp.pointer.y - top) / STEP).clamp(0.0, fit as f32 - 1.0) as usize;
                if to != i {
                    wish = Some(Wish::Move(pin.clone(), to));
                }
            }
            if resp.drag_stopped {
                wish = Some(Wish::Seal);
            }
            ui.context_menu(&resp, |m| {
                if menu_row(m, &self.desk, &place) {
                    wish = Some(Wish::Toggle(place.clone()));
                }
            });
        }
        if fit < all {
            let at = rect(r.x, r.bottom() - 8.0 - MORE_H, r.w, MORE_H).centered(40.0, 22.0);
            let menu = ui.id("more pins");
            let b = Button::icon(Icon::More).id("more pins button").tip("More pins", "There is no room for all of them.");
            if b.show(ui, at).clicked {
                ui.toggle_popup(menu, at);
            }
            ui.name("more pins", at);
            ui.menu(menu, |m| {
                for pin in &shown[fit..] {
                    let place = place_of(pin);
                    if m.item_with(place_icon(&self.desk, &place), &full_name(&self.desk, &place), "") {
                        wish = Some(Wish::Go(place, at));
                    }
                }
            });
        }
        wish
    }

    /// The little pin at the corner of a tile. True when it was clicked.
    fn badge(&self, ui: &mut Ui, id: impl std::hash::Hash, tile: Rect, place: &Place) -> bool {
        let pinned = self.desk.is_pinned(place);
        let at = rect(tile.right() - 9.0, tile.y - 9.0, 16.0, 16.0);
        let resp: Response = ui.interact(ui.id(id), at, Sense::CLICK);
        ui.name("pin this", at);
        let hover = ui.animate_bool(resp.id.with("hover"), resp.hovered);
        let hue = place_hue(&self.desk, place).base;
        let c = if pinned { hue } else { theme::BONE_DIM.mix(theme::BONE, hover) };
        ui.p.circle(at.center(), 7.5, theme::FILM);
        ui.p.ring(at.center(), 7.5, ui.p.hair().max(0.75), if pinned { hue } else { theme::BONE_FAINT.mix(theme::BONE_DIM, hover) });
        ui.p.icon(Icon::Pin, at.center(), 11.0, c);
        ui.tooltip(&resp, || match pinned {
            true => Tip::new("Unpin").text("Takes it from the bottom of this bar."),
            false => Tip::new("Pin to the side bar").text("Keeps this place at the bottom of the bar, one click away from anywhere in the song."),
        });
        resp.clicked
    }

    fn go_to_pin(&mut self, ui: &Ui, place: &Place, from: Option<Rect>) {
        if self.desk.place() == place {
            return;
        }
        // On phones a page of the dock may be in front.
        self.paged = false;
        self.desk.dive_from = from.map(|r| ui.p.to_window().apply_rect(r));
        self.desk.go_straight(place);
    }

    /// In the palette and by keys. It is also how phones, which have no bar,
    /// come to their pins.
    pub(super) fn pin_commands(&mut self, ui: &mut Ui) {
        let here = self.desk.place().clone();
        if pin_to(&here).is_some() {
            let name = if self.desk.is_pinned(&here) { "Unpin this place" } else { "Pin this place" };
            if ui.command(Command::new(name).category("View").icon(Icon::Pin)) {
                self.desk.toggle_pin(&here);
            }
        }
        let places: Vec<Place> = self.desk.pins().map(place_of).collect();
        let names = self.pin_names();
        for (i, (place, name)) in places.iter().zip(&names).enumerate() {
            let c = Command::new(name).category("Pinned").icon(place_icon(&self.desk, place));
            let key = format!("alt+{}", i + 1);
            if ui.command(if i < 9 { c.shortcut(&key) } else { c }) {
                self.go_to_pin(ui, place, None);
            }
        }
    }

    /// For the menu of phones: what each command is called, and its button.
    pub(super) fn pin_entries(&self) -> Vec<(String, String, Icon)> {
        let here = self.desk.place();
        let pin = pin_to(here).map(|_| match self.desk.is_pinned(here) {
            true => ("Unpin this place".to_string(), "Unpin this".to_string(), Icon::Pin),
            false => ("Pin this place".to_string(), "Pin this".to_string(), Icon::Pin),
        });
        let places = self.desk.pins().map(place_of);
        let pins = places.zip(self.pin_names()).map(|(p, name)| (name, place_name(&self.desk, &p), place_icon(&self.desk, &p)));
        pin.into_iter().chain(pins).collect()
    }

    /// Commands go by their names, so that no two may have the same.
    pub(super) fn pin_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for pin in self.desk.pins() {
            let name = format!("Go to {}", full_name(&self.desk, &place_of(pin)));
            let same = |n: &str| names.iter().any(|o| o == n);
            let free = (2..).map(|i| format!("{name} ({i})")).find(|n| !same(n));
            let name = if same(&name) { free.unwrap_or_default() } else { name };
            names.push(name);
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use innards_ui::{Headless, vec2};

    use super::*;
    use crate::fixture;

    struct Bar {
        shell: Shell,
        h: Headless,
        /// The bass, and a wiring inside its voice.
        bass: u64,
        osc: Place,
    }

    impl Bar {
        fn new(w: u32, h: u32) -> Self {
            let mut desk = Desk::offline();
            desk.open(fixture::song(), None);
            let d = desk.p.tracks[0].instrument.as_ref().expect("an instrument");
            let node = d.patch.nodes.iter().find(|n| n.label == "oscillators").expect("oscillators").id;
            let (bass, osc) = (d.id, Place::Patch { device: d.id, path: vec![node] });
            let mut bar = Self { shell: Shell::new(desk), h: Headless::new(w, h, 1.0).expect("headless"), bass, osc };
            bar.go();
            bar
        }
        fn go(&mut self) {
            for _ in 0..3 {
                self.h.wait(400).frame(&mut self.shell);
            }
        }
        fn click(&mut self, name: &str) {
            self.h.click_on(name);
            self.go();
        }
        fn visit(&mut self, place: Place) {
            self.shell.desk.go_straight(&place);
            self.go();
        }
        fn wiring(&self) -> Place {
            Place::Patch { device: self.bass, path: vec![] }
        }
        fn shown(&self) -> Vec<Place> {
            self.shell.desk.pins().map(place_of).collect()
        }
        fn picture(&mut self, name: &str) {
            if let Some(to) = std::env::var_os("PICTURES") {
                self.h.screenshot(&std::path::Path::new(&to).join(name)).unwrap();
            }
        }
    }

    #[test]
    fn a_pinned_place_is_one_click_away() {
        let mut b = Bar::new(1440, 900);
        assert!(b.h.find("pin this").is_none(), "the song is at the top at all times");
        let osc = b.osc.clone();
        b.visit(osc.clone());
        b.click("pin this");
        assert_eq!(b.shown(), std::slice::from_ref(&osc));
        b.picture("pins-one.png");
        let pin = b.shell.desk.pins().next().map(|_| place_name(&b.shell.desk, &osc)).unwrap();
        b.visit(Place::Mixer);
        b.click(&format!("pinned {pin}"));
        let inside = |p: &Bar| p.shell.desk.depth().to_vec();
        assert_eq!(inside(&b), [Place::Home, Place::Song, b.wiring(), osc.clone()], "with the way up from there");
        // By key, too.
        b.shell.desk.go([]);
        b.go();
        b.h.key("alt+1");
        b.go();
        assert_eq!(b.shell.desk.place(), &osc);
        // The same little pin lets go of it.
        b.click("pin this");
        assert_eq!(b.shown(), []);
        b.shell.desk.undo();
        assert_eq!(b.shown(), [osc]);
    }

    #[test]
    fn home_keeps_the_way_back_to_the_song_and_its_pins() {
        let mut b = Bar::new(1440, 900);
        b.shell.desk.toggle_pin(&Place::Mixer);
        b.click("depth Home");
        assert_eq!(b.shell.desk.place(), &Place::Home);
        b.picture("pins-home.png");
        b.click("depth Song");
        assert_eq!(b.shell.desk.depth(), [Place::Home, Place::Song]);
        b.click("depth Home");
        b.click("pinned Mixer");
        assert_eq!(b.shell.desk.depth(), [Place::Home, Place::Song, Place::Mixer]);
        b.click("depth Home");
        b.h.key("alt+1");
        b.go();
        assert_eq!(b.shell.desk.place(), &Place::Mixer);
        // Nothing to go back to: nothing there.
        let mut fresh = Shell::new(Desk::offline());
        b.h.wait(400).frame(&mut fresh).wait(400).frame(&mut fresh);
        assert!(b.h.find("depth Home").is_none());
    }

    #[test]
    fn menus_pin_what_they_are_about() {
        let mut b = Bar::new(1440, 900);
        let head = b.h.find("head Bass").unwrap();
        b.h.right_click(vec2(head.x + 70.0, head.y + 14.0));
        b.go();
        b.click("Pin to the side bar");
        let track = Place::Track(b.shell.desk.p.tracks[0].id);
        assert_eq!(b.shown(), std::slice::from_ref(&track));
        // A pin has the same menu.
        let tile = b.h.find("pinned Bass").unwrap();
        b.h.right_click(tile.center());
        b.go();
        b.click("Unpin from the side bar");
        assert_eq!(b.shown(), []);
        // So has a level of the bar that one is not at.
        b.shell.desk.go([track.clone(), b.wiring()]);
        b.go();
        let level = b.h.find("depth Bass").unwrap();
        b.h.right_click(level.center());
        b.go();
        b.click("Pin to the side bar");
        assert_eq!(b.shown(), [track]);
    }

    #[test]
    fn pins_are_sorted_by_dragging_as_one_step() {
        let mut b = Bar::new(1440, 900);
        let clip = Place::Clip(b.shell.desk.p.tracks[0].clips[0].id);
        let all = [Place::Mixer, b.wiring(), clip];
        all.iter().for_each(|p| b.shell.desk.toggle_pin(p));
        b.go();
        let tile = b.h.find("pinned Mixer").unwrap();
        b.h.move_to(tile.center()).press(innards_ui::MouseButton::Primary).frame(&mut b.shell);
        for i in 1..=12 {
            b.h.move_to(tile.center() + vec2(0.0, i as f32 * 10.0)).wait(20).frame(&mut b.shell);
        }
        b.h.release(innards_ui::MouseButton::Primary);
        b.go();
        assert_eq!(b.shown(), [all[1].clone(), all[2].clone(), all[0].clone()]);
        assert_eq!(b.shell.desk.place(), &Place::Song, "that was no click");
        b.picture("pins-song.png");
        b.shell.desk.undo();
        assert_eq!(b.shown(), all);
    }

    #[test]
    fn a_pin_goes_with_what_it_leads_to_and_comes_back_with_it() {
        let mut b = Bar::new(1440, 900);
        let t = b.shell.desk.p.tracks[0].id;
        let wiring = b.wiring();
        b.shell.desk.toggle_pin(&wiring);
        b.shell.desk.edit("Delete track", |p| p.remove_track(t));
        b.go();
        assert_eq!(b.shown(), []);
        b.shell.desk.undo();
        b.go();
        assert_eq!(b.shown(), [wiring]);
    }

    #[test]
    fn a_low_window_has_the_rest_of_the_pins_in_a_menu() {
        let mut b = Bar::new(1100, 600);
        let mut all: Vec<Place> = b.shell.desk.p.tracks.iter().map(|t| Place::Track(t.id)).collect();
        all.extend(b.shell.desk.p.tracks.iter().flat_map(|t| t.clips.iter().map(|c| Place::Clip(c.id))).take(5));
        all.push(b.wiring());
        all.iter().for_each(|p| b.shell.desk.toggle_pin(p));
        let osc = b.osc.clone();
        b.visit(osc);
        b.picture("pins-low.png");
        b.click("more pins");
        b.click(&full_name(&b.shell.desk, &b.wiring()));
        assert_eq!(b.shell.desk.place(), &b.wiring());
        // However deep one is and however many there are, nothing lies on
        // top of something else.
        let bottom = b.h.names().filter(|(n, _)| n.starts_with("depth ")).map(|n| n.1.bottom()).fold(0.0, f32::max);
        let first = b.h.names().filter(|(n, _)| n.starts_with("pinned ") || *n == "more pins").map(|n| n.1.y).fold(9e9, f32::min);
        assert!(bottom <= first, "{bottom} {first}");
    }

    #[test]
    fn a_phone_has_its_pins_in_the_menu() {
        let mut b = Bar::new(412, 915);
        b.visit(Place::Mixer);
        b.click("Menu");
        b.click("menu Pin this");
        assert_eq!(b.shown(), [Place::Mixer]);
        b.shell.desk.go([]);
        b.go();
        b.click("Menu");
        b.picture("pins-phone.png");
        b.click("menu Mixer");
        assert_eq!(b.shell.desk.place(), &Place::Mixer);
    }

    #[test]
    fn no_two_pins_are_called_the_same() {
        let mut b = Bar::new(1440, 900);
        for t in 0..2 {
            let t = b.shell.desk.p.tracks[t].id;
            b.shell.desk.edit("Rename", |p| p.track_mut(t).unwrap().name = "Same".into());
            b.shell.desk.toggle_pin(&Place::Track(t));
        }
        let names = b.shell.pin_names();
        assert!(names.len() == 2 && names[0] != names[1], "{names:?}");
    }
}
