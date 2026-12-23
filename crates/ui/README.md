# innards-ui

Renderer, theme and widgets of innards. This is the contract for view authors:
draw everything with it, so that it all looks and behaves as one instrument.

The examples below are compiled by `cargo test`. The API docs of each item say
more (`cargo doc -p innards-ui --open`); `examples/gallery` uses all of it.

```sh
cargo run -p innards-ui --release --example gallery -- <outdir> [filter]   # PNGs
cargo run -p innards-ui --release --example gallery -- bench               # frame times
```

## The model

The interface is a function that runs once per frame. It draws from top to
bottom (later = above) and gets the user's actions back from the calls that
draw the things. You keep the data; the toolkit keeps hover, focus, scroll
positions and animations, by id.

```rust
use innards_ui::widgets::*;
use innards_ui::*;

struct Synth {
    cutoff: f32,
    muted: bool,
}

impl App for Synth {
    fn frame(&mut self, ui: &mut Ui) {
        let mut r = ui.window();
        ui.p.film(r); // the background: grain and vignette
        let mut head = r.take_top(48.0).inset_xy(16.0, 10.0);
        let mute = head.take_left(28.0);
        if Button::new("M").on(self.muted).tip("Mute", "Silence this track.").show(ui, mute).clicked {
            self.muted = !self.muted;
        }
        Knob::new("Bright")
            .range(ValueRange::log(20.0, 20_000.0))
            .unit(Unit::Hz)
            .default(1000.0)
            .hue(theme::track_hue(0))
            .show(ui, r.centered(48.0, 64.0), &mut self.cutoff);
    }
}

fn main() -> anyhow::Result<()> {
    # if true { return Ok(()) }
    run_window(&mut Synth { cutoff: 800.0, muted: false }, WindowOptions::default())
}
```

`ui.p` is the `Painter`; use it for anything that isn't a widget. All sizes
are logical pixels.

**Nothing is redrawn while nothing happens.** Input causes frames; animations
ask for their own. If something else moves (meters, the playhead), call
`ui.request_redraw()` every frame that it does, or `ui.request_redraw_after(s)`
for later. Other threads can call `ui.waker().wake()`.

## Layout: cut rectangles

There is no layout engine. Cut pieces off a rectangle:

```rust
# use innards_ui::*;
# fn demo(ui: &mut Ui) {
let mut r = ui.window();
let transport = r.take_top(48.0);          // r shrinks
let inspector = r.take_right(280.0).inset(12.0);
let (top, bottom) = r.split_y(0.6, 8.0);   // share, gap
let third = top.col(2, 4, 8.0);            // column 2 of 4
let cell = bottom.grid(8, 2, 6.0, 5);      // cell 5 of 8 × 2
let mut row = transport.flow_x(8.0);       // things of their own width in a row
let play = row.next(32.0);
let stop = row.next_centered(32.0, 28.0);
let rest = row.rest();
# }
```

Also `skip_left/top`, `inset_xy`, `centered`, `at(u, v)`, `row`, `flow_y`,
`union`, `intersect`. Keep to the 4-px grid; heights are `theme::H_SMALL`,
`H_CONTROL`, `H_LARGE`.

## Ids

A widget's id comes from its label (or the `id` it is created with) and the
scopes around it. Two widgets with the same label in the same scope share
their state, which is a bug. So:

- wrap repeated things in `ui.scope(key, |ui| …)`, with a *stable* key: the
  track's id, not its index, or state jumps when tracks are reordered;
- or give the widget `.id(key)`.

```rust
# use innards_ui::*;
# use innards_ui::widgets::*;
# struct Track { id: u64, db: f32 }
# fn demo(ui: &mut Ui, r: Rect, tracks: &mut [Track]) {
let n = tracks.len();
for (i, t) in tracks.iter_mut().enumerate() {
    ui.scope(t.id, |ui| {
        Fader::new("Level").show(ui, r.col(i, n, 8.0), &mut t.db);
    });
}
# }
```

`ui.id(key)` makes an id for your own things, `id.with(key)` one derived from
it. `ui.state::<T>(id)` keeps any `T: Default` with it: view state that isn't
worth a field in your struct and must not be saved.

## Your own controls

`ui.interact(id, rect, sense)` returns a `Response`:

| field | |
|---|---|
| `hovered`, `held`, `pressed`, `released` | |
| `clicked`, `double_clicked`, `secondary_clicked` | |
| `drag_started`, `dragging`, `drag_stopped` | |
| `drag`, `drag_total` | movement this frame / since the press |
| `drag_origin()`, `pointer` | where the press was / the pointer is |
| `focused` | has the keyboard focus |
| `edit` | see below; only set by value widgets |

All positions are in the coordinates in force where you call it: inside
`ui.transform` or a `Canvas`, `drag` is already in world units.

`Sense`: `CLICK`, `DRAG` (starts after 3 px), `DRAG_NOW` (at once), `SCROLL`,
`FOCUS`, `TAB`, `BLOCK`, `HOVER`, joined with `|`. The topmost area under the
pointer wins; higher layers come first, then what was declared later. So
declare the background *before* the things on it. A pressed widget keeps the
pointer until release, wherever it goes.

```rust
# use innards_ui::*;
# struct Clip { id: u64, start: f32, name: String }
# fn demo(ui: &mut Ui, c: &mut Clip, r: Rect, hue: theme::Hue) {
let id = ui.id(c.id);
let resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG);
if resp.hovered || resp.held {
    ui.set_cursor(if resp.dragging { Cursor::Grabbing } else { Cursor::Grab });
}
c.start += resp.drag.x;
let edge = ui.hover_mix(&resp, hue.dim, hue.base); // animated
ui.p.plate(r, theme::R_CONTROL, hue.ink, 1.0, edge);
ui.name(&c.name, r); // for tests and scripts, see `Headless::find`
ui.tooltip(&resp, || Tip::new("Clip").text("Drag to move, double-click to open."));
# }
```

Also there: `ui.scroll_on(id)`, `pinch_on(id)`, `middle_drag(id)`, `mods()`,
`pointer()`, `key_pressed(key)`, `is_key_down`, `consume_key`, `click_count()`,
`ui.disabled(true, |ui| …)`.

## Edits and undo

Value widgets fill `response.edit: Edit { began, changed, ended }`. A drag, a
turn of the wheel or a typing session begins once, changes often and ends
once; a click or typed number does all three in one frame. One gesture = one
undo step. When `began` is reported the value has already changed, so take
the old one before showing the widget:

```rust
# use innards_ui::*;
# use innards_ui::widgets::*;
# struct App { mix: f32, undo: Vec<f32>, before: f32 }
# impl App { fn demo(&mut self, ui: &mut Ui, r: Rect) {
let old = self.mix;
let e = Knob::new("Mix").show(ui, r, &mut self.mix).edit;
if e.began { self.before = old; }
if e.changed { /* tell the engine */ }
if e.ended { self.undo.push(self.before); }
# } }
```

## Widgets

All are builders ending in `show(ui, rect, …)`. All value controls: drag,
Shift = fine, wheel, arrow keys when focused, double-click = `default`,
hover and type a number to enter it (`1.5k`, `-6`, `250ms`).

```rust
# use innards_ui::*;
# use innards_ui::widgets::*;
# #[derive(Default)] struct S { v: f32, lo: f32, hi: f32, x: f32, y: f32, on: bool, n: usize, hue: f32, text: String }
# fn demo(ui: &mut Ui, r: Rect, s: &mut S) {
let h = theme::track_hue(3);
// Buttons
Button::new("Add track").with_icon(Icon::Plus).primary().show(ui, r).clicked;
Button::icon(Icon::Play).tip_key("Play", "From the playhead.", "space").show(ui, r);
Button::icon(Icon::Loop).on(s.on).hue(h).show(ui, r);
Segmented::new("voices").show(ui, r, &mut s.n, &["Mono", "Poly"]);
Segmented::new("tool").show(ui, r, &mut s.n, &[
    Label::Icon(Icon::Pointer, "Select"),
    Label::Icon(Icon::Pencil, "Draw"),
]);
Switch::new("Limiter").show(ui, r, &mut s.on);
Tabs::new("side").show(ui, r, &mut s.n, &["Library", "Project"]);
let chip = Chip::new("warm").selected(true).removable().show(ui, r); // chip.removed

// Values. ValueRange: linear, log, power, stepped, FADER, UNIT, BIPOLAR
Knob::new("Pan").range(ValueRange::BIPOLAR).unit(Unit::Pan).hue(h).show(ui, r, &mut s.v);
Knob::new("Cutoff").modulated(0.7).mod_range(0.2, 0.9).show(ui, r, &mut s.v); // ghost arc
Slider::new("Width").show(ui, r, &mut s.v);
RangeSlider::new("Velocity").show(ui, r, &mut s.lo, &mut s.hi);
Fader::new("Level").hue(h).show(ui, r, &mut s.v);               // decibels
XyPad::new("Air", "Body").show(ui, r, &mut s.x, &mut s.y);
NumberField::new("Tempo").range(ValueRange::linear(20.0, 300.0)).unit(Unit::Bpm).show(ui, r, &mut s.v);
HuePicker::new("colour").show(ui, r, &mut s.hue);

// Text
let f = TextField::new("name").placeholder("Track name").show(ui, r, &mut s.text);
if f.finished() { /* Enter, or clicked elsewhere: rename */ }
TextField::search("find").show(ui, r, &mut s.text);
TextArea::new("notes").show(ui, r, &mut s.text); // several lines

// Showing
Meter::new("out").graded().show(ui, r, &[Level { peak: 0.5, rms: 0.2 }; 2]);
progress(ui, r, Some(0.4), h);                                   // None: unknown
if empty_state(ui, r, Icon::Waveform, "This track is silent.", "Add an instrument") { }
section(&mut ui.p, r, "Oscillators");                            // engraved title
panel(&mut ui.p, r);                                             // a plate
# }
```

Shapes, steps, keys:

```rust
# use innards_ui::*;
# use innards_ui::widgets::*;
# fn demo(ui: &mut Ui, r: Rect, points: &mut Vec<CurvePoint>, env: &mut Adsr, steps: &mut [f32]) {
let h = theme::track_hue(0);
// Click adds a point, double-click removes it, dragging a line bends it.
CurveEditor::new("lfo").hue(h).grid(4, 4).playhead(Some(0.3)).show(ui, r, points);
let y = curve_value(points, 0.5); // the same curve for the engine
AdsrEditor::new("amp").hue(h).level(Some(0.4)).show(ui, r, env);
StepBars::new("gate").hue(h).bipolar().current(Some(3)).show(ui, r, steps);
let keys = Piano::new("keys").hue(h).held(&[(60, 0.8)]).range(48, 72).show(ui, r);
for k in keys.played {
    match k {
        KeyPlay::On(note, velocity) => { let _ = (note, velocity); }
        KeyPlay::Off(note) => { let _ = note; }
    }
}
# }
```

Lists, trees, scrolling, splitters:

```rust
# use innards_ui::*;
# use innards_ui::widgets::*;
# struct Sample(usize);
# fn demo(ui: &mut Ui, mut r: Rect, names: &[String], width: &mut f32, chosen: &mut usize) {
let side = r.take_left(*width);
splitter(ui, "side", r.take_left(8.0), width, 160.0..=400.0, false);
// Only the visible rows are drawn.
list(ui, ScrollArea::new("samples"), side, names.len(), 26.0, |ui, i, row| {
    let resp = ListRow::new(&names[i]).id(i).icon(Icon::Waveform).selected(i == *chosen).show(ui, row).response;
    if resp.clicked { *chosen = i; }
    if resp.drag_started {
        ui.start_drag(Sample(i), &names[i], theme::NEUTRAL); // any type
    }
});
let d = ui.drop_target::<Sample>("stage", r); // elsewhere, in any view
if d.over.is_some() { ui.p.stroke(r, theme::R_PLATE, 1.0, theme::DYE); }
if let Some(sample) = d.dropped { let _ = (sample.0, d.pointer); }

// Free content: draw at `c`, return its size.
ScrollArea::new("notes").show(ui, r, |ui, c| {
    let h = ui.p.paragraph(c, Align::Left, "…", &theme::body());
    vec2(c.w, h)
});
# }
```

Trees are lists of rows with `.depth(n).expanded(bool)`; react to `toggled`.
For files from outside use `ui.files_dropped_on(rect)` and `files_hovering()`.

## Menus, popovers, dialogs, tooltips, toasts

```rust
# use innards_ui::*;
# use innards_ui::widgets::*;
# fn demo(ui: &mut Ui, r: Rect, ask: &mut bool, chosen: &mut usize) {
Dropdown::new("Material").show(ui, r, chosen, &["Glass", "Iron"]);

let b = Button::new("Add").menu_arrow().show(ui, r);
if b.clicked { ui.toggle_popup(b.id, r); }
ui.menu(b.id, |m| {
    if m.item_with(Icon::Synth, "Instrument", "cmd+t") { }
    m.separator();
    m.submenu("Effect", |m| {
        if m.item("Delay") { }
    });
    m.row(MenuRow { text: "Freeze", disabled: true, ..Default::default() });
});
let id = ui.id("clip");
let clip = ui.interact(id, r, Sense::CLICK);
ui.context_menu(&clip, |m| {           // right-click
    if m.item("Split") { }
});

let info = Button::icon(Icon::Info).show(ui, r);
if info.clicked { ui.toggle_popup(info.id, r); }
ui.popover(info.id, vec2(220.0, 120.0), Placement::Right, |ui, inner| {
    ui.p.text_in(inner, Align::Left, "Anything", &theme::body());
});

// Rarely: prefer to do things at once, with undo.
ui.modal("Export", vec2(420.0, 260.0), ask, |ui, inner| { let _ = (ui, inner); });
ui.toast(Toast::new("Exported").kind(ToastKind::Ok).action("Undo", "Edit", "Undo"));
# }
```

Call `ui.menu`, `popover` and `modal` every frame, not only while open: they
return at once if closed. A press outside or Esc closes the topmost.

Every control needs a tooltip: `.tip(…)`, or `ui.tooltip(&resp, || Tip::new(…))`.

## Commands, shortcuts, palette

Declare what can be done where it is handled, every frame. It works by
shortcut, shows up in the palette, and returns true when it's to be done.

```rust
# use innards_ui::*;
# use innards_ui::widgets::*;
# fn demo(ui: &mut Ui, playing: &mut bool, clip_selected: bool) {
if ui.command(Command::new("Play").category("Transport").shortcut("space").icon(Icon::Play)) {
    *playing = !*playing;
}
if ui.command(Command::new("Split clip").category("Clip").shortcut("cmd+e").enabled(clip_selected)) { }
if ui.command(Command::new("Palette").shortcut("cmd+k").hidden()) { Palette::open(ui); }
// At the end of the frame. `extra` adds things of your own: presets, files…
let extra = [PaletteItem { name: "Warm pad".into(), category: "Preset".into(), icon: None, also: String::new() }];
if let Some(i) = Palette::show(ui, &extra) { let _ = &extra[i]; }
# }
```

Shortcuts are written `cmd+shift+z`, `alt+left`, `f5`, `space`. While text is
being typed, plain keys go to the text and only those with cmd or ctrl work.
`.repeats()` for those that should repeat while held.

## Canvas and timelines

`Canvas` is a plane to pan and zoom (scroll, pinch, cmd-scroll, middle drag),
for patches and schematics. Inside, everything is in world units:

```rust
# use innards_ui::*;
# use innards_ui::widgets::*;
# struct Patch { canvas: Canvas, node: Rect }
# fn demo(ui: &mut Ui, r: Rect, s: &mut Patch) {
s.canvas.fit_once(r, s.node, 80.0);
let node = &mut s.node;
let bg = s.canvas.show(ui, "patch", r, |ui, _bg| {
    let id = ui.id("node");
    let n = ui.interact(id, *node, Sense::CLICK | Sense::DRAG);
    *node = node.translate(n.drag);
    ui.p.plate(*node, theme::R_PLATE, theme::PLATE, 1.0, theme::EDGE);
});
if bg.dragging { /* rubber band from bg.drag_origin() to bg.pointer */ }
# }
```

`Axis` maps one unit (beats, semitones, seconds) to pixels, with zoom and
limits. Share one `Axis` between ruler, tracks and piano roll:

```rust
# use innards_ui::*;
# use innards_ui::widgets::*;
# fn demo(ui: &mut Ui, r: Rect, beats: &mut Axis, notes: &Axis) {
let id = ui.id("timeline");
let bg = ui.interact(id, r, Sense::CLICK | Sense::DRAG | Sense::SCROLL);
beats.zoom_at(bg.pointer.x - r.x, ui.pinch_on(id));
beats.scroll(-ui.scroll_on(id).x);
beats.limit(r.w, 0.0, 256.0);
let step = beats.grid(&[0.25, 1.0, 4.0, 16.0], 24.0); // lines at least 24 px apart
let mut b = (beats.start / step).ceil() * step;
while beats.px(b) < r.w {
    ui.p.vline(r.x + beats.px(b), r.y, r.bottom(), 1.0, theme::EDGE);
    b += step;
}
playhead(&mut ui.p, r, r.x + beats.px(17.5), 40.0);
Piano::new("roll").show_vertical(ui, r, notes); // the same rows as your lanes
# }
```

## Diving

Every thing opens by zooming into it. `Diver` runs the transition; keep it
next to the path of open levels. **Use the same `ui.scope` for a view inside
the dive and when it is shown alone**, or its scrolling and animations start
afresh. During a dive neither view reacts.

```rust
# use innards_ui::*;
# use innards_ui::widgets::*;
# struct Studio { path: Vec<&'static str>, diver: Diver }
# impl Studio {
fn view(ui: &mut Ui, level: &str, stage: Rect) {
    ui.scope(level.to_owned(), |ui| ui.p.plate(stage, 0.0, theme::FILM, 1.0, theme::EDGE));
}
fn stage(&mut self, ui: &mut Ui, stage: Rect) {
    // In:  self.path.push("filter"); self.diver.dive(rect_of_the_item);
    // Out: self.diver.surface();     (Esc)
    let n = self.path.len();
    match self.diver.update(ui, stage) {
        Some(d) => d.show(ui,
            |ui| Self::view(ui, self.path[n - 2], stage),
            |ui| Self::view(ui, self.path[n - 1], stage)),
        None => Self::view(ui, self.path[n - 1], stage),
    }
    if self.diver.surfaced() { self.path.pop(); }
}
# }
```

`depth_rail` shows the levels at the left edge (`RAIL_W` wide), `breadcrumbs`
as text; both return the clicked level; go there with `diver.jump(depth)` or
by surfacing. `beneath(ui, r, 0.4, |ui| …)` draws a device's wiring faintly
under its faceplate.

## Painting

```rust
# use innards_ui::*;
# use innards_ui::widgets::*;
# fn demo(ui: &mut Ui, r: Rect, columns: &[[f32; 2]], samples: &[f32], levels_db: &[f32]) {
let h = theme::track_hue(2);
let p = &mut ui.p;
p.fill(r, theme::R_CONTROL, theme::PLATE);              // Color or Paint::vertical(a, b)…
p.plate(r, theme::R_PLATE, theme::PLATE, p.hair(), theme::EDGE);
p.line(r.min(), r.max(), Stroke::new(1.5, h.base).dashed(4.0, 3.0));
p.arc(r.center(), 20.0, 0.0, 3.1, Stroke::new(2.0, h.dim).to(h.bright));
p.polyline(&[r.min(), r.center(), r.max()], Stroke::new(1.5, h.base));
p.icon(Icon::Synth, r.center(), 16.0, theme::BONE);
p.text_in(r, Align::Left, "Name", &theme::strong());     // clipped with …
p.text_in(r, Align::Right, "440.0", &theme::number().color(theme::BONE_DIM));
p.paragraph(r, Align::Left, "Longer text wraps.", &theme::body());

// Signal is light: draw it glowing. 0.5 is calm, 1 bright.
p.with_glow(0.6, |p| p.wave(r, columns, h.base.alpha(0.8), h.bright)); // [min, max] per column
scope(p, r, samples, h);
let view = SpectrumView::default();
view.grid(p, r);
spectrum(p, r, levels_db, 24_000.0, &view, h);

// Cables show what runs through them.
Cable::new(r.min(), r.max(), h).kind(CableKind::Poly).signal(samples).draw(p);
jack(p, r.min(), 5.0, h, true, 0.8);

p.with_clip(r, theme::R_PLATE, |p| p.with_opacity(0.5, |p| p.circle(r.center(), 90.0, h.dim)));
p.with_transform(Transform::scale_at(2.0, r.center()), |p| p.ring(r.center(), 9.0, 1.0, h.base));
# }
```

If widgets are drawn inside, use the `Ui` versions, which hit-test the same
way: `ui.clip`, `ui.transform`, `ui.opacity`, `ui.overlay(layer::FLOATING, …)`.

- `p.hair()` is one device pixel, for the finest lines.
- `Cable::distance(point)` is for hit-testing, `point(t)` for things on it.
- Dark text on a glowing area gets washed out by the glow: use
  `p.lit_fill(r, radius, paint, glow)`, of which only the rim shines.
- Pictures that change (spectrograms): `create_texture(w, h,
  TextureKind::Value)` once, `update_texture(id, [x, y], [w, h], bytes)`, then
  `heatmap(id, r, uv, radius, [dark, hue, bright])`.
- `frosted` blurs what is below: popups have it; don't use it for many things.

### Colour and type

`theme::hue(turns)` and `track_hue(i)` give `Hue { base, dim, bright, ink }`:
`base` for signal, `dim` for unlit parts, `bright` for the core, `ink` for dark
fills under it and text on it. Rules that keep it from looking like any other
dark app: never two hues on one element; structure is bone and hairlines,
only signal has colour; `DYE` only for selection, record and focus; no
shadows, no gradients on controls; no text under 10 px on screen.

Styles: `body`, `strong`, `small`, `title`, `large`, `huge`, `number` (DIN),
`engraved` (DIN capitals), `mono`; change with `.size() .color() .alpha()`.

### Animation

`ui.animate(id, target)` springs towards the target in about 120 ms;
`animate_bool` for 0..1; `animate_with(id, initial, target, speed)`. They ask
for frames until settled.

## The window

With the default options the content reaches under the transparent title bar.
Keep `ui.titlebar_buttons()` free, and call `ui.window_drag_area(rect)` for
the empty part of your top bar *before* its controls. `ui.set_title`,
`ui.quit()`, `App::close_requested`.

## Seeing and testing without a window

`Headless` runs the same code as the window with scripted input and its own
clock, so animations are the same in each run. Actions are queued; `frame`
plays them all, drawing as many frames as they need.

```rust
use innards_ui::widgets::*;
use innards_ui::*;

let mut added = 0;
let mut app = View(|ui: &mut Ui| {
    if Button::new("Add track").show(ui, rect(20.0, 20.0, 100.0, 28.0)).clicked {
        added += 1;
    }
});
let mut h = Headless::new(1440, 900, 2.0)?;
h.frame(&mut app);                 // first, so that there is something to hit
h.click_on("Add track");           // by name; or click((x, y))
h.move_to((40.0, 30.0)).wait(800); // tooltips need time
h.frame(&mut app);
assert!(h.settle(&mut app, 2000)); // nothing keeps redrawing
# if false {
h.screenshot(std::path::Path::new("shot.png"))?; // the GPU is only used here
# }
drop(app);
assert_eq!(added, 1);
# Ok::<(), anyhow::Error>(())
```

More: `drag(from, to)`, `drag_hold` (without release), `right_click`,
`double_click`, `key("cmd+z")`, `mods`, `type_text`, `scroll`, `pinch`,
`find(name)`, `pixels()`. **Look at your PNGs, at 1x too.**

## Limits

- Text is edited per `char`.
- `with_opacity` fades each shape, not the group: overlaps show.
- Of nested clips only the innermost keeps its round corners.
- The pointer stops at the screen edge while turning knobs.
