//! Fonts, text measuring and the glyph atlas.
//!
//! Fonts come from the operating system. Glyphs are rasterised on demand at
//! their exact physical size and at quarter-pixel phases, so that small text
//! is evenly spaced and sharp at 1× and 2×.

use std::collections::HashMap;

use anyhow::{Result, bail};
use crate::color::Color;

#[cfg(not(target_family = "wasm"))]
#[path = "typeface.rs"]
mod typeface;
#[cfg(target_family = "wasm")]
#[path = "typeface_web.rs"]
mod typeface;

use typeface::{FALLBACKS, Picture, SOURCES, Source, Typeface};
pub(crate) use typeface::place;

/// Side of the (square, single-channel) glyph atlas in texels.
pub(crate) const ATLAS: u32 = 2048;
/// Horizontal sub-pixel phases per glyph.
pub(crate) const PHASES: u8 = 4;

/// The typefaces of the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// Avenir Next Regular: running text.
    Regular,
    /// Avenir Next Medium: names, small text.
    Medium,
    /// Avenir Next Demi Bold: headings.
    Demi,
    /// DIN Alternate Bold: numbers and engraved lettering.
    Din,
    /// Menlo: code-like values.
    Mono,
}

const FACES: usize = 5;

/// How to set a piece of text. Start from one of the presets in
/// [`crate::theme`] and adjust: `theme::body().color(theme::DYE).size(16.0)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub face: Face,
    pub size: f32,
    pub color: Color,
    /// Extra space after each character, in em.
    pub tracking: f32,
    /// Set in capitals.
    pub caps: bool,
}

impl TextStyle {
    pub const fn face(self, face: Face) -> Self {
        Self { face, ..self }
    }
    pub const fn size(self, size: f32) -> Self {
        Self { size, ..self }
    }
    pub const fn color(self, color: Color) -> Self {
        Self { color, ..self }
    }
    pub const fn tracking(self, tracking: f32) -> Self {
        Self { tracking, ..self }
    }
    pub const fn caps(self, caps: bool) -> Self {
        Self { caps, ..self }
    }
    pub const fn alpha(self, a: f32) -> Self {
        Self {
            color: self.color.alpha(a),
            ..self
        }
    }
}

/// Where a glyph sits in the atlas (texels) and relative to the pen
/// (physical pixels, y up from the baseline to the bitmap's top).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Glyph {
    pub u: f32,
    pub v: f32,
    pub w: f32,
    pub h: f32,
    pub left: f32,
    pub top: f32,
}

struct Shelf {
    y: u32,
    h: u32,
    x: u32,
}

/// A character as coverage of pixels, `left` and `top` of it relative to the
/// pen (y up).
struct Bitmap {
    w: usize,
    h: usize,
    left: i32,
    top: i32,
    data: Vec<u8>,
    /// Instead of `data`.
    picture: Option<Picture>,
}

/// Loaded fonts plus the glyph atlas.
pub struct Fonts {
    fonts: Vec<Typeface>,
    pending_fallbacks: &'static [Source],
    /// Which font draws a character, and its advance in em.
    chars: HashMap<(u8, char), (u8, f32)>,
    ascii: Vec<[(u8, f32); 128]>,
    cap_height: [f32; FACES],
    glyphs: HashMap<(u8, char, u16, u8), Glyph>,
    pub(crate) atlas: Vec<u8>,
    /// Rows of the atlas that changed since the last upload.
    pub(crate) dirty: Option<(u32, u32)>,
    /// New glyphs that only the graphics may see, and where they go. The atlas
    /// here stays black, so nothing else may be uploaded over them.
    pub(crate) pictures: Vec<(Picture, [u32; 2])>,
    shelves: Vec<Shelf>,
    next_y: u32,
    overflow: bool,
}

impl Fonts {
    pub fn new() -> Result<Self> {
        let mut fonts = Vec::new();
        for list in SOURCES {
            match list.iter().copied().find_map(Typeface::load) {
                Some(f) => fonts.push(f),
                None => bail!("no usable system font (tried {})", list[0].0),
            }
        }
        let cap_height = std::array::from_fn(|i| fonts[i].cap_height());
        let mut me = Self {
            fonts,
            pending_fallbacks: FALLBACKS,
            chars: HashMap::new(),
            ascii: Vec::new(),
            cap_height,
            glyphs: HashMap::new(),
            atlas: vec![0; (ATLAS * ATLAS) as usize],
            dirty: Some((0, ATLAS)),
            pictures: Vec::new(),
            shelves: Vec::new(),
            next_y: 1,
            overflow: false,
        };
        for face in 0..FACES as u8 {
            let mut table = [(face, 0.0); 128];
            for (c, slot) in table.iter_mut().enumerate().skip(32) {
                *slot = me.resolve(face, c as u8 as char);
            }
            me.ascii.push(table);
        }
        Ok(me)
    }

    fn resolve(&mut self, face: u8, ch: char) -> (u8, f32) {
        let has = |f: &Typeface| f.has(ch);
        // The face itself, its nearest sibling, then anything. The key symbols
        // of the monospaced face are too small to go with text.
        let symbol = ('\u{2190}'..'\u{2c00}').contains(&ch);
        let order = [
            face,
            Face::Demi as u8,
            Face::Regular as u8,
            Face::Mono as u8,
        ];
        let last = if symbol { 3 } else { 4 };
        let mut found = order[..last]
            .iter()
            .copied()
            .find(|i| has(&self.fonts[*i as usize]));
        if found.is_none() && !ch.is_control() {
            found = (FACES..self.fonts.len())
                .find(|i| has(&self.fonts[*i]))
                .map(|i| i as u8);
            while let (None, Some((first, rest))) = (found, self.pending_fallbacks.split_first()) {
                self.pending_fallbacks = rest;
                if let Some(f) = Typeface::load(*first) {
                    if has(&f) {
                        found = Some(self.fonts.len() as u8);
                    }
                    self.fonts.push(f);
                }
            }
        }
        let idx = found.unwrap_or(face);
        let adv = self.fonts[idx as usize].advance(ch);
        (idx, adv)
    }

    fn lookup(&mut self, face: Face, ch: char) -> (u8, f32) {
        if ch.is_ascii() {
            return self.ascii[face as usize][ch as usize];
        }
        if let Some(r) = self.chars.get(&(face as u8, ch)) {
            return *r;
        }
        let r = self.resolve(face as u8, ch);
        self.chars.insert((face as u8, ch), r);
        r
    }

    /// Height of a capital letter, in em.
    pub fn cap_height(&self, face: Face) -> f32 {
        self.cap_height[face as usize]
    }

    /// Calls `f(char, font, x)` for each character with its pen position,
    /// and returns the advance width. Lengths are in units of `style.size`'s
    /// unit.
    pub(crate) fn layout(
        &mut self,
        s: &str,
        style: &TextStyle,
        mut f: impl FnMut(&mut Self, char, u8, f32),
    ) -> f32 {
        let mut x = 0.0;
        let mut prev: Option<(char, u8)> = None;
        let mut each = |me: &mut Self, ch: char| {
            let (font, adv) = me.lookup(style.face, ch);
            if let Some((p, pf)) = prev
                && pf == font
                && let Some(k) = me.fonts[font as usize].kern(p, ch)
            {
                x += k * style.size;
            }
            f(me, ch, font, x);
            x += (adv + style.tracking) * style.size;
            prev = Some((ch, font));
        };
        for ch in s.chars() {
            if style.caps && ch.is_lowercase() {
                ch.to_uppercase().for_each(|c| each(self, c));
            } else {
                each(self, ch);
            }
        }
        // The last letter needs no tracking: keeps centred text centred.
        if prev.is_some() {
            x -= style.tracking * style.size;
        }
        x
    }

    /// The width of `s` in units of the style's size.
    pub fn width(&mut self, s: &str, style: &TextStyle) -> f32 {
        self.layout(s, style, |_, _, _, _| {})
    }

    /// A rasterised glyph, or `None` for blanks and when the atlas is full.
    /// `quarter_px` is the size in quarter pixels.
    pub(crate) fn glyph(
        &mut self,
        font: u8,
        ch: char,
        quarter_px: u16,
        phase: u8,
    ) -> Option<Glyph> {
        let key = (font, ch, quarter_px, phase);
        if let Some(g) = self.glyphs.get(&key) {
            return (g.w > 0.0).then_some(*g);
        }
        let px = quarter_px as f32 * 0.25;
        let shift = phase as f32 / PHASES as f32;
        let bitmap = self.fonts[font as usize].draw(ch, px, shift);
        let mut g = Glyph {
            u: 0.0,
            v: 0.0,
            w: bitmap.w as f32,
            h: bitmap.h as f32,
            left: bitmap.left as f32,
            top: bitmap.top as f32,
        };
        if g.w > 0.0 && g.h > 0.0 {
            let Some((x, y)) = self.allocate(bitmap.w as u32 + 1, bitmap.h as u32 + 1) else {
                self.overflow = true;
                return None;
            };
            #[allow(unreachable_code)]
            if let Some(p) = bitmap.picture {
                self.pictures.push((p, [x, y]));
            } else {
                for row in 0..bitmap.h {
                    let dst = (y as usize + row) * ATLAS as usize + x as usize;
                    self.atlas[dst..dst + bitmap.w]
                        .copy_from_slice(&bitmap.data[row * bitmap.w..(row + 1) * bitmap.w]);
                }
                let (lo, hi) = self.dirty.unwrap_or((y, y));
                self.dirty = Some((lo.min(y), hi.max(y + bitmap.h as u32)));
            }
            g.u = x as f32;
            g.v = y as f32;
        } else {
            g.w = 0.0;
        }
        self.glyphs.insert(key, g);
        (g.w > 0.0).then_some(g)
    }

    fn allocate(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let fits = |s: &&mut Shelf| h <= s.h && h * 5 >= s.h * 3 && s.x + w < ATLAS;
        if let Some(s) = self.shelves.iter_mut().filter(fits).min_by_key(|s| s.h) {
            let at = (s.x, s.y);
            s.x += w;
            return Some(at);
        }
        let h = h.next_multiple_of(4);
        if self.next_y + h >= ATLAS || w + 1 >= ATLAS {
            return None;
        }
        let y = self.next_y;
        self.next_y += h;
        self.shelves.push(Shelf { y, h, x: 1 + w });
        Some((1, y))
    }

    /// Start over if the atlas overflowed during the last frame.
    pub(crate) fn begin_frame(&mut self) {
        if !self.overflow {
            return;
        }
        self.overflow = false;
        self.glyphs.clear();
        self.shelves.clear();
        self.next_y = 1;
        self.pictures.clear();
        self.atlas.fill(0);
        self.dirty = Some((0, ATLAS));
    }

    /// True if this frame is missing glyphs and should be drawn again.
    pub(crate) fn overflowed(&self) -> bool {
        self.overflow
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;

    #[test]
    fn widths_scale_and_phases_keep_ink() {
        let mut f = Fonts::new().unwrap();
        let a = f.width("Filter envelope", &theme::body());
        let b = f.width("Filter envelope", &theme::body().size(26.0));
        assert!((b - 2.0 * a).abs() < 0.01);
        let ink: Vec<u32> = (0..PHASES)
            .map(|p| {
                let b = f.fonts[0].draw('e', 13.0, p as f32 / PHASES as f32);
                b.data.iter().map(|v| *v as u32).sum()
            })
            .collect();
        for i in &ink {
            assert!((*i as f32 / ink[0] as f32 - 1.0).abs() < 0.03, "{ink:?}");
        }
    }

    #[test]
    fn fallback_covers_symbols() {
        let mut f = Fonts::new().unwrap();
        for ch in ['⌘', '⇧', '⌥', '♯', '♭', '→', '·', '−', '∞'] {
            let (font, _) = f.lookup(Face::Regular, ch);
            assert!(f.fonts[font as usize].has(ch), "{ch}");
        }
    }
}
