//! The top edge of a faceplate: power, name, presets, voices, side chain.

use innards_devices::Preset;
use innards_song::{Device, Project, Track, proper_name, side_chain_loops};
use innards_ui::widgets::*;
use innards_ui::{Align, Edit, Icon, Id, Key, Placement, Rect, Sense, Tip, Ui, rect, theme, vec2};

use super::anatomy::Anatomy;
use super::controls::clear;
use super::{Act, Cx, Plate};
use crate::desk::{Clipboard, Desk, Place, id_of, name_after_sound};
use crate::library::Saved;
use crate::parts::zones::Sampler;
use crate::shell::pins::pin_text;

const PICKER: innards_ui::Vec2 = innards_ui::Vec2 { x: 288.0, y: 372.0 };

#[derive(Default)]
pub struct State {
    /// Name being edited.
    rename: Option<String>,
    /// The field isn't shown yet: focus can only be given to what is there.
    fresh: bool,
    keep: Keep,
    query: String,
    tag: Option<&'static str>,
    /// Highlighted row in the picker.
    row: usize,
    saved: Vec<Saved>,
}

/// Asks for a name and keeps a device in the user's library.
#[derive(Default)]
pub struct Keep {
    name: Option<String>,
    /// What it is good for, what kind of thing it is, and its colour.
    about: String,
    category: String,
    hue: f32,
    /// A device of the user's has that name: may it be replaced?
    replace: Option<Saved>,
}

/// Kinds of devices there are: of instruments, or of effects.
fn kinds(effect: bool) -> Vec<&'static str> {
    let all = crate::parts::catalogue::stock().iter().filter(|p| p.effect == effect).map(|p| p.category.as_str());
    let mut v: Vec<&str> = all.collect();
    v.sort_unstable();
    v.dedup();
    v
}

impl Keep {
    /// Ask next to `at`.
    pub fn ask(&mut self, ui: &mut Ui, d: &Device, at: Rect) {
        self.name = Some(d.preset.as_deref().map_or(d.name.clone(), proper_name));
        let meta = &d.patch.meta;
        (self.about, self.category, self.hue) = (meta.blurb.clone(), meta.category.clone(), meta.hue);
        let id = ui.id("save");
        ui.open_popup(id, at);
        ui.set_focus(TextField::new("save name").id(ui));
    }

    /// The question while it is open. Call it every frame, in the same place
    /// as [`Self::ask`].
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, device: u64) {
        let id = ui.id("save");
        if !ui.is_open(id) {
            *self = Self::default();
            return;
        }
        let Some(name) = &mut self.name else { return };
        let effect = desk.p.device(device).is_some_and(|d| !d.1.patch.inputs.is_empty());
        let (replace, about, category, hue) = (&mut self.replace, &mut self.about, &mut self.category, &mut self.hue);
        let (mut save, mut sure) = (false, false);
        ui.popover(id, vec2(300.0, 306.0), Placement::Below, |ui, r| {
            let mut r = r;
            let line = r.take_top(16.0);
            r.take_top(4.0);
            let t = TextField::new("save name").placeholder("Name").show(ui, r.take_top(28.0), name);
            if t.changed() {
                *replace = None;
            }
            r.take_top(8.0);
            TextArea::new("save about").placeholder("What is it good for? One sentence is enough.").show(ui, r.take_top(66.0), about);
            r.take_top(8.0);
            let mut row = r.take_top(28.0);
            ui.p.text_in(row.take_left(48.0), Align::Left, "Kind", &theme::small());
            let mut names = kinds(effect);
            let mut i = names.iter().position(|n| n == category).unwrap_or(names.len());
            let own = category.clone();
            if i == names.len() {
                names.push(if own.is_empty() { "None" } else { &own });
            }
            let shown: Vec<String> = names.iter().map(|n| crate::parts::title(n)).collect();
            let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
            if Dropdown::new("save kind").icon(crate::parts::category_icon(category)).show(ui, row, &mut i, &shown).edit.changed {
                *category = names[i].to_string();
            }
            r.take_top(8.0);
            let mut foot = r.take_bottom(28.0);
            r.take_bottom(8.0);
            HuePicker::new("save colour").show(ui, r, hue);
            if let Some(old) = replace {
                let text = ui.p.ellipsize(&format!("You already have “{}”. Replace it?", old.name), &theme::small(), line.w);
                ui.p.text_in(line, Align::Left, &text, &theme::small().color(theme::WARN));
                // By hand only: Enter comes too easily for something that
                // can't be undone.
                sure = Button::new("Replace").show(ui, foot.take_right(80.0)).clicked;
                foot.take_right(8.0);
                if Button::new("Keep both").primary().show(ui, foot.take_right(96.0)).clicked {
                    *name = desk.library.free_name(name);
                    save = true;
                }
            } else {
                ui.p.text_in(line, Align::Left, "Keep it for other songs as", &theme::small());
                let b = Button::new("Save").primary().enabled(!name.trim().is_empty());
                save = b.show(ui, foot.take_right(72.0)).clicked || t.submitted();
            }
        });
        if save {
            *replace = desk.library.in_the_way(name);
            sure = replace.is_none();
            ui.request_redraw();
        }
        if sure {
            let Some(mut d) = desk.p.device(device).map(|d| d.1.clone()) else { return };
            let meta = &mut std::sync::Arc::make_mut(&mut d.patch).meta;
            meta.blurb = about.trim().to_string();
            (meta.category, meta.hue) = (category.clone(), *hue);
            match desk.library.save_device(&d, name, &desk.p) {
                Ok(s) => {
                    // What had no name of its own has one now.
                    let empty = [innards_devices::blocks::empty_instrument(), innards_devices::blocks::empty_effect()];
                    if empty.iter().any(|e| e.name.eq_ignore_ascii_case(&d.name)) {
                        desk.edit("Rename device", |p| {
                            if let Some(d) = p.device_mut(device) {
                                d.name = s.name.clone();
                            }
                        });
                    }
                    desk.notice(format!("Saved {} to your devices", s.name));
                }
                Err(e) => desk.complain(format!("Couldn't save it: {e}")),
            }
            ui.close_popup(id);
        }
    }
}

/// The least width the header can live with.
pub fn least(ui: &mut Ui, desk: &Desk, id: u64, a: &Anatomy) -> f32 {
    let Some((_, d)) = desk.p.device(id) else { return 0.0 };
    let name = ui.p.text_width(&crate::parts::title(&d.name), &theme::strong()).min(150.0);
    let voices = if a.is_instrument() { 66.0 } else { 0.0 };
    let side = if d.has_sidechain() { 24.0 } else { 0.0 };
    34.0 + name + 12.0 + 92.0 + voices + side + 56.0
}

/// Knobs of a preset as the device would have them; `None` for the factory
/// setting.
fn differs(d: &Device, a: &Anatomy, preset: Option<&Preset>) -> bool {
    let want = |name: &str, default: f32| {
        preset.and_then(|p| p.params.iter().find(|q| q.0 == name)).map_or(default, |q| q.1)
    };
    let knob = |s: &innards_engine::ParamSpec| {
        // That comes from the song.
        if crate::parts::asks_for_key(s) {
            return false;
        }
        let v = d.params.get(&s.name).copied().unwrap_or(s.default);
        (v - want(&s.name, s.default)).abs() > 1e-4 * (s.max - s.min).abs()
    };
    let voice = preset.and_then(|p| p.voice).or(d.patch.meta.voice).unwrap_or_default();
    a.rewired || d.voice != voice || a.specs.iter().any(knob)
}

fn current<'a>(a: &'a Anatomy, d: &Device) -> Option<&'a Preset> {
    a.presets.iter().find(|p| Some(p.name) == d.preset.as_deref())
}

/// The next (or previous) preset; one step to undo however far you go.
pub fn step(desk: &mut Desk, a: &Anatomy, id: u64, by: i32) {
    let Some((_, d)) = desk.p.device(id) else { return };
    let n = a.presets.len() as i32;
    if n == 0 {
        return;
    }
    let at = a.presets.iter().position(|p| Some(p.name) == d.preset.as_deref());
    let next = match at {
        Some(i) => (i as i32 + by).rem_euclid(n),
        None if by > 0 => 0,
        None => n - 1,
    };
    wear(desk, id, &a.presets[next as usize]);
}

fn wear(desk: &mut Desk, id: u64, preset: &Preset) {
    desk.drag("Choose preset", id_of(&("preset", id)), |p| {
        let (track, key) = (p.device(id).map_or(0, |d| d.0.id), p.key);
        name_after_sound(p, track, |p| {
            if let Some(d) = p.device_mut(id) {
                crate::parts::dress(d, Some(preset), key);
            }
            crate::parts::listen(p, id);
        });
    });
}

pub fn device_menu(m: &mut Menu, desk: &Desk, id: u64) -> Option<Act> {
    let mut act = None;
    let mut item = |m: &mut Menu, icon, text, key, a| {
        if m.item_with(icon, text, key) {
            act = Some(a);
        }
    };
    item(m, Icon::DiveIn, "Open the wiring", "cmd+down", Act::Open);
    if Sampler::in_device(&desk.p, id).is_some() {
        item(m, Icon::Piano, "Sounds on the keys", "", Act::Zones);
    }
    if desk.p.device(id).is_some_and(|(t, _)| t.instrument.as_ref().is_some_and(|i| i.id != id)) {
        item(m, Icon::Layers, "Move into the voice", "", Act::Inside);
    }
    m.separator();
    item(m, Icon::Copy, "Copy", "cmd+c", Act::Copy);
    if matches!(desk.clipboard, Clipboard::Device(_)) {
        item(m, Icon::Paste, "Paste after this", "cmd+v", Act::Paste);
    }
    item(m, Icon::Duplicate, "Duplicate", "cmd+d", Act::Duplicate);
    item(m, Icon::Loop, "Replace…", "", Act::Replace);
    m.separator();
    item(m, Icon::Organ, "Share it as a file…", "", Act::Give);
    let pinned = desk.is_pinned(&Place::Patch { device: id, path: vec![] });
    item(m, Icon::Pin, pin_text(pinned), "", Act::Pin);
    let mut from = Vec::new();
    if let Some((_, d)) = desk.p.device(id) {
        crate::packs::origins(&d.patch, &mut from);
    }
    // Who made it is there to see, as far as it fits.
    from.iter().take(4).for_each(|o| m.heading(&format!("From {}", o.work.chars().take(60).collect::<String>())));
    m.separator();
    item(m, Icon::Trash, "Delete", "backspace", Act::Remove);
    act
}

impl Plate {
    pub(super) fn head(&mut self, ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, r: Rect) -> Option<Act> {
        let id = cx.id;
        let d = desk.p.device(id)?.1.clone();
        let mut act = None;
        let mut x = r.inset_xy(8.0, 5.0);
        ui.p.fill(r.inset_xy(1.0, 1.0), innards_ui::Radii::top(theme::R_PLATE - 1.0), theme::PLATE.alpha(0.72));
        if cx.alone {
            x.take_left(4.0);
            let open = x.take_right(24.0);
            if Button::icon(Icon::DiveIn).id("open").tip("Open the wiring", "See what it is made of, and change it. Or double-click the panel.").show(ui, open).clicked {
                act = Some(Act::Open);
            }
            voices(ui, desk, cx, &d, x.take_right(66.0).inset_xy(3.0, 1.0));
            let w = ui.p.text_width(&crate::parts::title(&d.name), &theme::strong()).ceil() + 2.0;
            ui.p.text_in(x.take_left(w), Align::Left, &crate::parts::title(&d.name), &theme::strong());
            x.take_left(8.0);
            self.preset_button(ui, desk, cx, &d, x);
            return act;
        }
        let power = x.take_left(24.0);
        let b = Button::icon(Icon::Power).id("power").on(cx.on).hue(cx.hue);
        if b.tip(if cx.on { "Bypass" } else { "Switch on" }, "The sound passes unchanged while it is off.").show(ui, power).clicked {
            desk.edit(if cx.on { "Bypass" } else { "Switch on" }, |p| {
                if let Some(d) = p.device_mut(id) {
                    d.bypass = !d.bypass;
                }
            });
        }
        x.take_left(4.0);

        // From the right: open, menu, voices, side chain.
        let open = x.take_right(24.0);
        if Button::icon(Icon::DiveIn).id("open").tip_key("Open the wiring", "Or double-click the plate.", "cmd+down").show(ui, open).clicked {
            act = Some(Act::Open);
        }
        if Sampler::in_device(&desk.p, id).is_some() {
            let b = Button::icon(Icon::Piano).id("zones").tip("Sounds on the keys", "Which sound plays on which key, and how hard it is struck for it.");
            if b.show(ui, x.take_right(24.0)).clicked {
                act = Some(Act::Zones);
            }
        }
        let more = x.take_right(24.0);
        let menu = ui.id("menu");
        if Button::icon(Icon::More).id("more").tip("Device menu", "").show(ui, more).clicked {
            ui.toggle_popup(menu, more);
        }
        let mut wish = Wish::default();
        ui.menu(menu, |m| {
            wish.reset = m.item_with(Icon::Undo, "All knobs back to the start", "");
            wish.rename = m.item_with(Icon::Pencil, "Rename", "");
            wish.save = m.item_with(Icon::Save, "Save as my own device…", "");
            m.separator();
            act = device_menu(m, desk, id).or(act);
        });
        if d.has_sidechain() {
            let side = x.take_right(24.0);
            self.side_chain(ui, desk, &d, cx, side);
        }
        if cx.a.is_instrument() {
            let v = x.take_right(66.0);
            voices(ui, desk, cx, &d, v.inset_xy(3.0, 1.0));
        }
        x.take_right(4.0);

        let name_w = ui.p.text_width(&crate::parts::title(&d.name), &theme::strong()).min(150.0).ceil() + 2.0;
        let name = x.take_left(name_w);
        act = self.name(ui, desk, cx, &d, name).or(act);
        x.take_left(8.0);
        // The field for a new name needs the room.
        if self.head.rename.is_none() {
            self.preset_button(ui, desk, cx, &d, x);
        }
        if wish.rename {
            self.head.rename = Some(d.name.clone());
            self.head.fresh = true;
            ui.request_redraw();
        }
        if wish.reset {
            desk.edit("Reset knobs", |p| reset(p, id));
        }
        if wish.save {
            self.head.keep.ask(ui, &d, r);
        }
        self.head.keep.show(ui, desk, id);
        act
    }

    fn name(&mut self, ui: &mut Ui, desk: &mut Desk, cx: &Cx, d: &Device, r: Rect) -> Option<Act> {
        if let Some(text) = &mut self.head.rename {
            let field = rect(r.x - 6.0, r.y, (r.w + 24.0).max(110.0), r.h);
            if std::mem::take(&mut self.head.fresh) {
                ui.set_focus(TextField::new("rename").id(ui));
            }
            let t = TextField::new("rename").show(ui, field, text);
            if t.finished() || t.status == TextStatus::Cancelled {
                let name = std::mem::take(text).trim().to_string();
                self.head.rename = None;
                if t.finished() && !name.is_empty() && name != d.name {
                    desk.edit("Rename device", |p| {
                        if let Some(d) = p.device_mut(cx.id) {
                            d.name = name;
                        }
                    });
                }
            }
            return None;
        }
        ui.p.text_in(r, Align::Left, &crate::parts::title(&d.name), &theme::strong());
        let resp = ui.interact(ui.id("name"), r, Sense::CLICK | Sense::DRAG);
        ui.name(&format!("name {}", cx.id), r);
        if resp.double_clicked {
            self.head.rename = Some(d.name.clone());
            self.head.fresh = true;
            ui.request_redraw();
        }
        ui.tooltip(&resp, || about(desk, cx, d));
        // Otherwise it is a handle like the rest of the plate.
        match () {
            _ if resp.drag_started => Some(Act::Grab),
            _ if resp.pressed => Some(Act::Select),
            _ => None,
        }
    }

    fn preset_button(&mut self, ui: &mut Ui, desk: &mut Desk, cx: &Cx, d: &Device, r: Rect) {
        let known = current(cx.a, d);
        let edited = differs(d, cx.a, known);
        let text = match (&d.preset, edited) {
            (Some(p), _) => proper_name(p),
            (None, false) => "Presets".into(),
            (None, _) => "Own setting".into(),
        };
        let st = theme::small();
        let mark = if edited && d.preset.is_some() { 9.0 } else { 0.0 };
        let steps = if r.w > 128.0 && !cx.a.presets.is_empty() { 36.0 } else { 0.0 };
        let w = (ui.p.text_width(&text, &st) + 24.0 + mark).min(r.w - steps);
        let b = rect(r.x, r.y + 1.0, w, r.h - 2.0);
        let picker = ui.id("presets");
        let resp = ui.interact(ui.id("preset button"), b, Sense::CLICK | Sense::TAB);
        ui.name("presets", b);
        let open = ui.is_open(picker);
        let c = ui.hover_mix(&resp, theme::BONE_DIM, theme::BONE);
        if resp.hovered || open {
            ui.set_cursor(innards_ui::Cursor::Pointer);
            ui.p.fill(b, theme::R_CONTROL, theme::BONE.alpha(0.07));
        }
        let mut inner = b.inset_xy(5.0, 0.0);
        let arrow = inner.take_right(10.0).center();
        ui.p.icon(Icon::ChevronDown, arrow, 9.0, c);
        if mark > 0.0 {
            let at = inner.take_right(mark).center();
            ui.p.circle(at, 2.0, cx.hue.base);
        }
        inner.take_right(2.0);
        ui.p.text_in(inner, Align::Left, &text, &st.color(c));
        ui.focus_ring(&resp, b, theme::R_CONTROL);
        ui.tooltip(&resp, || {
            let tip = Tip::new(if d.preset.is_some() { text.clone() } else { "Presets".into() });
            tip.text(if mark > 0.0 { "Changed since it was loaded." } else { "Pick a preset, or one of your own devices." })
        });
        if resp.clicked {
            self.head.query.clear();
            self.head.tag = None;
            // An effect in an instrument's place would be silent.
            let kind = cx.a.is_instrument();
            let fits = |s: &Saved| desk.library.load_device(s).is_ok_and(|p| p.inputs.is_empty() == kind);
            self.head.saved = desk.library.devices().into_iter().filter(fits).collect();
            self.head.row = cx.a.presets.iter().position(|p| Some(p.name) == d.preset.as_deref()).unwrap_or(0);
            ui.toggle_popup(picker, b);
            ui.set_focus(TextField::search(picker).id(ui));
        }
        if steps > 0.0 {
            let mut s = rect(b.right(), b.y, 36.0, b.h);
            for (icon, by, tip, key) in
                [(Icon::ChevronLeft, -1, "Previous preset", "cmd+["), (Icon::ChevronRight, 1, "Next preset", "cmd+]")]
            {
                if Button::icon(icon).id(tip).tip_key(tip, "", key).show(ui, s.take_left(18.0)).clicked {
                    step(desk, cx.a, cx.id, by);
                }
            }
        }
        let was = open;
        self.picker(ui, desk, cx, d, picker);
        if was && !ui.is_open(picker) {
            desk.seal();
        }
    }

    fn picker(&mut self, ui: &mut Ui, desk: &mut Desk, cx: &Cx, d: &Device, id: Id) {
        if !ui.is_open(id) {
            return;
        }
        let head = &mut self.head;
        let mut close = false;
        ui.popup(id, PICKER, Placement::Below, |ui, r| {
            let mut r = r.inset(10.0);
            let field = TextField::search(id).placeholder("Search presets").keep_focus();
            let t = field.show(ui, r.take_top(28.0), &mut head.query);
            crate::parts::space_plays(desk, &mut head.query);
            if t.changed() {
                head.row = 0;
            }
            r.take_top(8.0);
            tags(ui, &mut r, cx, &mut head.tag);
            let fits = |p: &Preset| {
                let tagged = head.tag.is_none_or(|t| p.tags.contains(&t));
                let text = format!("{} {}", p.name, p.tags.join(" "));
                tagged && (head.query.is_empty() || fuzzy(&head.query, &text).is_some())
            };
            let stock: Vec<&Preset> = cx.a.presets.iter().filter(|p| fits(p)).collect();
            let own: Vec<&Saved> = head
                .saved
                .iter()
                .filter(|s| head.tag.is_none() && (head.query.is_empty() || fuzzy(&head.query, &s.name).is_some()))
                .collect();
            let n = stock.len() + own.len();
            let step = ui.key_pressed(Key::Down) as i32 - ui.key_pressed(Key::Up) as i32;
            ui.consume_key(Key::Down);
            ui.consume_key(Key::Up);
            let mut pick = None;
            if step != 0 && n > 0 {
                head.row = (head.row as i32 + step).rem_euclid(n as i32) as usize;
                // Arrows let you hear one after the other.
                pick = Some(head.row).filter(|i| *i < stock.len());
            }
            if t.submitted() && n > 0 {
                pick = Some(head.row.min(n - 1));
                close = true;
            }
            let mut foot = r.take_bottom(26.0);
            r.take_bottom(6.0);
            let hair = ui.p.hair();
            ui.p.hline(foot.x, foot.right(), foot.y - 4.0, hair, theme::EDGE);
            if n == 0 {
                let text = if head.query.is_empty() { "No presets for this device." } else { "Nothing called that." };
                ui.p.text_in(r.take_top(32.0), Align::Left, text, &theme::small());
            }
            let edge = stock.len();
            let row_h = if ui.is_touch() { 38.0 } else { 26.0 };
            let to = rect(0.0, head.row as f32 * row_h, 1.0, row_h);
            let area = ScrollArea::new("rows").scroll_to((step != 0).then_some(to));
            list(ui, area, r, n, row_h, |ui, i, row| {
                let (name, detail, on) = match i.checked_sub(edge) {
                    None => (proper_name(stock[i].name), stock[i].tags.join(", "), d.preset.as_deref() == Some(stock[i].name)),
                    Some(k) => (own[k].name.clone(), "my own".to_string(), false),
                };
                let line = ListRow::new(&name).id(("row", i)).detail(&detail).selected(on || i == head.row);
                let line = if on { line.icon(Icon::Check) } else { line };
                let resp = line.show(ui, row).response;
                ui.name(&format!("preset {i}"), row);
                if resp.clicked {
                    pick = Some(i);
                    head.row = i;
                    close |= resp.double_clicked;
                }
                close |= resp.double_clicked;
            });
            if let Some(i) = pick {
                match i.checked_sub(edge) {
                    None => wear(desk, cx.id, stock[i]),
                    Some(k) => {
                        match desk.load_own(own[k]) {
                            Ok(patch) => super::replace(desk, cx.id, &patch, None),
                            Err(e) => desk.complain(format!("Can't open {}: {e}", own[k].name)),
                        }
                        close = true;
                    }
                }
            }
            let hint = if ui.is_touch() { "Tap to listen, twice to take" } else { "↑ ↓ to listen, double-click to take" };
            ui.p.text_in(foot.take_left(r.w), Align::Left, hint, &theme::small());
        });
        if close {
            ui.close_popup(id);
        }
    }

    fn side_chain(&mut self, ui: &mut Ui, desk: &mut Desk, d: &Device, cx: &Cx, r: Rect) {
        let menu = ui.id("side");
        let from = d.sidechain.and_then(|t| desk.p.track(t)).map(|t| (t.name.clone(), theme::hue(t.hue)));
        let loops = |t: u64| side_chain_loops(&desk.p, cx.id, t);
        let tip = match &from {
            Some((name, _)) if d.sidechain.is_some_and(loops) => {
                format!("Can't listen to {name}, which already hears this track: nothing arrives.")
            }
            Some((name, _)) => format!("Listens to {name}."),
            None => "Choose a track for it to listen to.".into(),
        };
        let b = Button::icon(Icon::Headphones).id("side").on(from.is_some()).hue(from.map_or(cx.hue, |f| f.1));
        if b.tip("Side chain", &tip).show(ui, r).clicked {
            ui.toggle_popup(menu, r);
        }
        let mut pick = None;
        ui.menu(menu, |m| {
            m.heading("Side chain from");
            if m.check("Nothing", d.sidechain.is_none()) {
                pick = Some(None);
            }
            let others = desk.p.tracks.iter().filter(|t| t.id != cx.track);
            let (never, fine): (Vec<_>, Vec<_>) = others.partition(|t| loops(t.id));
            let mut row = |m: &mut Menu, t: &Track, disabled| {
                let checked = (d.sidechain == Some(t.id)).then_some(true);
                if m.row(MenuRow { text: &t.name, hue: Some(theme::hue(t.hue)), checked, disabled, ..Default::default() }) {
                    pick = Some(Some(t.id));
                }
            };
            fine.iter().for_each(|t| row(m, t, false));
            if !never.is_empty() {
                m.separator();
                m.heading("Not possible: they hear this track");
                never.iter().for_each(|t| row(m, t, true));
            }
        });
        if let Some(to) = pick {
            let switch = cx.find("sidechain");
            desk.edit("Side chain", |p| {
                if let Some(d) = p.device_mut(cx.id) {
                    d.sidechain = to;
                    // Choosing a source is asking for it to be heard.
                    if switch.is_some() {
                        d.params.insert("sidechain".into(), to.is_some() as u8 as f32);
                    }
                }
            });
        }
    }
}

/// All knobs as the device came, but in the key of the song.
fn reset(p: &mut Project, id: u64) {
    let key = p.key;
    if let Some(d) = p.device_mut(id) {
        d.params.clear();
        d.preset = None;
        d.voice = d.patch.meta.voice.unwrap_or_default();
        crate::parts::dress(d, None, key);
    }
}

#[derive(Default)]
struct Wish {
    rename: bool,
    reset: bool,
    save: bool,
}

fn tags(ui: &mut Ui, r: &mut Rect, cx: &Cx, chosen: &mut Option<&'static str>) {
    let mut all: Vec<&'static str> = Vec::new();
    for t in cx.a.presets.iter().flat_map(|p| p.tags) {
        if !all.contains(t) {
            all.push(t);
        }
    }
    if all.len() < 2 {
        return;
    }
    let (mut x, mut y, mut end) = (r.x, r.y, r.y);
    for t in all {
        let on = *chosen == Some(t);
        let chip = Chip::new(t).id(("tag", t)).selected(on).hue(cx.hue);
        let w = chip.width(ui);
        if x + w > r.right() {
            (x, y) = (r.x, y + CHIP_H + 4.0);
        }
        // Two rows are plenty; the rest is found by typing.
        if y > r.y + CHIP_H + 5.0 {
            break;
        }
        if chip.show(ui, rect(x, y, w, CHIP_H)).response.clicked {
            *chosen = if on { None } else { Some(t) };
        }
        x += w + 4.0;
        end = y + CHIP_H;
    }
    r.take_top(end - r.y + 8.0);
}

fn about(desk: &Desk, cx: &Cx, d: &Device) -> Tip {
    let mut text = d.patch.meta.blurb.clone();
    if let Some(h) = desk.studio.device(cx.id) {
        let i = h.info();
        let ms = h.latency() as f32 / desk.studio.sample_rate() * 1000.0;
        text += &format!("\n{} operations per sample", i.instructions);
        if !i.chips.is_empty() {
            text += &format!(", {} chips", i.chips.len());
        }
        if ms > 0.05 {
            text += &format!("\nLate by {ms:.1} ms (made up for)");
        }
        if cx.a.is_instrument() {
            text += &format!("\n{} of {} voices sounding", h.sounding_voices(), cx.voice.voices);
        }
    }
    let tip = Tip::new(d.patch.name.clone()).text(text);
    if cx.a.rewired { tip.value("rewired") } else { tip }
}

/// Poly or mono, how many, stacked how, gliding or not.
fn voices(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, d: &Device, r: Rect) {
    let mode = d.voice;
    let mut text = if mode.voices == 1 { "Mono".to_string() } else { format!("{} voices", mode.voices) };
    if mode.unison > 1 {
        text = if mode.voices == 1 { format!("Mono ×{}", mode.unison) } else { format!("{} ×{}", mode.voices, mode.unison) };
    }
    let id = ui.id("voices");
    if Button::new(&text).id("voices button").ghost().tip("Voices", "How notes share the instrument.").show(ui, r).clicked {
        ui.toggle_popup(id, r);
    }
    let mut v = mode;
    let mut edit = Edit::NONE;
    ui.popover(id, vec2(248.0, 156.0), Placement::Below, |ui, r| {
        let mut r = r;
        let mut kind = if mode.voices > 1 { 0 } else { 1 + mode.legato as usize };
        let seg = Segmented::new("kind").hue(cx.hue).show(ui, r.take_top(26.0), &mut kind, &["Poly", "Mono", "Legato"]);
        if seg.changed() {
            v.voices = if kind == 0 { 8 } else { 1 };
            v.legato = kind == 2;
            edit = edit.or(seg.edit);
        }
        r.take_top(12.0);
        let text = match kind {
            0 => "Every key gets its own voice.",
            1 => "One note at a time; each strikes anew.",
            _ => "One note at a time; tied notes slide.",
        };
        ui.p.text_in(r.take_top(14.0), Align::Left, text, &theme::small());
        r.take_top(12.0);
        let knob = |ui: &mut Ui, i: usize, k: Knob, x: &mut f32| {
            let c = r.col(i, 4, 0.0);
            clear(ui, vec2(c.center().x, c.y + 20.0), 30.0);
            k.hue(cx.hue).show(ui, rect(c.x + 4.0, c.y, c.w - 8.0, 56.0), x).edit
        };
        let (mut n, mut u) = (v.voices as f32, v.unison as f32);
        let count = |a, b| ValueRange::stepped(a, b, 1.0);
        edit = edit.or(ui.disabled(kind != 0, |ui| {
            knob(ui, 0, Knob::new("Voices").range(count(2.0, 16.0)).unit(Unit::Count("")).default(8.0), &mut n)
        }));
        if kind == 0 {
            v.voices = n as u8;
        }
        edit = edit.or(knob(ui, 1, Knob::new("Unison").range(count(1.0, 8.0)).unit(Unit::Count("")).default(1.0), &mut u));
        v.unison = u as u8;
        let detune = Knob::new("Detune").range(ValueRange::linear(0.0, 100.0)).unit(Unit::Cents).default(12.0);
        edit = edit.or(knob(ui, 2, detune, &mut v.detune));
        let glide = Knob::new("Glide").range(ValueRange::power(0.0, 2.0, 4.0)).unit(Unit::Seconds).default(0.0);
        edit = edit.or(knob(ui, 3, glide, &mut v.glide));
    });
    if edit.changed || edit.ended {
        cx.hand.change(desk, "Change voices", id_of(&("voices", cx.id)), edit, |p| {
            if let Some(d) = p.device_mut(cx.id) {
                d.voice = v;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knobs_that_are_reset_stay_in_the_key_of_the_song() {
        let mut p = Project { key: innards_song::Key { root: 6, scale: 2 }, ..Default::default() };
        let track = p.add_track("Voice", innards_song::TrackKind::Audio, 0.0);
        let id = p.add_insert(track, &innards_devices::patch("choir").expect("a choir"));
        let of = |p: &Project| p.device(id).map(|d| (d.1.param("key"), d.1.param("scale"), d.1.params.len())).expect("a device");
        p.device_mut(id).expect("a device").params.insert("mix".into(), 0.1);
        reset(&mut p, id);
        assert_eq!(of(&p), (Some(6.0), Some(2.0), 2));
    }
}
