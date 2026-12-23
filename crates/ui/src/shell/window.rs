//! The real window (winit + wgpu surface).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseButton as WinitButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{CursorIcon, Theme, Window, WindowId};

use crate::geom::{Rect, Vec2, vec2};
use crate::gfx::Renderer;
use crate::gfx::renderer::open_device;
use crate::shell::{App, Driver};
use crate::ui::{Cursor, Event, Key, KeyEvent, Mods, MouseButton, SystemClipboard, Waker};

/// How the window looks at first.
#[derive(Clone, Debug)]
pub struct WindowOptions {
    pub title: String,
    pub size: (f32, f32),
    pub min_size: (f32, f32),
    /// On macOS, draw under a transparent title bar; see
    /// [`crate::Ui::titlebar_buttons`] and [`crate::Ui::window_drag_area`].
    pub full_size_content: bool,
    /// User preference, multiplies all text sizes.
    pub text_scale: f32,
}

impl Default for WindowOptions {
    fn default() -> Self {
        Self {
            title: "innards".into(),
            size: (1440.0, 900.0),
            min_size: (960.0, 600.0),
            full_size_content: true,
            text_scale: 1.0,
        }
    }
}

/// How long to wait for the pointer position after a file drop.
const DROP_PATIENCE: Duration = Duration::from_millis(120);

/// Before the next try to draw when the system refused.
const BREATH: Duration = Duration::from_millis(50);

struct Surface {
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
}

impl Surface {
    fn new(window: Arc<Window>) -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone())?;
        let (adapter, device, queue) = open_device(&instance, Some(&surface))?;
        let caps = surface.get_capabilities(&adapter);
        // Colours are already encoded: the target must not encode again.
        let plain = caps.formats.iter().copied().find(|f| !f.is_srgb());
        let format = plain.unwrap_or(caps.formats[0]);
        // Tag the content as sRGB where possible, so that wide displays
        // don't oversaturate it.
        let srgb = wgpu::SurfaceColorSpaces::SRGB;
        let color_space = if caps.color_spaces(format).contains(srgb) {
            wgpu::SurfaceColorSpace::Srgb
        } else {
            wgpu::SurfaceColorSpace::Auto
        };
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space,
        };
        surface.configure(&device, &config);
        Ok(Self {
            instance,
            surface,
            config,
            renderer: Renderer::new(device, queue, format),
        })
    }

    fn resize(&mut self, w: u32, h: u32) {
        (self.config.width, self.config.height) = (w.max(1), h.max(1));
        self.surface.configure(&self.renderer.device, &self.config);
    }

    /// Returns false if there was nothing to draw on; try again then.
    fn present(&mut self, driver: &mut Driver, window: &Arc<Window>) -> bool {
        use wgpu::CurrentSurfaceTexture as T;
        let frame = match self.surface.get_current_texture() {
            T::Success(f) | T::Suboptimal(f) => f,
            T::Outdated => {
                self.surface.configure(&self.renderer.device, &self.config);
                return false;
            }
            // Setting it up again is not enough then.
            T::Lost => {
                if let Ok(s) = self.instance.create_surface(window.clone()) {
                    self.surface = s;
                    self.surface.configure(&self.renderer.device, &self.config);
                }
                return false;
            }
            // Hidden: drawing resumes with the next event.
            T::Occluded => return true,
            _ => return false,
        };
        let view = frame.texture.create_view(&Default::default());
        let size = (self.config.width, self.config.height);
        self.renderer.render(&mut driver.ui.p, &view, size);
        window.pre_present_notify();
        self.renderer.queue.present(frame);
        true
    }
}

struct Shell<'a> {
    app: &'a mut dyn App,
    options: WindowOptions,
    driver: Driver,
    window: Option<Arc<Window>>,
    surface: Option<Surface>,
    start: Instant,
    mods: ModifiersState,
    wake_at: Option<Instant>,
    ime_on: bool,
    title: String,
    cursor: Cursor,
    /// Files that were dropped before we know where.
    dropped: Vec<PathBuf>,
    dropped_at: Option<Instant>,
    error: Option<anyhow::Error>,
}

/// Open a window and run `app` in it until it is closed.
pub fn run_window(app: &mut dyn App, options: WindowOptions) -> Result<()> {
    let event_loop = EventLoop::<()>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let waker = Waker(Arc::new(move || {
        // Fails only when the window is already gone.
        let _ = proxy.send_event(());
    }));
    #[cfg(target_os = "macos")]
    crate::shell::quit::catch(waker.clone());
    let mut driver = Driver::new(Box::<SystemClipboard>::default(), waker)?;
    driver.ui.p.text_scale = options.text_scale;
    let mut shell = Shell {
        app,
        title: options.title.clone(),
        options,
        driver,
        window: None,
        surface: None,
        start: Instant::now(),
        mods: ModifiersState::empty(),
        wake_at: None,
        ime_on: false,
        cursor: Cursor::Default,
        dropped: Vec::new(),
        dropped_at: None,
        error: None,
    };
    event_loop.run_app(&mut shell)?;
    shell.error.map_or(Ok(()), Err)
}

impl Shell<'_> {
    fn open(&mut self, el: &ActiveEventLoop) -> Result<()> {
        let o = &self.options;
        let size = |(w, h): (f32, f32)| LogicalSize::new(w, h);
        #[allow(unused_mut)]
        let mut attrs = Window::default_attributes()
            .with_title(&o.title)
            .with_theme(Some(Theme::Dark))
            .with_inner_size(size(o.size))
            .with_min_inner_size(size(o.min_size));
        #[cfg(target_os = "macos")]
        if o.full_size_content {
            use winit::platform::macos::WindowAttributesExtMacOS;
            attrs = attrs
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true);
            // The three buttons with their margins.
            self.driver.ui.set_titlebar(Rect::new(0.0, 0.0, 78.0, 28.0));
        }
        let window = Arc::new(el.create_window(attrs)?);
        self.surface = Some(Surface::new(window.clone())?);
        window.request_redraw();
        self.window = Some(window);
        Ok(())
    }

    /// Leave, unless the app has something to ask first.
    fn close(&mut self, el: &ActiveEventLoop) {
        if self.app.close_requested() {
            el.exit();
        } else if let Some(w) = &self.window {
            w.set_minimized(false);
            w.request_redraw();
        }
    }

    fn redraw(&mut self, el: &ActiveEventLoop) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let scale = window.scale_factor() as f32;
        let px = window.inner_size();
        let size = vec2(px.width as f32 / scale, px.height as f32 / scale);
        let now = 1.0 + self.start.elapsed().as_secs_f64();
        self.driver.run(self.app, size, scale, now);
        let drawn = self.surface.as_mut().is_none_or(|s| s.present(&mut self.driver, &window));
        self.obey(el, &window, now);
        if !drawn {
            // Not at once: it may go on like this for a while.
            let again = Instant::now() + BREATH;
            self.wake_at = Some(self.wake_at.map_or(again, |t| t.min(again)));
        }
    }

    /// Carry out what the frame asked of the window.
    fn obey(&mut self, el: &ActiveEventLoop, window: &Window, now: f64) {
        let out = &mut self.driver.ui.out;
        if out.quit {
            el.exit();
        }
        if let Some(t) = out.title.take()
            && t != self.title
        {
            window.set_title(&t);
            self.title = t;
        }
        if out.cursor != self.cursor {
            self.cursor = out.cursor;
            window.set_cursor_visible(out.cursor != Cursor::None);
            window.set_cursor(cursor_icon(out.cursor));
        }
        if out.ime.is_some() != self.ime_on {
            self.ime_on = out.ime.is_some();
            window.set_ime_allowed(self.ime_on);
        }
        if let Some(r) = out.ime {
            let at = LogicalPosition::new(r.x, r.y);
            window.set_ime_cursor_area(at, LogicalSize::new(r.w.max(1.0), r.h));
        }
        let zoom = out.zoom_window;
        if out.drag_window {
            // Not supported everywhere, and then there is nothing to do.
            let _ = window.drag_window();
            // The system swallows the release.
            self.driver.push(Event::Button {
                button: MouseButton::Primary,
                pressed: false,
            });
        }
        if zoom {
            window.set_maximized(!window.is_maximized());
        }
        self.wake_at = None;
        match self.driver.ui.out.redraw_at {
            Some(at) if at <= now + 0.002 => window.request_redraw(),
            Some(at) => {
                let wait = Duration::from_secs_f64(at - now);
                self.wake_at = Some(Instant::now() + wait);
            }
            None => {}
        }
    }

    fn input(&mut self, e: Event) {
        self.driver.push(e);
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn finish_drop(&mut self) {
        if !self.dropped.is_empty() {
            self.dropped_at = None;
            let files = std::mem::take(&mut self.dropped);
            self.input(Event::FilesDropped(files));
        }
    }

    fn mods(&self) -> Mods {
        let m = self.mods;
        let mac = cfg!(target_os = "macos");
        Mods {
            cmd: if mac { m.super_key() } else { m.control_key() },
            shift: m.shift_key(),
            alt: m.alt_key(),
            ctrl: mac && m.control_key(),
        }
    }

    fn key(&mut self, e: &winit::event::KeyEvent) {
        let pressed = e.state == ElementState::Pressed;
        if let Some(key) = translate(e) {
            self.input(Event::Key(KeyEvent {
                key,
                pressed,
                repeat: e.repeat,
                mods: self.mods(),
                position: position(e.physical_key),
            }));
        }
        let m = self.mods();
        if let Some(t) = &e.text
            && pressed
            && !m.cmd
            && !m.ctrl
            && !t.chars().any(char::is_control)
        {
            self.input(Event::Text(t.to_string()));
        }
    }
}

impl ApplicationHandler for Shell<'_> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_none()
            && let Err(e) = self.open(el)
        {
            self.error = Some(e);
            el.exit();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        let scale = self.window.as_ref().map_or(1.0, |w| w.scale_factor());
        let button = |b| match b {
            WinitButton::Left => Some(MouseButton::Primary),
            WinitButton::Right => Some(MouseButton::Secondary),
            WinitButton::Middle => Some(MouseButton::Middle),
            _ => None,
        };
        match e {
            WindowEvent::CloseRequested => self.close(el),
            WindowEvent::Resized(s) => {
                if let Some(g) = &mut self.surface {
                    g.resize(s.width, s.height);
                }
                // At once: content follows the edge without lag.
                self.redraw(el);
            }
            WindowEvent::RedrawRequested => self.redraw(el),
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                self.input(Event::Mods(self.mods()));
            }
            WindowEvent::Focused(false) => {
                self.mods = ModifiersState::empty();
                self.input(Event::FocusLost);
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical::<f32>(scale);
                self.input(Event::PointerMoved(vec2(p.x, p.y)));
                self.finish_drop();
            }
            WindowEvent::CursorLeft { .. } => self.input(Event::PointerLeft),
            WindowEvent::MouseInput {
                state, button: b, ..
            } => {
                if let Some(button) = button(b) {
                    let pressed = state == ElementState::Pressed;
                    self.input(Event::Button { button, pressed });
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (delta, precise) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (vec2(x, y) * 40.0, false),
                    MouseScrollDelta::PixelDelta(p) => {
                        let p = p.to_logical::<f32>(scale);
                        (vec2(p.x, p.y), true)
                    }
                };
                if delta != Vec2::ZERO {
                    self.input(Event::Scroll { delta, precise });
                }
            }
            WindowEvent::PinchGesture { delta, .. } if delta.is_finite() && delta != 0.0 => {
                self.input(Event::Pinch((delta as f32).exp()));
            }
            WindowEvent::KeyboardInput { event, .. } => self.key(&event),
            WindowEvent::Ime(Ime::Commit(t)) => self.input(Event::Text(t)),
            WindowEvent::Ime(Ime::Preedit(t, _)) => self.input(Event::Preedit(t)),
            WindowEvent::HoveredFile(_) => self.input(Event::FilesHovering(true)),
            WindowEvent::HoveredFileCancelled => self.input(Event::FilesHovering(false)),
            WindowEvent::DroppedFile(path) => {
                // The system doesn't say where; the pointer event that
                // follows does.
                self.dropped.push(path);
                self.dropped_at = Some(Instant::now());
            }
            _ => {}
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, _: ()) {
        #[cfg(target_os = "macos")]
        if crate::shell::quit::wanted() {
            self.close(el);
        }
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        let drop_until = self.dropped_at.map(|t| t + DROP_PATIENCE);
        if drop_until.is_some_and(|t| t <= now) {
            self.finish_drop();
        }
        if self.wake_at.is_some_and(|t| t <= now) {
            self.wake_at = None;
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        let next = [self.wake_at, drop_until].into_iter().flatten().min();
        el.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

fn cursor_icon(c: Cursor) -> CursorIcon {
    match c {
        Cursor::Default | Cursor::None => CursorIcon::Default,
        Cursor::Pointer => CursorIcon::Pointer,
        Cursor::Text => CursorIcon::Text,
        Cursor::Grab => CursorIcon::Grab,
        Cursor::Grabbing => CursorIcon::Grabbing,
        Cursor::Crosshair => CursorIcon::Crosshair,
        Cursor::Move => CursorIcon::Move,
        Cursor::ResizeX => CursorIcon::EwResize,
        Cursor::ResizeY => CursorIcon::NsResize,
        Cursor::ResizeXY => CursorIcon::NwseResize,
        Cursor::NotAllowed => CursorIcon::NotAllowed,
        Cursor::ZoomIn => CursorIcon::ZoomIn,
        Cursor::ZoomOut => CursorIcon::ZoomOut,
        Cursor::Copy => CursorIcon::Copy,
    }
}

fn translate(e: &winit::event::KeyEvent) -> Option<Key> {
    use winit::keyboard::Key as W;
    let character = |s: &str| s.chars().next();
    let named = match &e.logical_key {
        W::Named(n) => *n,
        logical => {
            // Letters and digits without modifiers; symbols as typed.
            let plain = match e.key_without_modifiers() {
                W::Character(s) => character(&s),
                _ => None,
            };
            let typed = match logical {
                W::Character(s) => character(s),
                _ => None,
            };
            let c = plain.filter(|c| c.is_alphanumeric()).or(typed)?;
            return Some(Key::Char(c.to_lowercase().next().unwrap_or(c)));
        }
    };
    Some(match named {
        NamedKey::Space => Key::Space,
        NamedKey::Enter => Key::Enter,
        NamedKey::Escape => Key::Escape,
        NamedKey::Tab => Key::Tab,
        NamedKey::Backspace => Key::Backspace,
        NamedKey::Delete => Key::Delete,
        NamedKey::ArrowLeft => Key::Left,
        NamedKey::ArrowRight => Key::Right,
        NamedKey::ArrowUp => Key::Up,
        NamedKey::ArrowDown => Key::Down,
        NamedKey::Home => Key::Home,
        NamedKey::End => Key::End,
        NamedKey::PageUp => Key::PageUp,
        NamedKey::PageDown => Key::PageDown,
        NamedKey::F1 => Key::F(1),
        NamedKey::F2 => Key::F(2),
        NamedKey::F3 => Key::F(3),
        NamedKey::F4 => Key::F(4),
        NamedKey::F5 => Key::F(5),
        NamedKey::F6 => Key::F(6),
        NamedKey::F7 => Key::F(7),
        NamedKey::F8 => Key::F(8),
        NamedKey::F9 => Key::F(9),
        NamedKey::F10 => Key::F(10),
        NamedKey::F11 => Key::F(11),
        NamedKey::F12 => Key::F(12),
        _ => return None,
    })
}

/// The character on a US keyboard, for musical typing.
fn position(k: PhysicalKey) -> Option<char> {
    let PhysicalKey::Code(code) = k else {
        return None;
    };
    Some(match code {
        KeyCode::Semicolon => ';',
        KeyCode::Quote => '\'',
        KeyCode::Comma => ',',
        KeyCode::Period => '.',
        KeyCode::Slash => '/',
        KeyCode::BracketLeft => '[',
        KeyCode::BracketRight => ']',
        KeyCode::Minus => '-',
        KeyCode::Equal => '=',
        code => {
            // "KeyA", "Digit4"
            let name = format!("{code:?}");
            let c = name
                .strip_prefix("Key")
                .or(name.strip_prefix("Digit"))
                .filter(|c| c.len() == 1)?;
            c.chars().next()?.to_ascii_lowercase()
        }
    })
}
