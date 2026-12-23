//! The stock synthesizers.

use crate::DeviceDef;

mod chip;
mod drawbar;
mod glass;
mod haze;
mod kindred;
pub mod parts;
mod prism;
mod silk;
mod squelch;
mod subline;
mod tangle;

#[cfg(test)]
mod tests;

pub const DEVICES: &[DeviceDef] = &[
    prism::DEF,
    haze::DEF,
    glass::DEF,
    subline::DEF,
    squelch::DEF,
    drawbar::DEF,
    chip::DEF,
    tangle::DEF,
    silk::DEF,
    kindred::DEF,
];
