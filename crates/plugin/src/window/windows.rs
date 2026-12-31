//! The panel in a window of Windows: a child of one that belongs to another
//! program.

use std::cell::Cell;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::OnceLock;

use anyhow::{Context, Result, ensure};
use innards_ui::shell::guest::Place;
use innards_ui::ui::{Cursor, Event, Key, KeyEvent, Mods, MouseButton};
use innards_ui::{Vec2, vec2};
use windows_sys::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{Keys, Seen, Stage, key_event};
use crate::face::Face;
use crate::vst3::Link;

/// Milliseconds between two looks at whether there is something to draw.
const BEAT: u32 = 15;
const TIMER: usize = 1;
/// A step of the wheel in points, and as Windows counts it.
const STEP: f32 = 40.0 / 120.0;

/// What the window knows.
struct Inner {
    stage: Stage,
    scale: Cell<f32>,
    /// Mouse buttons that are down.
    down: Cell<u32>,
    inside: Cell<bool>,
    cursor: Cell<Cursor>,
    /// The keys that Windows knows we want.
    keys: Cell<Keys>,
    /// Who had the keyboard before us.
    before: Cell<HWND>,
    /// The first half of a character that needs two.
    half: Cell<u16>,
}

pub(crate) struct Window {
    hwnd: HWND,
    inner: Rc<Inner>,
}

/// Our own library. It stays loaded from now on: the graphics have threads
/// that may be a little late to end.
fn library() -> HMODULE {
    static OURS: OnceLock<usize> = OnceLock::new();
    *OURS.get_or_init(|| {
        let mut m = null_mut();
        let how = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN;
        // SAFETY: with this flag it takes any address in the library.
        unsafe { GetModuleHandleExW(how, listen as *const () as *const u16, &mut m) };
        m as usize
    }) as HMODULE
}

const CLASS: &[u16] = &{
    let (name, mut wide, mut i) = (b"innards panel", [0u16; 14], 0);
    while i < name.len() {
        wide[i] = name[i] as u16;
        i += 1;
    }
    wide
};

impl Window {
    /// # Safety
    /// `parent` is a window of this thread, and outlives this one.
    pub unsafe fn open(face: Face<Link>, parent: *mut c_void, size: (i32, i32), scale: f32) -> Result<Window> {
        let ours = library();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(listen),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: ours,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: CLASS.as_ptr(),
            hIconSm: null_mut(),
        };
        let style = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN;
        // SAFETY: the class is complete. It fails if there is one already, which is just as good.
        let hwnd = unsafe {
            RegisterClassExW(&class);
            CreateWindowExW(0, CLASS.as_ptr(), null(), style, 0, 0, size.0, size.1, parent as HWND, null_mut(), ours, null())
        };
        ensure!(!hwnd.is_null(), "Windows gives us no window");
        let inner = Rc::new(Inner {
            stage: Stage::default(),
            scale: Cell::new(scale),
            down: Cell::new(0),
            inside: Cell::new(false),
            cursor: Cell::new(Cursor::Default),
            keys: Cell::new(Keys::None),
            before: Cell::new(null_mut()),
            half: Cell::new(0),
        });
        // Closes the window again if the rest fails.
        let window = Window { hwnd, inner };
        // SAFETY: the panel is gone before the window is, see `drop`.
        let place = unsafe { Place::windows(hwnd as isize, ours as isize) }.context("a window without a number")?;
        window.inner.stage.open(face, place, (size.0 as u32, size.1 as u32), scale)?;
        // SAFETY: it is taken back when the window ends, see `listen`.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(window.inner.clone()) as isize);
            SetTimer(hwnd, TIMER, BEAT, None);
        }
        Ok(window)
    }

    pub fn push(&self, e: Event) {
        self.inner.stage.push(e);
    }

    pub fn keys(&self) -> Keys {
        self.inner.stage.keys.get()
    }

    pub fn resize(&self, size: (i32, i32), scale: f32) {
        // SAFETY: our own window.
        unsafe { SetWindowPos(self.hwnd, null_mut(), 0, 0, size.0, size.1, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) };
        self.inner.scale.set(scale);
        self.inner.stage.resize((size.0 as u32, size.1 as u32), scale);
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.inner.stage.close();
        // SAFETY: our own; nothing happens if the other program has already ended it.
        unsafe { DestroyWindow(self.hwnd) };
    }
}

impl Inner {
    fn push(&self, e: Event) {
        self.stage.push(e);
    }

    fn frame(&self, hwnd: HWND) {
        let Seen::Drawn(wants) = self.stage.frame() else { return };
        self.paint(hwnd);
        if wants.cursor != self.cursor.replace(wants.cursor) && self.inside.get() {
            show(wants.cursor);
        }
        let (keys, had) = (self.stage.keys.get(), self.keys.replace(self.stage.keys.get()));
        if keys != had && (keys == Keys::None || had == Keys::None || keys == Keys::All) {
            // SAFETY: windows of this thread, or gone, which it says.
            unsafe {
                if keys != Keys::None {
                    let before = SetFocus(hwnd);
                    if before != hwnd {
                        self.before.set(before);
                    }
                } else if GetFocus() == hwnd {
                    SetFocus(self.before.replace(null_mut()));
                }
            }
        }
    }

    /// Where the graphics don't reach the window, the picture is put there by
    /// hand.
    fn paint(&self, hwnd: HWND) {
        self.stage.paint(|picture, (w, h)| {
            // SAFETY: all zero is a header without anything in it.
            let mut about: BITMAPINFO = unsafe { std::mem::zeroed() };
            about.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            // From the top.
            (about.bmiHeader.biWidth, about.bmiHeader.biHeight) = (w as i32, -(h as i32));
            (about.bmiHeader.biPlanes, about.bmiHeader.biBitCount) = (1, 32);
            about.bmiHeader.biCompression = BI_RGB;
            assert_eq!(picture.len(), w as usize * h as usize * 4);
            // SAFETY: our own window, and as many pixels as the header says.
            unsafe {
                let to = GetDC(hwnd);
                if !to.is_null() {
                    SetDIBitsToDevice(to, 0, 0, w, h, 0, 0, 0, h, picture.as_ptr().cast(), &about, DIB_RGB_COLORS);
                    ReleaseDC(hwnd, to);
                }
            }
        });
    }

    fn at(&self, l: LPARAM) -> Vec2 {
        vec2((l & 0xffff) as i16 as f32, (l >> 16 & 0xffff) as i16 as f32) * (1.0 / self.scale.get())
    }

    fn button(&self, hwnd: HWND, button: MouseButton, pressed: bool, l: LPARAM) {
        self.push(Event::Mods(mods()));
        self.push(Event::PointerMoved(self.at(l)));
        self.push(Event::Button { button, pressed });
        let bit = 1 << button as u32;
        let (was, now) = (self.down.get(), if pressed { self.down.get() | bit } else { self.down.get() & !bit });
        self.down.set(now);
        // SAFETY: our own window. While a button is down we want to know
        // where the mouse is, also outside.
        unsafe {
            if was == 0 && now != 0 {
                SetCapture(hwnd);
                if self.keys.get() != Keys::None {
                    SetFocus(hwnd);
                }
            } else if was != 0 && now == 0 {
                ReleaseCapture();
            }
        }
    }

    /// Somebody else has the mouse now: no button will come up here.
    fn let_go(&self) {
        let down = self.down.replace(0);
        for button in [MouseButton::Primary, MouseButton::Secondary, MouseButton::Middle] {
            if down & 1 << button as u32 != 0 {
                self.push(Event::Button { button, pressed: false });
            }
        }
    }

    fn typed(&self, unit: u16) {
        let high = self.half.replace(0);
        let units = match unit {
            0xD800..=0xDBFF => return self.half.set(unit),
            0xDC00..=0xDFFF => vec![high, unit],
            _ => vec![unit],
        };
        let m = mods();
        if let Ok(t) = String::from_utf16(&units)
            && !t.chars().any(char::is_control)
            && (!m.cmd || m.alt)
        {
            self.push(Event::Text(t));
        }
    }

    /// What Windows says; `None` if it shall do as always.
    fn hear(&self, hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_TIMER if w == TIMER => {
                self.frame(hwnd);
                // Counts from now on: where a picture takes longer than that,
                // the next one would be due already, and the other program
                // would never get to the end of its messages.
                // SAFETY: our own window, or gone, which it says.
                unsafe { SetTimer(hwnd, TIMER, BEAT, None) };
            }
            WM_PAINT => {
                // SAFETY: our own window.
                unsafe { ValidateRect(hwnd, null()) };
                self.paint(hwnd);
                self.push(Event::Mods(mods()));
            }
            WM_ERASEBKGND => return Some(1),
            WM_MOUSEMOVE => {
                if !self.inside.replace(true) {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    // SAFETY: our own window.
                    unsafe { TrackMouseEvent(&mut t) };
                }
                self.push(Event::Mods(mods()));
                self.push(Event::PointerMoved(self.at(l)));
            }
            WM_MOUSELEAVE => {
                self.inside.set(false);
                if self.down.get() == 0 {
                    self.push(Event::PointerLeft);
                }
            }
            WM_LBUTTONDOWN => self.button(hwnd, MouseButton::Primary, true, l),
            WM_LBUTTONUP => self.button(hwnd, MouseButton::Primary, false, l),
            WM_RBUTTONDOWN => self.button(hwnd, MouseButton::Secondary, true, l),
            WM_RBUTTONUP => self.button(hwnd, MouseButton::Secondary, false, l),
            WM_MBUTTONDOWN => self.button(hwnd, MouseButton::Middle, true, l),
            WM_MBUTTONUP => self.button(hwnd, MouseButton::Middle, false, l),
            WM_CAPTURECHANGED => self.let_go(),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let mut p = POINT { x: (l & 0xffff) as i16 as i32, y: (l >> 16 & 0xffff) as i16 as i32 };
                // SAFETY: our own window.
                unsafe { ScreenToClient(hwnd, &mut p) };
                let by = (w >> 16 & 0xffff) as i16 as f32 * STEP;
                self.push(Event::Mods(mods()));
                self.push(Event::PointerMoved(vec2(p.x as f32, p.y as f32) * (1.0 / self.scale.get())));
                // Sideways it counts the other way round.
                let delta = if msg == WM_MOUSEWHEEL { vec2(0.0, by) } else { vec2(-by, 0.0) };
                self.push(Event::Scroll { delta, precise: false });
            }
            WM_SETCURSOR if (l & 0xffff) as u32 == HTCLIENT => {
                show(self.cursor.get());
                return Some(1);
            }
            WM_GETDLGCODE if self.stage.keys.get() != Keys::None => return Some((DLGC_WANTALLKEYS | DLGC_WANTCHARS) as LRESULT),
            WM_KEYDOWN | WM_KEYUP if self.stage.keys.get() != Keys::None => {
                let (keys, pressed) = (self.stage.keys.get(), msg == WM_KEYDOWN);
                match key(w as u16).and_then(|k| key_event(keys, k, mods(), pressed)) {
                    Some(Event::Key(k)) => self.push(Event::Key(KeyEvent { repeat: pressed && l >> 30 & 1 == 1, ..k })),
                    _ if keys == Keys::All => {}
                    // For the program around us, which sees it only this way.
                    // SAFETY: our own window, and the one it is in.
                    _ => unsafe {
                        PostMessageW(GetParent(hwnd), msg, w, l);
                    },
                }
            }
            WM_CHAR if self.stage.keys.get() == Keys::All => self.typed(w as u16),
            WM_KILLFOCUS if self.keys.get() != Keys::None => self.push(Event::FocusLost),
            _ => return None,
        }
        Some(0)
    }
}

/// What Windows calls for each message.
unsafe extern "system" fn listen(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: zero, or what `open` has put there and only the end takes away.
    // While a message is answered it is held once more.
    let inner = unsafe {
        let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Inner;
        (!p.is_null()).then(|| {
            Rc::increment_strong_count(p);
            Rc::from_raw(p)
        })
    };
    let Some(inner) = inner else {
        return unsafe { DefWindowProcW(hwnd, msg, w, l) };
    };
    if msg == WM_DESTROY {
        // SAFETY: our own window, and the hold that `open` has given it.
        unsafe {
            KillTimer(hwnd, TIMER);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            Rc::decrement_strong_count(Rc::as_ptr(&inner));
        }
        let _ = catch_unwind(AssertUnwindSafe(|| inner.stage.close()));
        return 0;
    }
    // Nothing that goes wrong in here may end the other program.
    let answer = catch_unwind(AssertUnwindSafe(|| inner.hear(hwnd, msg, w, l))).unwrap_or(Some(0));
    answer.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, w, l) })
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: only looks.
    unsafe { GetKeyState(key as i32) < 0 }
}

fn mods() -> Mods {
    Mods { cmd: is_down(VK_CONTROL), shift: is_down(VK_SHIFT), alt: is_down(VK_MENU), ctrl: false }
}

/// Keys that mean something to a field with text.
fn key(k: VIRTUAL_KEY) -> Option<Key> {
    Some(match k {
        VK_SPACE => Key::Space,
        VK_RETURN => Key::Enter,
        VK_ESCAPE => Key::Escape,
        VK_TAB => Key::Tab,
        VK_BACK => Key::Backspace,
        VK_DELETE => Key::Delete,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        VK_F2 => Key::F(2),
        // Digits and letters have the numbers of their characters.
        0x30..=0x39 | 0x41..=0x5A => Key::Char((k as u8 as char).to_ascii_lowercase()),
        _ => return None,
    })
}

fn show(c: Cursor) {
    let name = match c {
        Cursor::Default => IDC_ARROW,
        Cursor::None => null(),
        Cursor::Pointer | Cursor::Grab => IDC_HAND,
        Cursor::Text => IDC_IBEAM,
        Cursor::Grabbing | Cursor::Move => IDC_SIZEALL,
        Cursor::Crosshair | Cursor::ZoomIn | Cursor::ZoomOut => IDC_CROSS,
        Cursor::ResizeX => IDC_SIZEWE,
        Cursor::ResizeY => IDC_SIZENS,
        Cursor::ResizeXY => IDC_SIZENWSE,
        Cursor::NotAllowed => IDC_NO,
        Cursor::Copy => IDC_ARROW,
    };
    // SAFETY: cursors of the system, or none.
    unsafe { SetCursor(if name.is_null() { null_mut() } else { LoadCursorW(null_mut(), name) }) };
}
