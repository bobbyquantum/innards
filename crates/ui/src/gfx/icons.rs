//! The icon set: line drawings on a 24-unit grid, 1.5 units thick, with round
//! ends. Solid parts are used only for things that sound or happen.
//!
//! Each icon is a tiny drawing program:
//!
//! | op | meaning |
//! |---|---|
//! | `M x y` | start a line |
//! | `L x y …` | lines to |
//! | `C x1 y1 x2 y2 x y` | cubic curve to |
//! | `A cx cy r a0 a1` | arc between angles in degrees, clockwise |
//! | `Z` | close the line |
//! | `O cx cy r` | circle |
//! | `R x y w h r` | rounded rectangle |
//! | `F` / `S` | from here on fill / stroke |

use std::sync::OnceLock;

use crate::color::Color;
use crate::geom::{Rect, Vec2, vec2};
use crate::gfx::paint::{Path, Stroke, SubPath};
use crate::gfx::painter::Painter;

macro_rules! icons {
    ($($name:ident $prog:literal)*) => {
        /// A vector icon; draw it with [`Painter::icon`].
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Icon { $($name),* }

        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$name),*];
            const PROGRAMS: &'static [&'static str] = &[$($prog),*];
            pub fn name(self) -> &'static str {
                match self { $(Icon::$name => stringify!($name)),* }
            }
        }
    };
}

icons! {
    // Transport
    Play "F M 7.5 4.8 L 19 12 7.5 19.2 Z"
    Pause "F R 6.5 5 3.7 14 1 R 13.8 5 3.7 14 1"
    Stop "F R 5.8 5.8 12.4 12.4 1.6"
    Record "F O 12 12 6.4"
    Rewind "M 5 5 L 5 19 F M 19 5.6 L 8.6 12 19 18.4 Z"
    Loop "M 4 11.5 L 4 10.5 A 8 10.5 4 180 270 L 20 6.5 M 17 3.5 L 20 6.5 17 9.5 M 20 12.5 L 20 13.5 A 16 13.5 4 0 90 L 4 17.5 M 7 14.5 L 4 17.5 7 20.5"
    Metronome "M 9.6 3.8 L 14.4 3.8 18.6 20.2 5.4 20.2 Z M 6.7 15.4 L 17.3 15.4 M 12 15.4 L 18.8 6.2"
    CountIn "M 5 17 L 5 7 M 9.7 17 L 9.7 10 M 14.4 17 L 14.4 10 M 19 17 L 19 10 F O 5 4 1.1"
    Follow "M 6.4 5 L 6.4 19 M 10.4 12 L 20 12 M 15.6 7.6 L 20 12 15.6 16.4"
    Clock "O 12 12 8.2 M 12 7.2 L 12 12 15.6 14.2"

    // Track
    Mute "M 4 9.4 L 7.2 9.4 11.6 5.4 11.6 18.6 7.2 14.6 4 14.6 Z M 15.6 9.4 L 20.8 14.6 M 20.8 9.4 L 15.6 14.6"
    Solo "M 10.2 4 L 13.8 4 M 10.2 4 L 5 17.2 M 13.8 4 L 19 17.2 M 5 17.2 C 5 14.6 19 14.6 19 17.2 C 19 20 5 20 5 17.2 Z"
    Arm "O 12 12 8.2 F O 12 12 4.2"
    Headphones "M 4.6 15 L 4.6 12.6 A 12 12.6 7.4 180 360 L 19.4 15 R 3.6 14 4 6.2 1.6 R 16.4 14 4 6.2 1.6"
    Speaker "M 4 9.4 L 7.2 9.4 11.6 5.4 11.6 18.6 7.2 14.6 4 14.6 Z M 14.8 9 A 11.6 12 4.4 -43 43 M 17.6 6.4 A 11.6 12 8.2 -43 43"
    Mic "R 9 3.4 6 11 3 M 5.6 11.4 A 12 11.4 6.4 180 0 M 12 17.8 L 12 20.6 M 8.8 20.6 L 15.2 20.6"
    Eye "M 2.8 12 C 6.2 5 17.8 5 21.2 12 C 17.8 19 6.2 19 2.8 12 Z O 12 12 2.9"
    Lock "R 5 10.4 14 9.8 2 M 8.2 10.4 L 8.2 7.8 A 12 7.8 3.8 180 360 L 15.8 10.4 M 12 14 L 12 16.6"
    Unlock "R 5 10.4 14 9.8 2 M 8.2 10.4 L 8.2 7.8 A 12 7.8 3.8 180 330 M 12 14 L 12 16.6"
    Pin "M 8.4 3.8 L 15.6 3.8 M 10 3.8 L 10 10 C 7.6 11 6.6 12.4 6.6 14.6 L 17.4 14.6 C 17.4 12.4 16.4 11 14 10 L 14 3.8 M 12 14.6 L 12 20.6"
    Power "M 12 3.4 L 12 11 M 16.7 6.6 A 12 12.6 7.6 -52 232"

    // Actions
    Plus "M 12 5 L 12 19 M 5 12 L 19 12"
    Minus "M 5 12 L 19 12"
    Close "M 6.4 6.4 L 17.6 17.6 M 17.6 6.4 L 6.4 17.6"
    Check "M 4.8 12.6 L 9.8 17.6 19.2 7"
    ChevronUp "M 6 15 L 12 9 18 15"
    ChevronDown "M 6 9 L 12 15 18 9"
    ChevronLeft "M 15 6 L 9 12 15 18"
    ChevronRight "M 9 6 L 15 12 9 18"
    More "F O 5.4 12 1.35 O 12 12 1.35 O 18.6 12 1.35"
    Menu "M 4 7 L 20 7 M 4 12 L 20 12 M 4 17 L 20 17"
    Grip "F O 9 6 1.1 O 15 6 1.1 O 9 12 1.1 O 15 12 1.1 O 9 18 1.1 O 15 18 1.1"
    Search "O 10.4 10.4 6.2 M 15 15 L 20.4 20.4"
    Save "M 12 3.8 L 12 14.4 M 7.8 10.4 L 12 14.6 16.2 10.4 M 4.4 15.4 L 4.4 18.2 A 6.4 18.2 2 180 90 L 17.6 20.2 A 17.6 18.2 2 90 0 L 19.6 15.4"
    Export "M 12 14.6 L 12 4.2 M 7.8 8.2 L 12 4 16.2 8.2 M 4.4 15.4 L 4.4 18.2 A 6.4 18.2 2 180 90 L 17.6 20.2 A 17.6 18.2 2 90 0 L 19.6 15.4"
    Install "M 12 3.8 L 12 14.4 M 7.8 10.4 L 12 14.6 16.2 10.4 M 4.6 15.8 L 4.6 19.6 19.4 19.6 19.4 15.8"
    Folder "M 3.4 18 L 3.4 6.8 A 4.9 6.8 1.5 180 270 L 9.4 5.3 11.6 7.8 19.1 7.8 A 19.1 9.3 1.5 270 360 L 20.6 18 A 19.1 18 1.5 0 90 L 4.9 19.5 A 4.9 18 1.5 90 180"
    File "M 13.6 3.6 L 7 3.6 A 7 5.4 1.8 270 180 L 5.2 18.6 A 7 18.6 1.8 180 90 L 17 20.4 A 17 18.6 1.8 90 0 L 18.8 8.8 13.6 3.6 13.6 8.8 18.8 8.8"
    Undo "M 8.2 4.6 L 4 8.8 8.2 13 M 4 8.8 L 14.6 8.8 A 14.6 14 5.2 270 450 L 8.4 19.2"
    Redo "M 15.8 4.6 L 20 8.8 15.8 13 M 20 8.8 L 9.4 8.8 A 9.4 14 5.2 270 90 L 15.6 19.2"
    Cut "O 6.2 6.6 2.6 O 6.2 17.4 2.6 M 8.4 8.2 L 20 17.6 M 8.4 15.8 L 20 6.4"
    Copy "R 8.6 8.6 11.6 11.6 2 M 15.4 5.6 A 13.4 5.8 2 -6 -90 L 5.8 3.8 A 5.8 5.8 2 270 180 L 3.8 13.4 A 5.8 13.4 2 180 96"
    Paste "R 5 5 14 15.6 2 R 9 3 6 4 1.2 M 9 12 L 15 12 M 9 15.8 L 13 15.8"
    Trash "M 4.6 6.8 L 19.4 6.8 M 9 6.6 L 9.6 4 14.4 4 15 6.6 M 6.4 6.8 L 7.4 20 16.6 20 17.6 6.8 M 10.2 10.6 L 10.5 16.4 M 13.8 10.6 L 13.5 16.4"
    Duplicate "R 8.6 8.6 11.6 11.6 2 M 15.4 5.6 A 13.4 5.8 2 -6 -90 L 5.8 3.8 A 5.8 5.8 2 270 180 L 3.8 13.4 A 5.8 13.4 2 180 96 M 14.4 11.8 L 14.4 17 M 11.8 14.4 L 17 14.4"
    Settings "O 12 12 3 M 12 3.4 L 12 6 M 12 18 L 12 20.6 M 3.4 12 L 6 12 M 18 12 L 20.6 12 M 5.9 5.9 L 7.8 7.8 M 16.2 16.2 L 18.1 18.1 M 5.9 18.1 L 7.8 16.2 M 16.2 7.8 L 18.1 5.9"
    Home "M 3.6 11.4 L 12 4 20.4 11.4 M 6 9.4 L 6 19.8 18 19.8 18 9.4 M 9.8 19.8 L 9.8 14 14.2 14 14.2 19.8"
    Arrangement "R 3.4 4.6 10 3.8 1.2 R 9.6 10.1 11 3.8 1.2 R 5.4 15.6 8 3.8 1.2"
    Info "O 12 12 8.2 M 12 11.2 L 12 16 F O 12 8 1.05"
    Warning "M 12 4.2 L 21 19.6 3 19.6 Z M 12 10 L 12 14 F O 12 16.9 0.95"

    // Tools
    Pointer "M 6 3.6 L 18.6 11.8 12.7 13.2 9.4 18.8 Z"
    Pencil "M 4.4 19.6 L 5.4 15 16 4.4 19.6 8 9 18.6 Z M 13.4 7 L 17 10.6"
    Eraser "M 9.2 19.6 L 4.4 14.8 14.6 4.6 20.4 10.4 11.2 19.6 M 9.4 9.8 L 15.2 15.6 M 9.2 19.6 L 20 19.6"
    Scissors "M 12 3.4 L 12 8 M 12 11 L 12 13 M 12 16 L 12 20.6 M 4 7 L 8.6 7 M 4 17 L 8.6 17 M 4 7 L 4 17 M 20 7 L 15.4 7 M 20 17 L 15.4 17 M 20 7 L 20 17"
    Magnet "M 5 4 L 5 12 A 12 12 7 180 0 L 19 4 14.8 4 14.8 12 A 12 12 2.8 0 180 L 9.2 4 5 4 M 5 8 L 9.2 8 M 14.8 8 L 19 8"
    ZoomIn "O 10.4 10.4 6.2 M 15 15 L 20.4 20.4 M 10.4 7.8 L 10.4 13 M 7.8 10.4 L 13 10.4"
    ZoomOut "O 10.4 10.4 6.2 M 15 15 L 20.4 20.4 M 7.8 10.4 L 13 10.4"
    Fit "M 4 8.6 L 4 4 8.6 4 M 15.4 4 L 20 4 20 8.6 M 20 15.4 L 20 20 15.4 20 M 8.6 20 L 4 20 4 15.4 R 8.6 8.6 6.8 6.8 1"
    Hand "M 7.6 12.6 L 7.6 6.8 A 9 6.8 1.4 180 360 L 10.4 11 M 10.4 6.8 L 10.4 5 A 11.8 5 1.4 180 360 L 13.2 11 M 13.2 5.8 A 14.6 5.8 1.4 180 360 L 16 11.6 M 16 8 A 17.4 8 1.4 180 360 L 18.8 14.4 A 13 14.4 5.8 0 90 L 11.6 20.2 C 8.6 20.2 7.4 18.4 4.8 13.6 C 4 12.2 6 10.8 7.6 12.6"

    // Instruments and parts
    Piano "R 3.6 5 16.8 14 1.6 M 9.2 12.6 L 9.2 19 M 14.8 12.6 L 14.8 19 F R 7.7 5 3 7.8 0.6 R 13.3 5 3 7.8 0.6"
    Pads "R 4 4 6.8 6.8 1.4 R 13.2 4 6.8 6.8 1.4 R 4 13.2 6.8 6.8 1.4 F R 13.2 13.2 6.8 6.8 1.4"
    Drum "M 4 9 C 4 5.4 20 5.4 20 9 C 20 12.6 4 12.6 4 9 Z M 4 9 L 4 16 C 4 19.6 20 19.6 20 16 L 20 9 M 20.6 3.4 L 13.4 8.4"
    Waveform "M 3.6 10.8 L 3.6 13.2 M 7 7.6 L 7 16.4 M 10.4 4 L 10.4 20 M 13.8 8.6 L 13.8 15.4 M 17.2 6 L 17.2 18 M 20.6 10.4 L 20.6 13.6"
    Sine "M 3 12 C 5.4 3.4 8.6 3.4 12 12 C 15.4 20.6 18.6 20.6 21 12"
    Saw "M 3 17 L 10.5 7 10.5 17 18 7 18 17 21 13"
    Square "M 3 16.8 L 6.4 16.8 6.4 7.2 12 7.2 12 16.8 17.6 16.8 17.6 7.2 21 7.2"
    Noise "M 3 12 L 5 8.6 6.6 15.4 8.2 5.2 10.2 18 12 9.4 13.4 14 15.2 4.8 17 17 18.8 9.8 21 12.6"
    Synth "R 3 6 18 12 1.6 M 3 12.4 L 21 12.4 M 9 12.4 L 9 18 M 15 12.4 L 15 18 F O 7 9.2 1.1 O 12 9.2 1.1 O 17 9.2 1.1"
    Bass "M 6.4 10.6 C 5 6.2 8.4 3.8 11.6 4 C 15.6 4.2 17 7.4 16.2 10.8 C 15.2 15 11 18.4 6 20.6 F O 7.6 10 1.9 O 20 7.2 1.2 O 20 12.2 1.2"
    Guitar "M 14 9.8 C 12.4 7.4 9.4 8.2 9 10.8 C 8.8 12.2 7.8 12.6 6.4 13 C 2.8 14 2.4 17.6 4.4 19.6 C 6.4 21.6 10 21.2 11 17.6 C 11.4 16.2 11.8 15.2 13.2 15 C 15.8 14.6 16.6 11.6 14 9.8 M 10.2 13.8 L 19.6 4.4 M 18 3.4 L 20.6 6 F O 8 16 1.3"
    Strings "M 9.6 8 C 7.6 6.6 5.2 8 5.6 10.4 C 5.8 11.6 6.6 12 6.2 13 C 5.8 14 4 14.4 4 17 C 4 19.6 6.2 20.8 8.6 20.8 C 11 20.8 13.2 19.6 13.2 17 C 13.2 14.4 11.4 14 11 13 C 10.6 12 11.4 11.6 11.6 10.4 C 12 8 10.6 7.2 9.6 8 M 8.6 13.4 L 8.6 3 M 20.4 3.6 L 14.8 20.4"
    Brass "M 3 10.4 L 12.6 10.4 C 16 10.4 18.6 8.4 20.6 5 L 20.6 17 C 18.6 13.6 16 11.8 12.6 11.8 M 6.6 10.4 L 6.6 14.6 A 9 14.6 2.4 180 90 L 11.6 17 A 11.6 14.6 2.4 90 0 L 14 11.8 M 7.8 10.4 L 7.8 7 M 10.2 10.4 L 10.2 7 M 12.6 10.4 L 12.6 7"
    Winds "M 3.2 17.6 L 17.6 3.2 20.8 6.4 6.4 20.8 Z F O 8.6 15.4 1 O 11.4 12.6 1 O 14.2 9.8 1"
    Mallets "R 3.4 4.6 4.4 14.8 1.2 R 9.8 6.6 4.4 10.8 1.2 R 16.2 8.6 4.4 6.8 1.2"
    Bell "M 12 3.4 L 12 5.4 M 5 17.4 C 7.2 15.4 6.6 12.6 7 10.4 C 7.6 7 9.6 5.4 12 5.4 C 14.4 5.4 16.4 7 17 10.4 C 17.4 12.6 16.8 15.4 19 17.4 Z F O 12 19.8 1.5"
    Sampler "R 3.4 5 17.2 14 1.8 M 6.6 12 L 6.6 12.2 M 9.2 9.8 L 9.2 14.2 M 11.9 8.2 L 11.9 15.8 M 14.7 10.2 L 14.7 13.8 M 17.4 11.4 L 17.4 12.6"
    Voice "M 3 9 C 5.4 7.4 6.8 6.6 7.8 7.4 C 8.6 8 9.4 8 10.2 7.4 C 11.2 6.6 12.6 7.4 15 9 M 3 9 C 4.6 13.6 6.6 15.6 9 15.6 C 11.4 15.6 13.4 13.6 15 9 M 3 9 C 7 10.6 11 10.6 15 9 M 17.6 8.4 L 17.6 13 M 20.6 6 L 20.6 15.4"
    Organ "M 12 20 C 6 15.8 3.4 12.6 3.4 9.2 C 3.4 4.4 9.6 3.2 12 7.6 C 14.4 3.2 20.6 4.4 20.6 9.2 C 20.6 12.6 18 15.8 12 20 Z M 6.6 11.4 L 9.6 11.4 11 8.8 13 14 14.4 11.4 17.4 11.4"
    Circuit "M 2.6 12 L 6 12 7.2 8.4 9.6 15.6 12 8.4 14.4 15.6 16.8 8.4 18 12 21.4 12"
    Capacitor "M 2.8 12 L 10 12 M 10 5.6 L 10 18.4 M 14 5.6 L 14 18.4 M 14 12 L 21.2 12"
    Diode "M 2.8 12 L 8 12 M 8 6.4 L 8 17.6 16 12 Z M 16 6.4 L 16 17.6 M 16 12 L 21.2 12"
    Ground "M 12 3.6 L 12 12 M 5 12 L 19 12 M 8 15.6 L 16 15.6 M 10.8 19.2 L 13.2 19.2"
    Chip "R 6.6 6.6 10.8 10.8 1.4 M 9.6 6.6 L 9.6 3.4 M 14.4 6.6 L 14.4 3.4 M 9.6 17.4 L 9.6 20.6 M 14.4 17.4 L 14.4 20.6 M 6.6 9.6 L 3.4 9.6 M 6.6 14.4 L 3.4 14.4 M 17.4 9.6 L 20.6 9.6 M 17.4 14.4 L 20.6 14.4"
    Plug "M 8.8 3.6 L 8.8 7.6 M 15.2 3.6 L 15.2 7.6 M 6 7.6 L 18 7.6 M 7 7.6 L 7 11 A 12 11 5 180 0 L 17 7.6 M 12 16 L 12 20.6"
    Jack "O 12 12 8.2 O 12 12 3.2"
    Cable "O 5.2 6 2.2 O 18.8 18 2.2 M 7.4 6 C 17 6 7 18 16.6 18"
    Knob "M 6.6 18.6 A 12 12.6 8 132 408 M 12 12.6 L 16 7.8"
    Fader "M 12 3.6 L 12 7.4 M 12 13 L 12 20.4 R 7.4 7.4 9.2 5.6 1.2 M 10 10.2 L 14 10.2"
    Mixer "M 5.4 3.8 L 5.4 11.2 M 5.4 15.6 L 5.4 20.2 M 12 3.8 L 12 5.6 M 12 10 L 12 20.2 M 18.6 3.8 L 18.6 13.2 M 18.6 17.6 L 18.6 20.2 R 3.2 11.2 4.4 4.4 1 R 9.8 5.6 4.4 4.4 1 R 16.4 13.2 4.4 4.4 1"
    Fx "M 3 12 L 6.4 12 M 17.6 12 L 21 12 M 12 5 L 13.7 10.3 19 12 13.7 13.7 12 19 10.3 13.7 5 12 10.3 10.3 Z"
    Envelope "M 3 19 L 7.4 5.4 11 12 16.4 12 21 19"
    Automation "M 4.8 17.4 C 9.4 17.4 8 7 12.6 7 C 15.4 7 15.8 11.4 18.6 11.4 F O 4.2 17.4 1.9 O 12.6 7 1.9 O 19.4 11.4 1.9"
    Steps "M 3 18 L 7.5 18 7.5 13 12 13 12 7 16.5 7 16.5 15 21 15"
    Note "M 9.4 17 L 9.4 4.8 18.6 3.6 18.6 15.2 F O 7 17.2 2.6 O 16.2 15.4 2.6"
    Marker "M 6 20.4 L 6 4 18.4 4 15 8.4 18.4 12.8 6 12.8"
    Tempo "M 4.4 16.4 A 12 15.4 8 172 368 M 12 15.4 L 16 9.8 F O 12 15.4 1.3"

    // Moving between depths
    XRay "M 4 8 L 4 4 8 4 M 16 4 L 20 4 20 8 M 20 16 L 20 20 16 20 M 8 20 L 4 20 4 16 M 12 7 L 12 17 M 8.6 9 L 15.4 9 M 8 12 L 16 12 M 9.2 15 L 14.8 15"
    DiveIn "M 4 9 L 4 4 9 4 M 20 15 L 20 20 15 20 M 7.6 7.6 L 15.6 15.6 M 15.6 9.4 L 15.6 15.6 9.4 15.6"
    Surface "M 4 15 L 4 20 9 20 M 20 9 L 20 4 15 4 M 8.4 15.6 L 16 8 M 9.8 8 L 16 8 16 14.2"
    Layers "M 12 4 L 20.6 8.6 12 13.2 3.4 8.6 Z M 3.4 12.4 L 12 17 20.6 12.4 M 3.4 16 L 12 20.6 20.6 16"
    Link "M 10 14 A 12.6 11.4 3.7 135 135 M 10.4 13.6 C 8.8 12 8.8 9.8 10.4 8.2 L 13.6 5 C 17.4 1.6 22.4 6.6 19 10.4 L 16.8 12.6 M 13.6 10.4 C 15.2 12 15.2 14.2 13.6 15.8 L 10.4 19 C 6.6 22.4 1.6 17.4 5 13.6 L 7.2 11.4"
    Rotate "M 18.6 15 A 12 12.6 7 20 330 M 18.7 4.6 L 18.2 9.2 13.7 8.6"
    Mirror "M 12 4 L 12 20 M 9 7 L 9 17 3.4 17 Z M 15 7 L 15 17 20.6 17 Z"
    Keyboard "R 2.8 6 18.4 12 1.8 M 6.4 9.8 L 6.5 9.8 M 10.1 9.8 L 10.2 9.8 M 13.8 9.8 L 13.9 9.8 M 17.5 9.8 L 17.6 9.8 M 8 14.2 L 16 14.2"
    Star "M 12 3.8 L 14.5 9.1 20.3 9.8 16 13.8 17.2 19.6 12 16.7 6.8 19.6 8 13.8 3.7 9.8 9.5 9.1 Z"
    StarFilled "F M 12 3.8 L 14.5 9.1 20.3 9.8 16 13.8 17.2 19.6 12 16.7 6.8 19.6 8 13.8 3.7 9.8 9.5 9.1 Z"
    Tag "M 4 4.8 L 11.6 4 20.4 12.8 12.8 20.4 4 11.6 Z O 8.6 8.6 1.3"
    Dice "R 4 4 16 16 3 F O 8.6 8.6 1.35 O 15.4 8.6 1.35 O 12 12 1.35 O 8.6 15.4 1.35 O 15.4 15.4 1.35"
    Command "M 9 9 L 9 6.2 A 6.4 6.2 2.6 360 90 L 17.6 8.8 A 17.6 6.2 2.6 90 -180 L 15 17.8 A 17.6 17.8 2.6 180 -90 L 6.4 15.2 A 6.4 17.8 2.6 270 0 L 9 9"
}

struct Part {
    sub: SubPath,
    filled: bool,
}

fn compile(program: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut path = Path::new();
    let mut filled = false;
    let mut words = program.split_whitespace().peekable();
    let flush = |path: &mut Path, filled: bool, parts: &mut Vec<Part>| {
        // Fine enough for icons shown at about 100 pixels.
        let subs = std::mem::take(path).flatten(4.0);
        parts.extend(subs.into_iter().map(|sub| Part { sub, filled }));
    };
    while let Some(op) = words.next() {
        let mut n = Vec::new();
        while let Some(v) = words.peek().and_then(|w| w.parse::<f32>().ok()) {
            n.push(v);
            words.next();
        }
        match (op, n.as_slice()) {
            ("M", [x, y]) => {
                path.move_to((*x, *y));
            }
            ("L", points) => {
                for p in points.chunks_exact(2) {
                    path.line_to((p[0], p[1]));
                }
            }
            ("C", [a, b, c, d, x, y]) => {
                path.cubic_to((*a, *b), (*c, *d), (*x, *y));
            }
            ("A", [x, y, r, a0, a1]) => {
                path.arc((*x, *y), *r, a0.to_radians(), a1.to_radians());
            }
            ("O", [x, y, r]) => {
                path.move_to((x + r, *y));
                path.arc((*x, *y), *r, 0.0, std::f32::consts::TAU).close();
            }
            ("R", [x, y, w, h, r]) => {
                let quarter = std::f32::consts::FRAC_PI_2;
                path.move_to((x + r, *y));
                let corners = [
                    (x + w - r, y + r),
                    (x + w - r, y + h - r),
                    (x + r, y + h - r),
                    (x + r, y + r),
                ];
                for (i, c) in corners.into_iter().enumerate() {
                    let a = (i as f32 - 1.0) * quarter;
                    path.arc(c, *r, a, a + quarter);
                }
                path.close();
            }
            ("Z", []) => {
                path.close();
            }
            ("F" | "S", []) => {
                flush(&mut path, filled, &mut parts);
                filled = op == "F";
            }
            _ => panic!("bad icon op {op} {n:?} in {program}"),
        }
    }
    flush(&mut path, filled, &mut parts);
    parts
}

fn parts(icon: Icon) -> &'static [Part] {
    static CACHE: OnceLock<Vec<Vec<Part>>> = OnceLock::new();
    &CACHE.get_or_init(|| Icon::PROGRAMS.iter().map(|p| compile(p)).collect())[icon as usize]
}

impl Painter {
    /// Draw an icon centred on `center`, `size` pixels square (16 is the
    /// usual size in controls). Lines stay about 1.25 px thick when small.
    pub fn icon(&mut self, icon: Icon, center: Vec2, size: f32, color: Color) {
        let width = (size / 24.0 * 1.5).max(1.25f32.min(size / 11.0));
        self.icon_weight(icon, center, size, width, color);
    }

    /// Like [`Painter::icon`] with an explicit line width.
    pub fn icon_weight(&mut self, icon: Icon, center: Vec2, size: f32, width: f32, color: Color) {
        let k = size / 24.0;
        let at = |p: Vec2| center + (p - vec2(12.0, 12.0)) * k;
        let mut pts = Vec::new();
        for part in parts(icon) {
            pts.clear();
            pts.extend(part.sub.points.iter().map(|p| at(*p)));
            if part.filled {
                self.rounded_polygon(&pts, 0.35 * k, color);
            } else if part.sub.closed {
                self.closed_polyline(&pts, Stroke::new(width, color));
            } else {
                self.polyline(&pts, Stroke::new(width, color));
            }
        }
    }

    /// Icon centred in a rectangle.
    pub fn icon_in(&mut self, icon: Icon, r: Rect, size: f32, color: Color) {
        self.icon(icon, r.center(), size, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_compiles_inside_its_grid() {
        for icon in Icon::ALL {
            let parts = parts(*icon);
            assert!(!parts.is_empty(), "{icon:?}");
            for p in parts.iter().flat_map(|p| &p.sub.points) {
                let inside = |v: f32| (1.5..=22.5).contains(&v);
                assert!(inside(p.x) && inside(p.y), "{icon:?} {p:?}");
            }
        }
    }
}
