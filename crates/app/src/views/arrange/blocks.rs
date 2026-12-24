//! Blocks of automation on the stage: chosen and edited like clips, with the
//! same keys. Either clips are chosen or points or blocks, never two of them.

use innards_song::{PPQ, Project, Tick, Track};
use innards_ui::widgets::{Menu, value_flag};
use innards_ui::{Icon, Stroke, Ui, theme, vec2};

use super::acts::{Act, row};
use super::gesture::{Gesture, Press};
use super::input::{Hit, length_text, place_text};
use super::lanes::blocks::{self, Marks, Spot};
use super::lanes::Chosen;
use super::layout::{Layout, Time};
use super::Arrange;
use crate::desk::{Clipboard, Desk};

impl Arrange {
    /// Forget chosen blocks that are gone or folded away, and all of them
    /// once something else is chosen.
    pub(super) fn keep_blocks(&mut self, desk: &Desk) {
        if self.blocks.is_empty() {
            return;
        }
        if !desk.sel.clips.is_empty() || !self.chosen.ticks.is_empty() {
            return self.blocks.clear();
        }
        let p = &desk.p;
        let shown = |s: &Spot| p.track(s.track).filter(|t| t.show_automation).and_then(|t| t.lane(&s.target)).is_some_and(|l| !l.folded);
        self.blocks.retain(|s| shown(s) && blocks::find(p, s).is_some());
    }

    pub(super) fn spot(p: &Project, track: u64, lane: usize, from: Tick) -> Option<Spot> {
        let target = p.track(track)?.automation.get(lane)?.target.clone();
        Some(Spot { track, target, from })
    }

    /// The button went down on a header, or it was asked for its menu.
    pub(super) fn press_block(&mut self, desk: &mut Desk, track: u64, lane: usize, from: Tick, keep: bool) {
        desk.select_track(track);
        desk.sel.clips.clear();
        desk.sel.range = None;
        self.chosen = Chosen { track, lane, ticks: Default::default() };
        let Some(s) = Self::spot(&desk.p, track, lane, from) else { return };
        if !keep && !self.blocks.contains(&s) {
            self.blocks = vec![s];
        }
    }

    pub(super) fn click_block(&mut self, desk: &mut Desk, spot: Spot, press: Press, at: Tick) {
        let held = self.blocks.iter().position(|s| *s == spot);
        if press.cmd {
            let which = if held.is_some() { self.blocks.clone() } else { vec![spot] };
            self.cut_blocks(desk, &which, at);
        } else if !press.shift {
            self.blocks = vec![spot];
        } else if let Some(i) = held {
            self.blocks.remove(i);
        } else {
            self.blocks.push(spot);
        }
    }

    /// What can be done with blocks; `None` if none is chosen, or if it is
    /// not about them.
    pub(super) fn can_block(&self, act: &Act) -> Option<bool> {
        if self.blocks.is_empty() {
            return None;
        }
        match act {
            Act::Cut | Act::Copy | Act::Duplicate | Act::Delete | Act::Nudge(..) => Some(true),
            Act::Split | Act::SplitAt(_) | Act::LoopSelection | Act::ZoomSelection => Some(true),
            Act::Join => Some(self.blocks.len() > 1),
            _ => None,
        }
    }

    pub(super) fn block_act(&mut self, ui: &mut Ui, desk: &mut Desk, act: Act) {
        let picked = self.blocks.clone();
        match act {
            Act::Copy => copy(desk, &picked),
            Act::Cut => {
                copy(desk, &picked);
                desk.edit("Cut automation", |p| blocks::delete(p, &picked));
                self.blocks.clear();
            }
            Act::Delete => {
                desk.edit("Delete automation", |p| blocks::delete(p, &picked));
                self.blocks.clear();
            }
            Act::Duplicate => {
                self.blocks = desk.edit("Duplicate automation", |p| blocks::duplicate(p, &picked));
                self.show_blocks(ui, desk);
            }
            Act::Nudge(n, bar) => {
                let grid = self.grid(desk);
                let step = if bar { desk.p.bar() } else if grid.on { grid.step } else { PPQ / 16 };
                let mut new = vec![];
                self.repeatable(ui, desk, "Move automation", |p| new = blocks::shift(p, &picked, n * step, false));
                self.blocks = new;
                self.show_blocks(ui, desk);
            }
            Act::Split => {
                let at = if desk.playing() { self.grid(desk).snap(desk.now() as Tick) } else { desk.cursor };
                self.cut_blocks(desk, &picked, at);
            }
            Act::SplitAt(at) => self.cut_blocks(desk, &picked, at),
            Act::Join => match blocks::join(&mut desk.p.clone(), &picked) {
                Ok(one) => {
                    let _ = desk.edit("Join automation", |p| blocks::join(p, &picked));
                    self.blocks = one;
                }
                Err(why) => desk.complain(why),
            },
            Act::LoopSelection => {
                if let Some(r) = blocks::extent(&desk.p, &picked) {
                    desk.edit("Set loop range", |p| (p.loop_range, p.loop_on) = (r, true));
                }
            }
            Act::ZoomSelection => {
                if let Some((a, b)) = blocks::extent(&desk.p, &picked) {
                    self.zoom_to(ui, desk, a, b, false);
                }
            }
            _ => {}
        }
    }

    fn cut_blocks(&mut self, desk: &mut Desk, which: &[Spot], at: Tick) {
        if blocks::cut(&mut desk.p.clone(), which, at).is_empty() {
            return desk.notice("Put the playhead inside a block to cut it");
        }
        self.blocks = desk.edit("Cut automation in two", |p| blocks::cut(p, which, at));
    }

    /// Onto the lane chosen last, or where they came from.
    pub(super) fn paste_blocks(&mut self, ui: &mut Ui, desk: &mut Desk, at: Tick) {
        let Clipboard::Blocks(mut held) = desk.clipboard.clone() else { return };
        let lane = desk.p.track(self.chosen.track).filter(|t| desk.sel.track == Some(t.id));
        let onto = lane.and_then(|t| Some((t.id, t.automation.get(self.chosen.lane)?.target.clone())));
        if onto.is_none() && !desk.copied_here() {
            blocks::leave_devices(&mut held);
        }
        let new = desk.edit("Paste automation", |p| blocks::paste(p, &held, at, onto));
        if new.is_empty() {
            desk.undo();
            return desk.complain("Click the lane it should go to, then paste");
        }
        desk.sel.clips.clear();
        self.chosen.ticks.clear();
        if let Some(s) = new.first() {
            desk.show_lane = Some((s.track, Some(s.target.clone())));
            desk.look(&[s.track], |t| t.show_automation = true);
        }
        self.blocks = new;
        if let Some((_, end)) = blocks::extent(&desk.p, &self.blocks) {
            if desk.playing() { desk.cursor = end } else { desk.locate(end) }
        }
        self.show_blocks(ui, desk);
    }

    fn show_blocks(&mut self, ui: &mut Ui, desk: &Desk) {
        if let Some((a, b)) = blocks::extent(&desk.p, &self.blocks) {
            self.reveal(ui, a, b);
        }
    }

    pub(super) fn block_menu(&self, m: &mut Menu, desk: &Desk, at: Tick, out: &mut Option<Act>) {
        for (act, text) in [(Act::Cut, "Cut"), (Act::Copy, "Copy"), (Act::Duplicate, "Duplicate"), (Act::Delete, "Delete")] {
            row(m, out, act, text, true);
        }
        m.separator();
        let cuts = self.blocks.iter().filter_map(|s| blocks::find(&desk.p, s)).any(|b| b.from < at && at < b.to);
        row(m, out, Act::SplitAt(at), "Split here", cuts);
        row(m, out, Act::Join, "Join", self.blocks.len() > 1);
        m.separator();
        row(m, out, Act::LoopSelection, "Loop this part", true);
        row(m, out, Act::ZoomSelection, "Zoom to selection", true);
    }

    // ---- drawing -----------------------------------------------------------------

    /// What stands out on a lane. `carried` are clips on their way.
    pub(super) fn block_marks(&self, t: &Track, lane: usize, carried: Vec<(Tick, Tick)>) -> Marks {
        let Some(l) = t.automation.get(lane) else { return Marks::default() };
        let spots = self.gesture.as_ref().and_then(Gesture::spots);
        let all = spots.as_ref().unwrap_or(&self.blocks);
        let hover = match self.hover() {
            Hit::Block { track, lane: i, from, .. } if (track, i) == (t.id, lane) && self.gesture.is_none() => Some(from),
            _ => None,
        };
        Marks {
            picked: all.iter().filter(|s| s.track == t.id && s.target == l.target).map(|s| s.from).collect(),
            hover,
            along: carried,
        }
    }

    pub(super) fn draw_block_hint(&self, ui: &mut Ui, desk: &Desk, p: &Project, lay: &Layout, time: &Time) {
        let Some(Gesture::Blocks { lead, end, by, again, .. }) = &self.gesture else { return };
        let lane = p.track(lead.track).and_then(|t| t.automation.iter().position(|l| l.target == lead.target));
        let Some(r) = lane.and_then(|i| lay.row(lead.track)?.lanes.get(i).copied()) else { return };
        let Some(b) = blocks::find(&desk.p, lead) else { return };
        let (at, text) = if *end {
            let len = b.to - b.from + by;
            let k = len as f64 / (b.to - b.from).max(1) as f64;
            let k = if *again { format!("{k:.2}").trim_end_matches('0').trim_end_matches('.').to_string() + " times" } else { format!("{:.0} %", k * 100.0) };
            (b.to + by, format!("{}  {k}", length_text(p, len)))
        } else {
            (b.from + by, place_text(p, b.from + by))
        };
        let x = time.px(at);
        if x >= lay.lanes.x - 1.0 && x <= lay.lanes.right() + 1.0 {
            ui.p.vline(x, lay.lanes.y, r.y, ui.p.hair(), theme::BONE.alpha(0.5));
            value_flag(ui, vec2(x.clamp(lay.lanes.x + 40.0, lay.lanes.right() - 40.0), r.y - 2.0), &text);
        }
    }

    /// Where ⌘ and a click would cut.
    pub(super) fn draw_block_cut(&self, ui: &mut Ui, desk: &Desk, lay: &Layout, time: &Time) {
        let m = ui.mods();
        let (Hit::Block { track, lane, .. }, true, None) = (self.hot, m.cmd, &self.gesture) else { return };
        let (Some(at), Some(r)) = (ui.pointer(), lay.row(track).and_then(|r| r.lanes.get(lane))) else { return };
        let t = time.tick(at.x) as Tick;
        let x = time.px(if m.alt { t } else { self.grid(desk).snap(t) });
        ui.p.line(vec2(x, r.y), vec2(x, r.bottom()), Stroke::new(1.25, theme::DYE).dashed(3.0, 2.0));
        ui.p.icon(Icon::Scissors, vec2(x + 11.0, r.y + 8.0), 13.0, theme::DYE);
    }
}

fn copy(desk: &mut Desk, picked: &[Spot]) {
    let mut held = blocks::pick_up(&desk.p, picked);
    let first = held.first().map_or(0, |h| h.from);
    held.iter_mut().for_each(|h| h.from -= first);
    desk.clipboard = Clipboard::Blocks(held);
    desk.pack_sounds([]);
}
