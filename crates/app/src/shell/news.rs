//! What each version brought, to read whenever somebody wants to. The start
//! page mentions it once after an update (`views/home`).

use innards_ui::theme;
use innards_ui::widgets::ScrollArea;
use innards_ui::{Align, Rect, Ui, vec2};

use super::Shell;
use crate::news::{self, Changes};

/// From a heading, and from the text of a point, to what follows.
const AFTER_HEAD: f32 = 10.0;
const AFTER_POINT: f32 = 12.0;

impl Shell {
    pub(super) fn whats_new(&mut self, ui: &mut Ui) {
        let mut open = self.desk.news.open;
        let w = ui.window();
        // Never taller than the window: the text scrolls, not the dialog.
        let size = vec2(520.0, 600.0f32.min(w.h - 40.0));
        ui.modal("What's new", size, &mut open, |ui, r| {
            let area = ScrollArea::new("news");
            area.show(ui, r, |ui, at| {
                let mut text = at;
                // Clear of the scrollbar.
                text.w -= 10.0;
                text.h = f32::MAX;
                for (i, c) in news::all().iter().enumerate() {
                    version(ui, &mut text, c, i == 0);
                }
                vec2(at.w, text.y - at.y)
            });
        });
        self.desk.news.open = open;
    }
}

fn version(ui: &mut Ui, r: &mut Rect, c: &Changes, newest: bool) {
    if !newest {
        r.skip_top(16.0);
    }
    let mut head = r.take_top(22.0);
    let w = ui.p.text_in(head, Align::Left, &c.version, &theme::number().size(15.0).color(theme::BONE));
    head.take_left(w + 10.0);
    let w = ui.p.text_in(head, Align::Left, &c.date, &theme::small().color(theme::BONE_DIM));
    head.take_left(w + 10.0);
    let hair = ui.p.hair();
    ui.p.hline(head.x, head.right(), head.center().y, hair, theme::EDGE);
    r.skip_top(AFTER_HEAD);
    for (short, long) in &c.points {
        for (text, st) in [(short, theme::strong()), (long, theme::body().color(theme::BONE_DIM))] {
            if !text.is_empty() {
                let h = ui.p.paragraph(*r, Align::Left, &ui.hands(text), &st);
                r.skip_top(h + 1.0);
            }
        }
        r.skip_top(AFTER_POINT);
    }
}
