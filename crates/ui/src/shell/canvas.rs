//! Where the pictures go: right into the window, or through memory where the
//! graphics card doesn't reach it.

use anyhow::Result;

use crate::gfx::renderer::{Offscreen, backends};
use crate::shell::Driver;
use crate::shell::surface::{Shown, Surface};

/// May pictures be drawn in memory? It takes longer, but always works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Memory {
    /// Nobody would paint them.
    Never,
    /// If the window can't be drawn to.
    IfNeeded,
    Always,
}

impl Memory {
    /// What suits this system. Is the window `inside` of another one?
    ///
    /// Under Wine such a window stays empty with some graphics cards, and
    /// nobody is told. The variable is for tests, and for whoever sees nothing
    /// on Windows.
    pub fn here(inside: bool) -> Self {
        match cfg!(windows) {
            false => Self::Never,
            true if std::env::var_os("INNARDS_PAINT").is_some() || inside && innards_host::on_wine() => Self::Always,
            true => Self::IfNeeded,
        }
    }
}

pub enum Canvas<T> {
    Window(Box<Surface<T>>),
    /// For whoever has the window to paint it there, see [`Canvas::picture`].
    Memory { drawer: Box<Offscreen>, picture: Vec<u8>, size: (u32, u32) },
}

impl<T: Into<wgpu::SurfaceTarget<'static>> + Clone> Canvas<T> {
    /// `size` is in physical pixels, here and below.
    pub fn open(window: T, size: (u32, u32), memory: Memory) -> Result<Self> {
        let direct = || pollster::block_on(Surface::open(window, size, backends())).map(|s| Self::Window(Box::new(s)));
        let drawn = || Ok(Self::Memory { drawer: Box::new(Offscreen::blue_first()?), picture: Vec::new(), size });
        match memory {
            Memory::Never => direct(),
            Memory::IfNeeded => direct().or_else(|_| drawn()),
            Memory::Always => drawn(),
        }
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        if let Self::Window(s) = self {
            s.resize(size.0, size.1);
        }
    }

    /// Calls `soon` just before the frame is shown.
    pub(crate) fn present(&mut self, driver: &mut Driver, now: (u32, u32), soon: impl FnOnce()) -> Shown {
        match self {
            Self::Window(s) => s.present(driver, soon),
            Self::Memory { drawer, picture, size } => {
                let now = (now.0.max(1), now.1.max(1));
                match drawer.pixels(&mut driver.ui.p, now) {
                    Ok(p) => {
                        (*picture, *size) = (p, now);
                        Shown::Yes
                    }
                    Err(_) => Shown::Again,
                }
            }
        }
    }

    /// The last picture and its size, if somebody else has to paint it. Four
    /// bytes for a pixel, blue first, row by row from the top.
    pub fn picture(&self) -> Option<(&[u8], (u32, u32))> {
        match self {
            Self::Memory { picture, size, .. } if !picture.is_empty() => Some((picture, *size)),
            _ => None,
        }
    }
}

/// Put such a picture into a window of ours.
#[cfg(windows)]
// What tells windows apart is only a number, though it is called a pointer.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn paint(window: *mut std::ffi::c_void, picture: &[u8], (w, h): (u32, u32)) {
    use windows_sys::Win32::Graphics::Gdi::*;
    // SAFETY: all zero is a header without anything in it.
    let mut about: BITMAPINFO = unsafe { std::mem::zeroed() };
    about.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    // From the top.
    (about.bmiHeader.biWidth, about.bmiHeader.biHeight) = (w as i32, -(h as i32));
    (about.bmiHeader.biPlanes, about.bmiHeader.biBitCount) = (1, 32);
    about.bmiHeader.biCompression = BI_RGB;
    assert_eq!(picture.len(), w as usize * h as usize * 4);
    // SAFETY: as many pixels as the header says. For a window that is gone
    // there is nothing to paint on.
    unsafe {
        let to = GetDC(window);
        if !to.is_null() {
            SetDIBitsToDevice(to, 0, 0, w, h, 0, 0, 0, h, picture.as_ptr().cast(), &about, DIB_RGB_COLORS);
            ReleaseDC(window, to);
        }
    }
}
