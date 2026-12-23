//! The editor application: window, input routing, layout.

pub mod editor;
pub mod panel;
pub mod theme;

use std::collections::{BTreeSet, HashMap};
use std::iter::Peekable;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result, anyhow};
use innards_engine::library::{Library, Variant, demo_instrument};
use innards_engine::{
    CompileInfo, CompileOptions, Event, Host, NodeKind, Patch, ParamInfo, ParamRegistry, file,
};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::audio::{self, Audio};
use crate::demo::{self, Scheduled};
use crate::gfx::{Painter, Rect, WindowGfx, render_offscreen, with_alpha};
use editor::{Editor, Key};
use panel::{Keyboard, Panel, Stats};
use theme as t;

const TOP: f32 = 38.0;
const PANEL_W: f32 = 300.0;
const KEYS_H: f32 = 84.0;

struct Layout {
    top: Rect,
    graph: Rect,
    panel: Rect,
    keys: Rect,
}

fn layout(w: f32, h: f32) -> Layout {
    Layout {
        top: Rect::new(0.0, 0.0, w, TOP),
        graph: Rect::new(0.0, TOP, w - PANEL_W, h - TOP - KEYS_H),
        panel: Rect::new(w - PANEL_W, TOP, PANEL_W, h - TOP - KEYS_H),
        keys: Rect::new(0.0, h - KEYS_H, w, KEYS_H),
    }
}

struct Status {
    text: String,
    error: bool,
    at: Instant,
}

type DemoIter = Peekable<Box<dyn Iterator<Item = Scheduled>>>;

pub struct Ui {
    editor: Editor,
    panel: Panel,
    keyboard: Keyboard,
    host: Option<Host>,
    audio: Option<Audio>,
    offline_info: CompileInfo,
    file: PathBuf,
    status: Status,
    held: BTreeSet<u8>,
    key_notes: HashMap<KeyCode, u8>,
    kb_octave: u8,
    demo: Option<(Instant, DemoIter)>,
    cursor: [f32; 2],
    mods: ModifiersState,
    crumbs: Vec<Rect>,
    size: [f32; 2],
}

fn load_or_demo(path: &Path) -> Result<(Arc<Patch>, String)> {
    if path.exists() {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?;
        let patch = file::load(&text).map_err(|e| anyhow!("{}: {e}", path.display()))?;
        Ok((patch, format!("loaded {}", path.display())))
    } else {
        let lib = Library::new();
        Ok((
            demo_instrument(&lib, Variant::Classic),
            format!("new patch — ⌘S saves to {}", path.display()),
        ))
    }
}

impl Ui {
    fn new(path: PathBuf, with_audio: bool) -> Result<Self> {
        let (patch, msg) = load_or_demo(&path)?;
        let (host, audio, offline_info) = if with_audio {
            let (h, a) = audio::start(&patch, true)?;
            (Some(h), Some(a), CompileInfo::default())
        } else {
            let (_, info) = innards_engine::compile_with_info(
                &patch,
                &CompileOptions {
                    sample_rate: 48_000.0,
                    voices: audio::VOICES,
                },
                &mut ParamRegistry::default(),
            )
            .map_err(|e| anyhow!(e))?;
            (None, None, info)
        };
        let mut msg = msg;
        if let Some(a) = &audio {
            msg = format!("{msg} · audio: {} @ {} Hz", a.device, a.sample_rate);
            if let Some(m) = &a.midi_port {
                msg = format!("{msg} · MIDI: {m}");
            }
        }
        Ok(Self {
            editor: Editor::new(patch),
            panel: Panel::default(),
            keyboard: Keyboard::default(),
            host,
            audio,
            offline_info,
            file: path,
            status: Status {
                text: msg,
                error: false,
                at: Instant::now(),
            },
            held: BTreeSet::new(),
            key_notes: HashMap::new(),
            kb_octave: 60,
            demo: None,
            cursor: [0.0; 2],
            mods: ModifiersState::empty(),
            crumbs: Vec::new(),
            size: [1.0, 1.0],
        })
    }

    fn info(&self) -> &CompileInfo {
        self.host.as_ref().map_or(&self.offline_info, |h| h.info())
    }

    fn set_status(&mut self, text: String, error: bool) {
        self.status = Status {
            text,
            error,
            at: Instant::now(),
        };
    }

    fn send(&self, ev: Event) {
        if let Some(h) = &self.host {
            h.send(ev);
        }
    }

    fn note_on(&mut self, n: u8, vel: f32) {
        self.held.insert(n);
        self.send(Event::NoteOn {
            note: n,
            velocity: vel,
        });
    }

    fn note_off(&mut self, n: u8) {
        self.held.remove(&n);
        self.send(Event::NoteOff { note: n });
    }

    fn param_value(&self, p: &ParamInfo) -> f32 {
        self.host
            .as_ref()
            .and_then(|h| h.param(&p.name))
            .unwrap_or(p.default)
    }

    fn set_param(&mut self, name: &str, v: f32) {
        if let Some(h) = &self.host {
            h.set_param(name, v);
        }
    }

    fn toggle_demo(&mut self) {
        if self.demo.take().is_some() {
            self.send(Event::AllNotesOff);
            self.held.clear();
            self.set_status("demo stopped".into(), false);
        } else {
            let it: Box<dyn Iterator<Item = Scheduled>> = Box::new(demo::looped());
            self.demo = Some((Instant::now(), it.peekable()));
            self.set_status("demo arpeggio playing — space to stop".into(), false);
        }
    }

    fn save(&mut self) {
        let text = file::save(&self.editor.root);
        match std::fs::write(&self.file, text) {
            Ok(()) => self.set_status(format!("saved {}", self.file.display()), false),
            Err(e) => self.set_status(format!("save failed: {e}"), true),
        }
    }

    /// Per-frame work: demo sequencer, recompiling after edits.
    fn tick(&mut self) {
        if let Some((start, it)) = &mut self.demo {
            let now = start.elapsed().as_secs_f64();
            let mut due = Vec::new();
            while let Some(s) = it.next_if(|s| s.time <= now) {
                due.push(s.event);
            }
            for ev in due {
                match ev {
                    Event::NoteOn { note, velocity } => self.note_on(note, velocity),
                    Event::NoteOff { note } => self.note_off(note),
                    e => self.send(e),
                }
            }
        }
        if self.editor.take_dirty() {
            let t0 = Instant::now();
            let result = match &mut self.host {
                Some(h) => h.load(&self.editor.root).map(|carried| (h.info().clone(), carried)),
                None => innards_engine::compile_with_info(
                    &self.editor.root,
                    &CompileOptions {
                        sample_rate: 48_000.0,
                        voices: audio::VOICES,
                    },
                    &mut ParamRegistry::default(),
                )
                .map(|(_, info)| (info, 0)),
            };
            match result {
                Ok((info, carried)) => {
                    let ms = t0.elapsed().as_secs_f64() * 1e3;
                    self.set_status(
                        format!(
                            "recompiled in {ms:.1} ms · {} instructions · {carried} state values kept",
                            info.instructions
                        ),
                        false,
                    );
                    if self.host.is_none() {
                        self.offline_info = info;
                    }
                }
                Err(e) => self.set_status(format!("{e} — still playing the last good version"), true),
            }
        }
        if let Some(h) = &self.host {
            h.collect_garbage();
        }
    }

    fn draw(&mut self, p: &mut Painter, w: f32, h: f32) {
        self.size = [w, h];
        let l = layout(w, h);
        p.rect(l.graph, t::BG, 0.0);
        let info = self.info().clone();
        self.editor.draw(p, l.graph, &info);

        // hover hint
        if l.graph.contains(self.cursor)
            && let Some(hint) = self.editor.status_hint()
        {
            p.text(l.graph.x + 14.0, l.graph.bottom() - 22.0, 11.0, t::DIM, &hint);
        }

        // top bar
        p.rect(l.top, t::CHROME, 0.0);
        p.rect(Rect::new(0.0, TOP - 1.0, w, 1.0), t::CHROME_EDGE, 0.0);
        let mut x = 12.0;
        self.crumbs.clear();
        let crumbs = self.editor.breadcrumbs();
        for (i, c) in crumbs.iter().enumerate() {
            let last = i + 1 == crumbs.len();
            let tw = p.text_width(c, 13.0);
            let r = Rect::new(x - 6.0, 7.0, tw + 12.0, 24.0);
            if r.contains(self.cursor) && !last {
                p.rect(r, with_alpha(t::ACCENT, 0.15), 5.0);
            }
            p.text(x, 12.0, 13.0, if last { t::TEXT } else { t::DIM }, c);
            self.crumbs.push(r);
            x += tw + 10.0;
            if !last {
                p.text(x, 12.0, 13.0, t::FAINT, "›");
                x += 16.0;
            }
        }
        let fade = 1.0 - (self.status.at.elapsed().as_secs_f32() - 8.0).clamp(0.0, 1.0) * 0.5;
        let col = if self.status.error { t::ERROR } else { t::DIM };
        let sw = p.text_width(&self.status.text, 11.5);
        let room = w - x - 40.0;
        let sx = (w - 16.0 - sw.min(room)).max(x + 24.0);
        p.text_fit(sx, 13.0, 11.5, with_alpha(col, fade), &self.status.text, room);

        let stats = {
            let info = self.info();
            Stats {
                instructions: info.instructions,
                stateful: info.stateful,
                primitives: info.primitives,
                folded: info.folded,
                dsp_load: self.audio.as_ref().map_or(0.0, |a| a.dsp_load()),
                voices: audio::VOICES,
                sample_rate: self
                    .host
                    .as_ref()
                    .map_or(48_000.0, |h| h.sample_rate()),
            }
        };
        let values: HashMap<String, f32> = info
            .params
            .iter()
            .map(|p| (p.name.clone(), self.param_value(p)))
            .collect();
        let value = |p: &ParamInfo| values.get(&p.name).copied().unwrap_or(p.default);
        self.panel.draw(p, l.panel, &info.params, &value, &stats);
        self.keyboard.draw(p, l.keys, &self.held, self.kb_octave);
        self.editor.draw_overlay(p);
    }

    // ---- input ---------------------------------------------------------

    fn mouse_down(&mut self, right: bool) {
        let pos = self.cursor;
        let l = layout(self.size[0], self.size[1]);
        if l.top.contains(pos) {
            if let Some(i) = self.crumbs.iter().position(|r| r.contains(pos)) {
                self.editor.go_to_depth(i);
            }
            return;
        }
        if l.panel.contains(pos) && !right {
            let info = self.info().clone();
            let values: HashMap<String, f32> = info
                .params
                .iter()
                .map(|p| (p.name.clone(), self.param_value(p)))
                .collect();
            let value = |p: &ParamInfo| values.get(&p.name).copied().unwrap_or(p.default);
            if let Some((name, v)) = self.panel.mouse_down(pos, &info.params, &value) {
                self.set_param(&name, v);
            }
            return;
        }
        if l.keys.contains(pos) && !right {
            if let Some(n) = self.keyboard.mouse_down(pos) {
                let rel = ((pos[1] - l.keys.y) / l.keys.h).clamp(0.2, 1.0);
                self.note_on(n, rel);
            }
            return;
        }
        self.editor.mouse_down(pos, right);
    }

    fn mouse_up(&mut self) {
        self.panel.mouse_up();
        if let Some(n) = self.keyboard.mouse_up() {
            self.note_off(n);
        }
        self.editor.mouse_up(self.cursor);
    }

    fn mouse_move(&mut self, pos: [f32; 2]) {
        self.cursor = pos;
        if self.panel.dragging() {
            let params = self.info().params.clone();
            if let Some((name, v)) = self.panel.mouse_move(pos, self.mods.shift_key(), &params) {
                self.set_param(&name, v);
            }
            return;
        }
        self.editor.mouse_move(pos);
    }

    fn key(&mut self, code: KeyCode, pressed: bool, repeat: bool) {
        let cmd = self.mods.super_key() || self.mods.control_key();
        if !pressed {
            if let Some(n) = self.key_notes.remove(&code) {
                self.note_off(n);
            }
            return;
        }
        if cmd {
            match code {
                KeyCode::KeyZ if self.mods.shift_key() => self.editor.key(Key::Redo),
                KeyCode::KeyZ => self.editor.key(Key::Undo),
                KeyCode::KeyS => self.save(),
                KeyCode::Digit0 => self.editor.key(Key::Fit),
                _ => {}
            }
            return;
        }
        if repeat {
            return;
        }
        const NOTE_KEYS: [KeyCode; 17] = [
            KeyCode::KeyA,
            KeyCode::KeyW,
            KeyCode::KeyS,
            KeyCode::KeyE,
            KeyCode::KeyD,
            KeyCode::KeyF,
            KeyCode::KeyT,
            KeyCode::KeyG,
            KeyCode::KeyY,
            KeyCode::KeyH,
            KeyCode::KeyU,
            KeyCode::KeyJ,
            KeyCode::KeyK,
            KeyCode::KeyO,
            KeyCode::KeyL,
            KeyCode::KeyP,
            KeyCode::Semicolon,
        ];
        if let Some(i) = NOTE_KEYS.iter().position(|k| *k == code) {
            let n = self.kb_octave + i as u8;
            self.key_notes.insert(code, n);
            self.note_on(n, 0.8);
            return;
        }
        match code {
            KeyCode::KeyZ => self.kb_octave = self.kb_octave.saturating_sub(12).max(24),
            KeyCode::KeyX => self.kb_octave = (self.kb_octave + 12).min(96),
            KeyCode::Space => self.toggle_demo(),
            KeyCode::Escape => self.editor.key(Key::Escape),
            KeyCode::Backspace | KeyCode::Delete => self.editor.key(Key::Delete),
            KeyCode::Enter => self.editor.key(Key::Enter),
            KeyCode::Tab => self.editor.key(Key::Tab),
            KeyCode::Digit0 => self.editor.key(Key::Fit),
            _ => {}
        }
    }
}

struct App {
    ui: Ui,
    window: Option<Arc<Window>>,
    gfx: Option<WindowGfx>,
    painter: Option<Painter>,
    error: Option<anyhow::Error>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("innards")
            .with_inner_size(winit::dpi::LogicalSize::new(1440.0, 900.0));
        let result = (|| -> Result<_> {
            let w = Arc::new(el.create_window(attrs)?);
            let gfx = WindowGfx::new(w.clone())?;
            let painter = Painter::new(w.scale_factor() as f32)?;
            Ok((w, gfx, painter))
        })();
        match result {
            Ok((w, g, p)) => {
                self.window = Some(w);
                self.gfx = Some(g);
                self.painter = Some(p);
            }
            Err(e) => {
                self.error = Some(e);
                el.exit();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        let (Some(window), Some(gfx), Some(painter)) =
            (&self.window, &mut self.gfx, &mut self.painter)
        else {
            return;
        };
        let scale = painter.scale;
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => gfx.resize(s.width, s.height),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                painter.scale = scale_factor as f32
            }
            WindowEvent::ModifiersChanged(m) => self.ui.mods = m.state(),
            WindowEvent::CursorMoved { position, .. } => self
                .ui
                .mouse_move([position.x as f32 / scale, position.y as f32 / scale]),
            WindowEvent::MouseInput { state, button, .. } => {
                let right = button == MouseButton::Right;
                if !matches!(button, MouseButton::Left | MouseButton::Right) {
                    return;
                }
                match state {
                    ElementState::Pressed => self.ui.mouse_down(right),
                    ElementState::Released => self.ui.mouse_up(),
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy, wheel) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y, true),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32 / scale, p.y as f32 / scale, false),
                };
                let m = self.ui.mods;
                let cursor = self.ui.cursor;
                self.ui.editor.scroll(
                    cursor,
                    dx,
                    dy,
                    wheel,
                    m.super_key() || m.control_key(),
                    m.alt_key(),
                );
            }
            WindowEvent::PinchGesture { delta, .. } => {
                let c = self.ui.cursor;
                self.ui.editor.zoom_at(c, (delta as f32).exp());
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.ui
                        .key(code, event.state == ElementState::Pressed, event.repeat);
                }
            }
            WindowEvent::RedrawRequested => {
                self.ui.tick();
                let size = window.inner_size();
                let (w, h) = (size.width as f32 / scale, size.height as f32 / scale);
                self.ui.draw(painter, w, h);
                gfx.present(painter, t::BG);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}

pub fn run(path: PathBuf) -> Result<()> {
    let ui = Ui::new(path, true)?;
    let event_loop = EventLoop::new()?;
    let mut app = App {
        ui,
        window: None,
        gfx: None,
        painter: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    if let Some(e) = app.error {
        return Err(e);
    }
    Ok(())
}

/// Render the editor headlessly to a PNG — for docs and for checking the UI
/// without a window. `open` is a `/`-separated path of device labels.
pub fn snapshot(
    patch_path: PathBuf,
    out: &Path,
    open: Option<&str>,
    size: (u32, u32),
    scale: f32,
) -> Result<()> {
    let mut ui = Ui::new(patch_path, false)?;
    for label in open.unwrap_or("").split('/').filter(|s| !s.is_empty()) {
        let level = ui.editor.level();
        let node = level
            .nodes
            .iter()
            .find(|n| n.label == label && matches!(n.kind, NodeKind::Sub(_)))
            .with_context(|| format!("no device `{label}` here"))?;
        let id = node.id;
        ui.editor.path.push(id);
    }
    let mut painter = Painter::new(scale)?;
    let (w, h) = (size.0 as f32 / scale, size.1 as f32 / scale);
    ui.cursor = [-100.0, -100.0];
    // two passes: the first fits the view to the graph area
    ui.draw(&mut painter, w, h);
    let mut painter = Painter::new(scale)?;
    ui.draw(&mut painter, w, h);
    let pixels = render_offscreen(&mut painter, size.0, size.1, t::BG)?;
    let f = std::io::BufWriter::new(std::fs::File::create(out)?);
    let mut enc = png::Encoder::new(f, size.0, size.1);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&pixels)?;
    Ok(())
}
