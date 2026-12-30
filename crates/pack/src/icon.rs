//! The icons of the apps, made from the one of the page. Icons on a Mac
//! leave a margin around the plate and stand on a soft shadow, and the
//! smallest one shows less, or nobody could tell what it is. On Windows they
//! fill their square.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};

use crate::run;

/// Edge of the drawing in icon.svg.
const DRAWN: f32 = 512.0;
/// Apple's grid: the plate is 824 of 1024 wide.
const GRID: f32 = 1024.0;
const PLATE: f32 = 824.0;
/// The smallest one can't afford that much of a margin.
const SMALL_PLATE: f32 = 896.0;
/// The middle of the eye in icon.svg.
const EYE: (f32, f32) = (244.4, 233.2);

/// In points; each comes for normal and for fine screens.
const SIZES: [u32; 5] = [16, 32, 128, 256, 512];

/// Write `svg` as an `.icns` file.
pub fn write(svg: &str, to: &Path) -> Result<()> {
    let set = to.with_extension("iconset");
    let _ = fs::remove_dir_all(&set);
    fs::create_dir_all(&set)?;
    for size in SIZES {
        for (px, end) in [(size, ""), (2 * size, "@2x")] {
            let drawing = set.with_extension("svg");
            fs::write(&drawing, on_a_mac(svg, px, size == SIZES[0])?)?;
            let png = set.join(format!("icon_{size}x{size}{end}.png"));
            run("sips", &["-s", "format", "png"], &[&drawing, Path::new("--out"), &png])?;
            fs::remove_file(drawing)?;
        }
    }
    run("iconutil", &["-c", "icns", "-o"], &[to, &set])?;
    Ok(fs::remove_dir_all(set)?)
}

/// In pixels, for the screens that Windows knows. Up to this one they are small.
const WINDOWS_SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];
const WINDOWS_SMALL: u32 = 24;

/// Write `svg` as an `.ico` file: a list of what is in it, then the pictures.
pub fn write_for_windows(svg: &str, to: &Path) -> Result<()> {
    let mut pictures = Vec::new();
    for px in WINDOWS_SIZES {
        let (drawing, png) = (to.with_extension("svg"), to.with_extension("png"));
        fs::write(&drawing, drawn(svg, px, px <= WINDOWS_SMALL, GRID)?)?;
        run("sips", &["-s", "format", "png"], &[&drawing, Path::new("--out"), &png])?;
        pictures.push(fs::read(&png)?);
        fs::remove_file(drawing)?;
        fs::remove_file(png)?;
    }
    let mut ico = Vec::new();
    for x in [0, 1, WINDOWS_SIZES.len() as u16] {
        ico.extend(x.to_le_bytes());
    }
    let mut at = 6 + 16 * pictures.len();
    for (px, png) in WINDOWS_SIZES.iter().zip(&pictures) {
        // 256 is written as 0. One plane of 32 bits.
        ico.extend([*px as u8, *px as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend((at as u32).to_le_bytes());
        at += png.len();
    }
    ico.extend(pictures.concat());
    Ok(fs::write(to, ico)?)
}

/// The drawing `px` pixels wide, with margin and shadow.
fn on_a_mac(svg: &str, px: u32, small: bool) -> Result<String> {
    drawn(svg, px, small, if small { SMALL_PLATE } else { PLATE })
}

fn drawn(svg: &str, px: u32, small: bool, plate: f32) -> Result<String> {
    let inside = svg.split_once('>').and_then(|(_, rest)| rest.rsplit_once("</svg>")).context("icon.svg is no drawing")?.0;
    let head = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{px}\" height=\"{px}\" viewBox=\"0 0 {GRID} {GRID}\">");
    let (margin, scale) = ((GRID - plate) / 2.0, plate / DRAWN);
    let placed = format!("<g transform=\"translate({margin} {margin}) scale({scale})\">");
    if small {
        // The ground, the outer ring, and the eye twice as large.
        let parts: Vec<&str> = inside.split("<path").collect();
        ensure!(parts.len() == 4, "icon.svg has changed: the small icon needs its ground, two rings and an eye");
        let (x, y) = (-EYE.0, -EYE.1);
        return Ok(format!("{head}{placed}{}<path{}<g transform=\"translate({x} {y}) scale(2)\"><path{}</g></g></svg>", parts[0], parts[1], parts[3]));
    }
    if margin == 0.0 {
        return Ok(format!("{head}{placed}{inside}</g></svg>"));
    }
    let shadow = format!(
        "<filter id=\"soft\" x=\"-.2\" y=\"-.2\" width=\"1.4\" height=\"1.4\"><feGaussianBlur stdDeviation=\"12\"/></filter>\
         <rect x=\"{margin}\" y=\"{}\" width=\"{plate}\" height=\"{plate}\" rx=\"184\" fill-opacity=\".35\" filter=\"url(#soft)\"/>",
        margin + 12.0
    );
    Ok(format!("{head}{shadow}{placed}{inside}</g></svg>"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_for_windows_is_whole() {
        let ico = include_bytes!("../../app/innards.ico");
        let number = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(ico[..6], [0, 0, 1, 0, WINDOWS_SIZES.len() as u8, 0]);
        for (i, px) in WINDOWS_SIZES.iter().enumerate() {
            let entry = 6 + 16 * i;
            let png = &ico[number(entry + 12)..][..number(entry + 8)];
            assert!(png.starts_with(b"\x89PNG"));
            assert_eq!(png[16..24], [px.to_be_bytes(), px.to_be_bytes()].concat());
        }
    }

    #[test]
    fn the_icon_of_the_page_fits() {
        let svg = include_str!("../../web/page/icon.svg");
        let (small, large) = (on_a_mac(svg, 16, true).unwrap(), on_a_mac(svg, 1024, false).unwrap());
        assert_eq!((small.matches("<path").count(), large.matches("<path").count()), (2, 3));
        for s in [small, large] {
            assert_eq!(s.matches("<g").count(), s.matches("</g>").count());
            assert!(s.starts_with("<svg") && s.ends_with("</svg>") && s.matches("<svg").count() == 1);
        }
    }
}
