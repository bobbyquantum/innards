//! The card in the corner: what the part is, its values, and what it is
//! doing at this moment.

use innards_circuit::PartKind;
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{Button, Dropdown, Knob, TextField, TextStatus, ValueRange};
use innards_ui::{Align, Icon, Rect, Sense, Tip, Transform, Ui, rect};

use super::explain;
use super::node::Source;
use crate::parts::schematic::value::{self, reading};
use crate::parts::schematic::{Board, Moment, board, symbols, warmth};

pub const WIDTH: f32 = 252.0;

/// What to change.
pub enum Ask {
    Kind(PartKind),
    Rename(String),
    /// Turn the pot; `done` on release.
    Turn { to: f32, done: bool },
    AddKnob,
}

pub struct Card<'a> {
    pub board: &'a Board,
    pub now: Option<&'a Moment>,
    pub part: usize,
    pub source: Option<&'a Source>,
    pub hue: Hue,
    /// Selected, not just under the pointer: shows controls.
    pub fixed: bool,
}

#[derive(Default)]
struct Draft {
    /// Text being typed.
    name: Option<String>,
    /// And which of the values it is.
    value: Option<(usize, String)>,
    of: u32,
}

impl Card<'_> {
    /// Draws the card in the corner of `stage` where it hides the least;
    /// `view` leads from the board to the screen. Returns what was asked for.
    pub fn show(&self, ui: &mut Ui, stage: Rect, view: Transform) -> Option<Ask> {
        let id = ui.id("card");
        let part = &self.board.circuit.parts[self.part];
        let k = &part.kind;
        let sentence = self.sentence();
        let style = theme::small().size(12.0).color(theme::BONE);
        // Room for three lines, so that the card keeps still as they change.
        let words = ui.p.paragraph_height(WIDTH - 24.0, &sentence, &style).max(3.0 * ui.p.line_height(&style));
        let values = value::values(k).len();
        let models = explain::models(k);
        let is_pot = part.is_control();
        let controls = if self.fixed {
            (values as f32 + (!models.is_empty()) as i32 as f32) * 34.0 + if is_pot { 92.0 } else { 0.0 }
        } else {
            0.0
        };
        let readings = if self.now.is_some() && !matches!(k, PartKind::Ground) { 40.0 } else { 0.0 };
        let h = 12.0 + 34.0 + 6.0 + controls + readings + words + 14.0;
        let r = self.corner(stage.inset(12.0), h, view);
        ui.interact(id, r, Sense::BLOCK | Sense::SCROLL);
        ui.name("card", r);
        ui.p.frosted(r, theme::R_PLATE, theme::PLATE.alpha(0.86), theme::EDGE);
        let mut inner = r.inset(12.0);
        let mut ask = None;

        let mut head = inner.take_top(34.0);
        let picture = head.take_left(40.0);
        symbols::icon(&mut ui.p, k, picture, theme::BONE);
        head.skip_left(10.0);
        let (top, bottom) = head.split_y(0.55, 0.0);
        let named = !part.label.is_empty();
        if self.fixed && named {
            ask = self.name(ui, top.inset_xy(0.0, -2.0)).or(ask);
        } else {
            let title = if named { part.label.as_str() } else { explain::name(k) };
            ui.p.text_in(top, Align::Left, title, &theme::strong());
        }
        let what = if named { explain::name(k).to_string() } else { value::text(k) };
        // The name is what makes a gang, so another one takes a pot out of it.
        let gang = self.board.circuit.parts.iter().filter(|p| is_pot && named && p.is_control() && p.label == part.label).count();
        let what = if gang > 1 { format!("{what}, {gang} turn as one") } else { what };
        ui.p.text_in(bottom, Align::Left, &what, &theme::small());
        if gang > 1 {
            let resp = ui.interact(ui.id("gang"), bottom, Sense::HOVER);
            let tip = "Pots of the same name turn together, by one knob. Give this one another name to turn it by itself.";
            ui.tooltip(&resp, || Tip::new("Ganged").text(tip));
        }
        inner.skip_top(6.0);

        if self.fixed {
            for i in 0..values {
                let row = inner.take_top(28.0);
                inner.skip_top(6.0);
                ask = self.value(ui, i, row).or(ask);
            }
            if !models.is_empty() {
                let row = inner.take_top(28.0);
                inner.skip_top(6.0);
                let names: Vec<&str> = models.iter().map(|m| m.0).collect();
                let mut chosen = models.iter().position(|m| m.1 == *k).unwrap_or(0);
                let label = if is_pot { "Taper" } else { "Model" };
                if Dropdown::new(label).show(ui, row, &mut chosen, &names).changed() {
                    ask = Some(Ask::Kind(models[chosen].1.clone()));
                }
            }
            if is_pot {
                ask = self.pot(ui, inner.take_top(92.0)).or(ask);
            }
        }
        if readings > 0.0 {
            self.readings(ui, inner.take_top(readings));
        }
        ui.p.paragraph(inner, Align::Left, &sentence, &style);
        ask
    }

    /// Top right, unless the circuit is less in the way elsewhere.
    fn corner(&self, stage: Rect, h: f32, view: Transform) -> Rect {
        let right = stage.right() - WIDTH;
        // Above the colour scale and the warnings.
        let low = stage.bottom() - 34.0 - h;
        let parts = &self.board.circuit.parts;
        let hidden = |r: &Rect| {
            let bodies = parts.iter().enumerate().filter(|(_, p)| r.intersects(view.apply_rect(board::body(p))));
            let bodies: usize = bodies.map(|(i, _)| if i == self.part { 20 } else { 3 }).sum();
            let corners = self.board.branches.iter().flat_map(|b| &b.points).filter(|p| r.contains(view.apply(**p)));
            bodies + corners.count()
        };
        let corners = [(right, stage.y), (stage.x, stage.y), (right, low), (stage.x, low)];
        let corners = corners.into_iter().filter(|c| c.1 >= stage.y).map(|(x, y)| rect(x, y, WIDTH, h));
        corners.min_by_key(hidden).unwrap_or(rect(right, stage.y, WIDTH, h))
    }

    fn live(&self) -> Vec<(f32, f32)> {
        self.now.filter(|m| m.fits(self.board)).map(|m| m.part(self.board, self.part).collect()).unwrap_or_default()
    }

    fn turn(&self) -> f32 {
        let set = crate::parts::schematic::turn(&self.board.circuit.parts[self.part].kind);
        self.now.and_then(|m| m.turns.get(self.part).copied()).unwrap_or(set)
    }

    fn sentence(&self) -> String {
        explain::now(&self.board.circuit.parts[self.part].kind, &self.live(), self.turn())
    }

    fn draft<'u>(&self, ui: &'u mut Ui) -> &'u mut Draft {
        let id = ui.id("draft");
        let part = &self.board.circuit.parts[self.part];
        let d = ui.state::<Draft>(id);
        if d.of != part.id {
            *d = Draft { of: part.id, ..Default::default() };
        }
        d
    }

    fn name(&self, ui: &mut Ui, r: Rect) -> Option<Ask> {
        let part = &self.board.circuit.parts[self.part];
        let field = TextField::new(("name", part.id)).bare().style(theme::strong());
        let mut text = self.draft(ui).name.take().unwrap_or_else(|| part.label.clone());
        let resp = field.show(ui, r, &mut text);
        self.draft(ui).name = (resp.status == TextStatus::Editing).then(|| text.clone());
        let text = text.trim().to_string();
        (resp.finished() && !text.is_empty() && text != part.label).then_some(Ask::Rename(text))
    }

    /// The row for value `i` of [`value::values`].
    fn value(&self, ui: &mut Ui, i: usize, r: Rect) -> Option<Ask> {
        let part = &self.board.circuit.parts[self.part];
        let mut r = r;
        let (label, m) = value::values(&part.kind).into_iter().nth(i)?;
        let mut ask = None;
        if !label.is_empty() {
            ui.name(&format!("value {label}"), r);
            ui.p.text_in(r.take_left(62.0), Align::Left, label, &theme::small());
        }
        for (icon, n, tip) in [(Icon::Plus, 1, "Next larger value"), (Icon::Minus, -1, "Next smaller value")] {
            let b = Button::icon(icon).id((tip, i)).tip(tip, "Standard values, twelve to the decade. Hold ⇧ for twenty-four.");
            if b.show(ui, r.take_right(28.0)).clicked {
                let mut k = part.kind.clone();
                value::set_value(&mut k, i, m.moved(n, ui.mods().shift));
                ask = Some(Ask::Kind(k));
            }
            r.take_right(4.0);
        }
        let field = TextField::new(("value", part.id, i)).style(theme::number());
        let draft = self.draft(ui).value.take_if(|v| v.0 == i);
        let mut text = draft.map_or_else(|| value::eng(m.value, m.unit), |v| v.1);
        let resp = field.show(ui, r, &mut text);
        if resp.status == TextStatus::Editing {
            self.draft(ui).value = Some((i, text.clone()));
        }
        if resp.finished()
            && let Some(v) = value::parse(&text, m.unit)
            && (v / m.value - 1.0).abs() > 1e-6
        {
            let mut k = part.kind.clone();
            value::set_value(&mut k, i, v);
            ask = Some(Ask::Kind(k));
        }
        ask
    }

    fn pot(&self, ui: &mut Ui, mut r: Rect) -> Option<Ask> {
        r.take_bottom(8.0);
        let part = &self.board.circuit.parts[self.part];
        let knob = r.take_left(72.0);
        r.skip_left(10.0);
        let turn = self.turn();
        let mut to = turn;
        let fixed = matches!(self.source, Some(Source::Free) | None);
        let mut ask = None;
        if let Some(Source::Signal { .. }) = self.source {
            ui.inert(|ui| Knob::new("Position").range(ValueRange::UNIT).hue(self.hue).show(ui, knob, &mut to));
        } else {
            let hue = if fixed { theme::NEUTRAL } else { self.hue };
            let resp = Knob::new("Position").id(("turn", part.id)).range(ValueRange::UNIT).hue(hue).show(ui, knob, &mut to);
            if resp.edit.changed || resp.edit.ended {
                ask = Some(Ask::Turn { to, done: resp.edit.ended });
            }
        }
        let small = theme::small();
        match self.source {
            Some(Source::Knob { name, .. }) => {
                let text = format!("This is the knob “{name}” on the front of the device.");
                ui.p.paragraph(r, Align::Left, &text, &small);
            }
            Some(Source::Signal { name, .. }) => {
                ui.p.paragraph(r, Align::Left, &format!("Moved by the signal of “{name}”."), &small);
            }
            _ => {
                let button = r.take_bottom(theme::H_SMALL);
                ui.p.paragraph(r, Align::Left, "Stays as you leave it: no knob on the front moves it.", &small);
                let b = Button::new("Add a knob").with_icon(Icon::Knob).tip("Add a knob", "Put a knob for this on the front of the device.");
                if b.show(ui, button).clicked {
                    ask = Some(Ask::AddKnob);
                }
            }
        }
        ask
    }

    fn readings(&self, ui: &mut Ui, mut r: Rect) {
        r.take_bottom(8.0);
        let v = self.live();
        let part = &self.board.circuit.parts[self.part];
        let across = match (&part.kind, v.as_slice()) {
            (PartKind::Npn(_) | PartKind::Pnp(_) | PartKind::Njf | PartKind::Nmos | PartKind::Pmos | PartKind::Triode(_), [_, a, b]) => a.0 - b.0,
            (PartKind::Pot { .. }, [a, _, b]) => a.0 - b.0,
            (PartKind::OpAmp { .. } | PartKind::Ota { .. }, [_, _, out, ..]) => out.0,
            (_, [a, b, ..]) => a.0 - b.0,
            (_, [a]) => a.0,
            _ => 0.0,
        };
        let through = match (&part.kind, v.as_slice()) {
            (PartKind::Npn(_) | PartKind::Pnp(_) | PartKind::Njf | PartKind::Nmos | PartKind::Pmos | PartKind::Triode(_), [_, a, ..]) => a.1,
            (PartKind::OpAmp { .. } | PartKind::Ota { .. }, [_, _, out, ..]) => out.1,
            (_, [a, ..]) => a.1,
            _ => 0.0,
        };
        let watts = self.now.filter(|m| m.fits(self.board)).map_or(0.0, |m| m.power(self.board, self.part));
        let hot = matches!(part.kind, PartKind::Rail(_) | PartKind::Battery(_) | PartKind::Input { .. });
        let warm = if hot { 0.0 } else { warmth(watts) };
        let ember = theme::BONE.mix(symbols::EMBER, (warm * 1.4).min(1.0));
        let cells = [("Voltage", across, "V", theme::BONE), ("Current", through, "A", theme::BONE), ("Power", watts.abs(), "W", ember)];
        for (i, (name, x, unit, color)) in cells.into_iter().enumerate() {
            let (top, bottom) = r.col(i, 3, 8.0).split_y(0.42, 0.0);
            ui.p.text_in(top, Align::Left, name, &theme::small().size(theme::T_TINY));
            ui.p.text_in(bottom, Align::Left, &reading(x as f64, unit), &theme::number().color(color));
        }
    }
}
