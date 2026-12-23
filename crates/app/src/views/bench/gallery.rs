//! Stock circuits to start from.

use std::sync::Arc;

use innards_circuit::stock::{self, StockCircuit};
use innards_ui::theme;
use innards_ui::widgets::ScrollArea;
use innards_ui::{Align, Cursor, Rect, Sense, Ui, Vec2, vec2};

use crate::parts::schematic::{self, Detail};

pub const SIZE: Vec2 = Vec2 { x: 880.0, y: 620.0 };

/// What to do with the chosen circuit.
pub enum Choice {
    Replace(StockCircuit),
    /// Next to what is there.
    Add(StockCircuit),
}

#[derive(Default)]
pub struct Gallery {
    pub open: bool,
    all: Option<Arc<Vec<StockCircuit>>>,
}

impl Gallery {
    pub fn show(&mut self, ui: &mut Ui) -> Option<Choice> {
        let mut open = self.open;
        let all = self.open.then(|| self.all.get_or_insert_with(|| Arc::new(stock::all())).clone());
        let window = ui.window();
        let size = vec2(SIZE.x.min(window.w - 80.0), SIZE.y.min(window.h - 80.0));
        let choice = ui.modal("Stock circuits", size, &mut open, |ui, mut r| {
            let line = r.take_top(20.0);
            let text = "Click one to put it in place of this circuit. Hold ⌥ to add it beside. Cables stay plugged in, and undo brings everything back.";
            ui.p.text_in(line, Align::Left, &ui.hands(text), &theme::small());
            r.skip_top(8.0);
            all.map(|all| cards(ui, r, &all)).unwrap_or_default()
        });
        self.open = open;
        let choice = choice.flatten();
        if choice.is_some() {
            self.open = false;
            ui.close_all_popups();
        }
        choice
    }
}

fn cards(ui: &mut Ui, r: Rect, all: &[StockCircuit]) -> Option<Choice> {
    let mut choice = None;
    ScrollArea::new("stock").show(ui, r, |ui, area| {
        let (top, width) = (area.y, r.w - 12.0);
        let mut y = top;
        let columns = ((width / 200.0) as usize).max(1);
        let visible = ui.p.clip_bounds();
        for group in all.chunk_by(|a, b| a.category == b.category) {
            let head = innards_ui::rect(area.x, y, width, 28.0);
            ui.p.text_in(head, Align::Left, group[0].category, &theme::strong());
            y += 30.0;
            let rows = group.len().div_ceil(columns);
            let block = innards_ui::rect(area.x, y, width, rows as f32 * 148.0);
            for (i, s) in group.iter().enumerate() {
                let r = block.grid(columns, rows, 12.0, i);
                if r.intersects(visible) && card(ui, r, s) {
                    choice = Some(if ui.mods().alt { Choice::Add(s.clone()) } else { Choice::Replace(s.clone()) });
                }
            }
            y += block.h + 12.0;
        }
        vec2(width, y - top)
    });
    choice
}

fn card(ui: &mut Ui, r: Rect, s: &StockCircuit) -> bool {
    let id = ui.id(s.key);
    let resp = ui.interact(id, r, Sense::CLICK);
    ui.name(&format!("stock {}", s.key), r);
    let lit = ui.animate_bool(id, resp.hovered);
    if resp.hovered {
        ui.set_cursor(Cursor::Pointer);
    }
    ui.p.fill(r, theme::R_PLATE, theme::FILM.mix(theme::PLATE_HI, 0.35 + 0.5 * lit));
    ui.p.stroke(r, theme::R_PLATE, ui.p.hair(), theme::EDGE.mix(theme::BONE_DIM, lit));
    let mut inner = r.inset(10.0);
    let title = inner.take_bottom(18.0);
    let name = crate::parts::sentence(s.title);
    ui.p.text_in(title, Align::Left, &name, &theme::body());
    inner.take_bottom(4.0);
    ui.scope(s.key, |ui| schematic::draw(ui, &s.circuit, inner, None, Detail::Sketch));
    if !s.circuit.blurb.is_empty() {
        ui.tooltip(&resp, || innards_ui::Tip::new(name).text(s.circuit.blurb.clone()));
    }
    resp.clicked
}
