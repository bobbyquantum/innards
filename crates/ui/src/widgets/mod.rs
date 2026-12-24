//! Controls. Each is a small builder that ends in `.show(ui, rect, …)`.

mod button;
mod curve;
mod depth;
mod dial;
mod knob;
mod menu;
mod meter;
mod misc;
mod palette;
mod piano;
mod scope;
mod scroll;
mod slider;
mod text_area;
mod text_edit;
mod text_field;
mod values;

/// With a capital first letter.
pub fn sentence(text: &str) -> String {
    let mut c = text.chars();
    c.next()
        .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

pub use button::{Button, CHIP_H, Chip, ChipResponse, Label, Segmented, Switch, Tabs};
pub use curve::{
    Adsr, AdsrEditor, CurveEditor, CurvePoint, StepBars, bend, curve_value, draw_curve,
    step_numbers,
};
pub use depth::{Depth, Dive, Diver, RAIL_W, Rail, TILE_H, beneath, breadcrumbs, depth_rail, rail_tile};
pub use dial::Dial;
pub use knob::Knob;
pub use menu::{Dropdown, Menu, MenuRow};
pub use meter::{Level, Meter, to_db};
pub use misc::{HuePicker, ListRow, RowResponse, empty_state, panel, progress, section};
pub use palette::{Palette, PaletteItem, by_another_name, fuzzy};
pub use piano::{KeyPlay, Piano, PianoResponse, is_black, note_name};
pub use scope::{SpectrumView, caption, playhead, scope, scope_grid, spectrum, trigger};
pub use scroll::{Axis, Canvas, ScrollArea, list, splitter};
pub use slider::{Fader, NumberField, RangeSlider, Slider, XyPad, value_flag};
pub use text_area::TextArea;
pub use text_field::{TextField, TextResponse, TextStatus};
pub use values::{DB_SILENCE, Unit, ValueRange};
