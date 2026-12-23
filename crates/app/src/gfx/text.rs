//! Glyph rasterisation into a CPU-side atlas (uploaded by the renderer when
//! it changes). Uses a system font plus a fallback for missing characters.

use std::collections::HashMap;

use anyhow::{Result, bail};

pub const ATLAS: u32 = 2048;

const PRIMARY: &[(&str, u32)] = &[
    ("/System/Library/Fonts/HelveticaNeue.ttc", 0),
    ("/System/Library/Fonts/Helvetica.ttc", 0),
    ("/System/Library/Fonts/Supplemental/Arial.ttf", 0),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
    ("/usr/share/fonts/TTF/DejaVuSans.ttf", 0),
    ("C:\\Windows\\Fonts\\segoeui.ttf", 0),
];
const FALLBACK: &[(&str, u32)] = &[
    ("/System/Library/Fonts/Supplemental/Arial Unicode.ttf", 0),
    ("/Library/Fonts/Arial Unicode.ttf", 0),
    ("/System/Library/Fonts/Apple Symbols.ttf", 0),
];

fn load_font(list: &[(&str, u32)]) -> Option<fontdue::Font> {
    list.iter().find_map(|(path, idx)| {
        let data = std::fs::read(path).ok()?;
        fontdue::Font::from_bytes(
            data,
            fontdue::FontSettings {
                collection_index: *idx,
                ..Default::default()
            },
        )
        .ok()
    })
}

#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    /// u0 v0 u1 v1 in the atlas
    pub uv: [f32; 4],
    /// bitmap size and offset in physical pixels
    pub w: f32,
    pub h: f32,
    pub xmin: f32,
    pub ymin: f32,
    pub advance: f32,
}

pub struct Text {
    fonts: Vec<fontdue::Font>,
    pub atlas: Vec<u8>,
    pub dirty: bool,
    glyphs: HashMap<(char, u32), Glyph>,
    cursor: (u32, u32, u32), // x, y, row height
}

impl Text {
    pub fn new() -> Result<Self> {
        let Some(primary) = load_font(PRIMARY) else {
            bail!("no usable system font found");
        };
        let mut fonts = vec![primary];
        fonts.extend(load_font(FALLBACK));
        Ok(Self {
            fonts,
            atlas: vec![0; (ATLAS * ATLAS) as usize],
            dirty: true,
            glyphs: HashMap::new(),
            cursor: (1, 1, 0),
        })
    }

    fn font_for(&self, ch: char) -> &fontdue::Font {
        self.fonts
            .iter()
            .find(|f| f.lookup_glyph_index(ch) != 0)
            .unwrap_or(&self.fonts[0])
    }

    /// Ascent in physical pixels at `px` physical size.
    pub fn ascent(&self, px: u32) -> f32 {
        self.fonts[0]
            .horizontal_line_metrics(px as f32)
            .map_or(px as f32 * 0.8, |m| m.ascent)
    }

    /// Advance of `s` in physical pixels.
    pub fn advance(&self, s: &str, px: u32) -> f32 {
        s.chars()
            .map(|c| self.font_for(c).metrics(c, px as f32).advance_width)
            .sum()
    }

    pub fn glyph(&mut self, ch: char, px: u32) -> Glyph {
        if let Some(g) = self.glyphs.get(&(ch, px)) {
            return *g;
        }
        let (m, bitmap) = self.font_for(ch).rasterize(ch, px as f32);
        let (w, h) = (m.width as u32, m.height as u32);
        if self.cursor.0 + w + 1 >= ATLAS {
            self.cursor = (1, self.cursor.1 + self.cursor.2 + 1, 0);
        }
        if self.cursor.1 + h + 1 >= ATLAS {
            // Full: start over. Glyphs drawn earlier this frame may glitch
            // for one frame; fine for an editor.
            self.glyphs.clear();
            self.atlas.fill(0);
            self.cursor = (1, 1, 0);
        }
        let (x0, y0) = (self.cursor.0, self.cursor.1);
        for row in 0..h {
            let src = &bitmap[(row * w) as usize..((row + 1) * w) as usize];
            let dst = ((y0 + row) * ATLAS + x0) as usize;
            self.atlas[dst..dst + w as usize].copy_from_slice(src);
        }
        self.cursor.0 += w + 1;
        self.cursor.2 = self.cursor.2.max(h);
        self.dirty = true;
        let a = ATLAS as f32;
        let g = Glyph {
            uv: [
                x0 as f32 / a,
                y0 as f32 / a,
                (x0 + w) as f32 / a,
                (y0 + h) as f32 / a,
            ],
            w: w as f32,
            h: h as f32,
            xmin: m.xmin as f32,
            ymin: m.ymin as f32,
            advance: m.advance_width,
        };
        self.glyphs.insert((ch, px), g);
        g
    }
}
