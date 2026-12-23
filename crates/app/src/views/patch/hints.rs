//! One line at the foot of the canvas for whoever is here for the first time.
//! Each goes for good once its gesture has been used.

use innards_ui::theme;
use innards_ui::{Align, Rect, Ui, rect};

use crate::library::Library;

const FILE: &str = "patch-hints";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Hint {
    Look,
    Wire,
    Add,
}

/// In the order in which they help.
const ALL: [(Hint, &str); 3] = [
    (Hint::Look, "Rest the pointer on a cable to see what runs through it"),
    (Hint::Wire, "Drag from one socket to another to lay a cable"),
    (Hint::Add, "Double-click the empty canvas to add a part, or a cable to put one in between"),
];

#[derive(Default)]
pub(super) struct Hints {
    /// One bit for each that is known; read from the library when needed.
    known: Option<u8>,
}

impl Hints {
    fn known(&mut self, library: &Library) -> u8 {
        *self.known.get_or_insert_with(|| library.read(FILE).trim().parse().unwrap_or(0))
    }

    pub fn learned(&mut self, library: &Library, hint: Hint) {
        let known = self.known(library);
        let now = known | 1 << hint as u8;
        if now != known {
            self.known = Some(now);
            library.write(FILE, &now.to_string());
        }
    }

    pub fn show(&mut self, ui: &mut Ui, library: &Library, r: Rect, quiet: bool) {
        let known = self.known(library);
        let next = ALL.iter().find(|h| known & (1 << h.0 as u8) == 0).filter(|_| quiet && r.w > 560.0);
        let id = ui.id("hint");
        // The line that is leaving stays readable while it fades.
        let last = ui.state::<&'static str>(id);
        if let Some(h) = next {
            *last = h.1;
        }
        let text = *last;
        let shown = ui.animate_bool(id.with("shown"), next.is_some());
        if shown > 0.01 && !text.is_empty() {
            let line = rect(r.x, r.bottom() - 34.0, r.w, 20.0);
            ui.p.text_in(line, Align::Center, &ui.hands(text), &theme::small().color(theme::BONE_DIM.alpha(0.85 * shown)));
        }
    }
}
