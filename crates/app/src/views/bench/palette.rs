//! The drawer of parts on the left.

use innards_circuit::PartKind;
use innards_circuit::model::{BjtKind, DiodeKind, Taper, TriodeKind};
use innards_ui::theme;
use innards_ui::{Align, Cursor, Rect, Sense, Tip, Ui, widgets};

use super::explain;
use crate::parts::schematic::symbols;

pub const WIDTH: f32 = 122.0;

/// Parts in groups, with values that suit most places.
fn drawer() -> [(&'static str, Vec<(&'static str, PartKind)>); 4] {
    use PartKind::*;
    let pot = Pot { ohms: 100e3, taper: Taper::Linear, set: 0.5 };
    [
        ("Basics", vec![
            ("Resistor", Resistor(10e3)),
            ("Capacitor", Capacitor(100e-9)),
            ("Pot", pot),
            ("Variable", Rheostat { ohms: 100e3, taper: Taper::Linear, set: 0.5 }),
            ("Coil", Inductor(100e-3)),
            ("Transf.", Transformer { ratio: 1.0 }),
        ]),
        ("Diodes, light", vec![("Diode", Diode(DiodeKind::Silicon)), ("LED", Diode(DiodeKind::RedLed)), ("Opto", Opto { dark: 10e6, lit: 1e3, fall: 0.2 })]),
        ("Amplify", vec![
            ("NPN", Npn(BjtKind::Silicon)),
            ("PNP", Pnp(BjtKind::Silicon)),
            ("JFET", Njf),
            ("MOSFET", Nmos),
            ("Valve", Triode(TriodeKind::HighMu)),
            ("Op-amp", OpAmp { rail: 9.0 }),
            ("OTA", Ota { gm: 1e-3, imax: 5e-4 }),
        ]),
        ("Power, signal", vec![
            ("Ground", Ground),
            ("Supply", Rail(9.0)),
            ("Battery", Battery(9.0)),
            ("Input", Input { volts: 1.0, ohms: 1e3 }),
            ("Output", Output { gain: 1.0, ac: true }),
        ]),
    ]
}

/// A part taken from the drawer; `dropped` if it was dragged out and let go
/// somewhere else.
pub struct Taken {
    pub kind: PartKind,
    pub dropped: bool,
}

pub fn show(ui: &mut Ui, r: Rect, placing: Option<&PartKind>) -> Option<Taken> {
    let hair = ui.p.hair();
    ui.p.fill(r, 0.0, theme::PLATE.alpha(0.72));
    ui.p.vline(r.right(), r.y, r.bottom(), hair, theme::EDGE);
    let mut taken = None;
    widgets::ScrollArea::new("parts").show(ui, r, |ui, mut a| {
        let top = a.y;
        // As tall as it takes; the area scrolls.
        a.h = f32::MAX;
        a.skip_top(8.0);
        for (title, parts) in drawer() {
            let head = a.take_top(20.0).inset_xy(10.0, 0.0);
            ui.p.text_in(head, Align::Left, title, &theme::small());
            let rows = parts.len().div_ceil(2);
            let block = a.take_top(rows as f32 * 48.0).inset_xy(6.0, 0.0);
            for (i, (name, kind)) in parts.into_iter().enumerate() {
                let cell = block.grid(2, rows, 4.0, i);
                if let Some(t) = cell_button(ui, cell, name, kind, placing) {
                    taken = Some(t);
                }
            }
            a.skip_top(8.0);
        }
        innards_ui::vec2(r.w, a.y - top)
    });
    taken
}

fn cell_button(ui: &mut Ui, r: Rect, name: &str, kind: PartKind, placing: Option<&PartKind>) -> Option<Taken> {
    let id = ui.id(name);
    let resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG);
    ui.name(&format!("part {name}"), r);
    let on = placing == Some(&kind);
    let lit = ui.animate_bool(id, resp.hovered || on);
    if resp.hovered {
        ui.set_cursor(Cursor::Grab);
    }
    let body = theme::PLATE_HI.alpha(0.35 + 0.65 * lit);
    ui.p.fill(r, theme::R_CONTROL, if on { theme::DYE.alpha(0.18) } else { body });
    if on {
        ui.p.stroke(r, theme::R_CONTROL, 1.0, theme::DYE);
    }
    let mut inner = r.inset(3.0);
    let text = inner.take_bottom(12.0);
    let ink = theme::BONE_DIM.mix(theme::BONE, lit);
    symbols::icon(&mut ui.p, &kind, inner.inset_xy(4.0, 2.0), ink);
    ui.p.text_in(text, Align::Center, name, &theme::small().size(theme::T_TINY).color(ink));
    ui.tooltip(&resp, || {
        let how = "Click, then click where it goes, or drag it there.";
        Tip::new(explain::name(&kind)).text(format!("{} {how}", explain::purpose(&kind)))
    });
    (resp.clicked || resp.drag_started || resp.drag_stopped).then_some(Taken { kind, dropped: resp.drag_stopped })
}
