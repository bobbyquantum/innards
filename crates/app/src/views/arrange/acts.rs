//! Everything one can do to the arrangement by shortcut, palette or context
//! menu. All of them go through [`Act`], so names and keys are the same
//! everywhere.

use std::collections::BTreeSet;

use innards_song::{Content, MASTER, Marker, PPQ, Project, Tick, Track, TrackKind};
use innards_ui::widgets::{Menu, MenuRow};
use innards_ui::{Command, Icon, Key, Response, Ui, theme, vec2};

use super::gesture::sort_markers;
use super::input::Hit;
use super::lanes::{self, Grab, LaneAct, blocks};
use super::layout::Layout;
use super::super::sample::subject::reverse;
use super::{Arrange, Named, ops, song_end};
use crate::desk::luggage::rename;
use crate::desk::{Clipboard, Desk, Place, id_of};
use crate::parts::bounce::Order;
use crate::shell::pins::menu_row;
use crate::sung::{Recording, Wanted};

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    Split,
    Join,
    MuteClips,
    RenameClip,
    LoopClips,
    Reverse,
    /// A recording becomes notes, sung or not.
    Hear(Wanted),
    /// Grid steps or bars.
    Nudge(Tick, bool),
    Transpose(i8),
    LoopSelection,
    InsertTime,
    DeleteTime,
    MuteTrack,
    SoloTrack,
    /// The microphone, live through the track.
    HearMe,
    ShowAutomation,
    /// Of all tracks, or of none.
    AllAutomation,
    StepTrack(i32),
    RenameTrack,
    DuplicateTrack,
    TrackToAudio,
    ClipsToAudio,
    DeleteTrack,
    GroupTracks,
    /// Of all groups, or of none.
    FoldGroups,
    AddMarker,
    StepMarker(i32),
    ToggleGrid,
    /// Automation goes along with clips.
    Along,
    ZoomAll,
    ZoomSelection,
    Zoom(f32),
    // Only in menus:
    PasteAt(Tick),
    SplitAt(Tick),
    MarkerAt(Tick),
    ClipAt(Tick),
    SelectTrackClips,
    Open,
    OpenTrack,
    PinClip(u64),
    PinTrack,
    Output(Option<u64>),
    IntoGroup(Option<u64>),
    /// Put a track into a group, or take it out of it.
    Member(u64, u64),
    FoldGroup(u64),
    RenameGroup(u64),
    Ungroup(u64),
    Shell(&'static str),
    /// A first track with this device and an empty clip.
    Begin(&'static str),
    Lane(LaneAct),
}

/// Name, category, shortcut, icon, whether it repeats.
type Row = (Act, &'static str, &'static str, &'static str, Icon, bool);

/// What has a shortcut or is worth listing in the palette.
const ACTS: &[Row] = &[
    (Act::Cut, "Cut clips", "Edit", "cmd+x", Icon::Cut, false),
    (Act::Copy, "Copy clips", "Edit", "cmd+c", Icon::Copy, false),
    (Act::Paste, "Paste clips", "Edit", "cmd+v", Icon::Paste, false),
    (Act::Duplicate, "Duplicate clips", "Edit", "cmd+d", Icon::Duplicate, true),
    (Act::Delete, "Delete selection", "Edit", "backspace", Icon::Trash, false),
    (Act::SelectAll, "Select all clips", "Edit", "cmd+a", Icon::Pointer, false),
    (Act::Split, "Split at playhead", "Clip", "s", Icon::Scissors, false),
    (Act::Join, "Join clips", "Clip", "j", Icon::Link, false),
    (Act::MuteClips, "Mute clips", "Clip", "0", Icon::Mute, false),
    (Act::RenameClip, "Rename clip", "Clip", "f2", Icon::Pencil, false),
    (Act::LoopClips, "Repeat clip content", "Clip", "", Icon::Loop, false),
    (Act::Hear(Wanted::Voice), "Sing this with a voice", "Clip", "", Icon::Voice, false),
    (Act::Hear(Wanted::Notes), "Make notes from this", "Clip", "", Icon::Note, false),
    (Act::Nudge(-1, false), "Move clips left", "Clip", "left", Icon::ChevronLeft, true),
    (Act::Nudge(1, false), "Move clips right", "Clip", "right", Icon::ChevronRight, true),
    (Act::Nudge(-1, true), "Move clips a bar left", "Clip", "shift+left", Icon::ChevronLeft, true),
    (Act::Nudge(1, true), "Move clips a bar right", "Clip", "shift+right", Icon::ChevronRight, true),
    (Act::Transpose(1), "Transpose up", "Clip", "alt+up", Icon::Note, true),
    (Act::Transpose(-1), "Transpose down", "Clip", "alt+down", Icon::Note, true),
    (Act::Transpose(12), "Transpose an octave up", "Clip", "alt+shift+up", Icon::Note, true),
    (Act::Transpose(-12), "Transpose an octave down", "Clip", "alt+shift+down", Icon::Note, true),
    (Act::ClipsToAudio, "Turn clips into audio", "Clip", "", Icon::Waveform, false),
    (Act::LoopSelection, "Loop the selection", "Transport", "cmd+l", Icon::Loop, false),
    (Act::InsertTime, "Insert time", "Song", "cmd+shift+enter", Icon::Clock, false),
    (Act::DeleteTime, "Delete time", "Song", "cmd+shift+backspace", Icon::Clock, false),
    (Act::MuteTrack, "Mute track", "Track", "m", Icon::Mute, false),
    (Act::SoloTrack, "Solo track", "Track", "shift+s", Icon::Solo, false),
    (Act::HearMe, "Hear yourself through this track", "Track", "shift+h", Icon::Headphones, false),
    (Act::ShowAutomation, "Show automation", "Track", "a", Icon::Automation, false),
    (Act::AllAutomation, "Show or hide all automation", "View", "shift+a", Icon::Automation, false),
    (Act::StepTrack(-1), "Previous track", "Track", "up", Icon::ChevronUp, true),
    (Act::StepTrack(1), "Next track", "Track", "down", Icon::ChevronDown, true),
    (Act::RenameTrack, "Rename track", "Track", "", Icon::Pencil, false),
    (Act::DuplicateTrack, "Duplicate track", "Track", "cmd+shift+d", Icon::Duplicate, false),
    (Act::TrackToAudio, "Turn track into audio", "Track", "", Icon::Waveform, false),
    (Act::DeleteTrack, "Delete track", "Track", "cmd+backspace", Icon::Trash, false),
    (Act::GroupTracks, "Group tracks", "Track", "cmd+g", Icon::Layers, false),
    (Act::FoldGroups, "Fold or unfold all groups", "View", "shift+g", Icon::Layers, false),
    (Act::AddMarker, "Add marker", "Song", "n", Icon::Marker, false),
    (Act::StepMarker(-1), "Previous marker", "Transport", "[", Icon::ChevronLeft, true),
    (Act::StepMarker(1), "Next marker", "Transport", "]", Icon::ChevronRight, true),
    (Act::ToggleGrid, "Snap to grid", "View", "g", Icon::Magnet, false),
    (Act::Along, "Automation moves with clips", "View", "", Icon::Link, false),
    (Act::ZoomAll, "Show the whole song", "View", "z", Icon::Fit, false),
    (Act::ZoomSelection, "Zoom to selection", "View", "shift+z", Icon::Fit, false),
    (Act::Zoom(1.3), "Zoom in", "View", "cmd+=", Icon::ZoomIn, true),
    (Act::Zoom(1.0 / 1.3), "Zoom out", "View", "cmd+-", Icon::ZoomOut, true),
];

/// Shortcut of an act, for tooltips and menus.
pub fn keys_of(act: &Act) -> &'static str {
    ACTS.iter().find(|a| a.0 == *act).map_or("", |a| a.3)
}

/// A menu row for an act.
pub(super) fn row(m: &mut Menu, out: &mut Option<Act>, act: Act, text: &str, enabled: bool) {
    let found = ACTS.iter().find(|a| a.0 == act);
    let row = MenuRow { text, shortcut: found.map_or("", |a| a.3), icon: found.map(|a| a.4), disabled: !enabled, ..Default::default() };
    if m.row(row) {
        *out = Some(act);
    }
}

pub(super) fn check(m: &mut Menu, out: &mut Option<Act>, act: Act, text: &str, on: bool) {
    let shortcut = keys_of(&act);
    if m.row(MenuRow { text, shortcut, checked: Some(on), ..Default::default() }) {
        *out = Some(act);
    }
}

/// The selected clip, if it is one and a recording.
fn recording(desk: &Desk) -> Option<Recording> {
    let mut ids = desk.sel.clips.iter();
    let (_, c) = desk.p.clip(*ids.next()?)?;
    (ids.next().is_none() && matches!(c.content, Content::Audio(_))).then(|| Recording::Clip(c.clone()))
}

/// Lanes that a track opens with; more than this are folded.
const MANY: usize = 4;
/// Seconds after which a nudge is a new undo step.
const NUDGE_PAUSE: f64 = 0.8;

impl Arrange {
    fn can(&self, desk: &Desk, act: &Act) -> bool {
        if let Some(yes) = self.can_block(act) {
            return yes;
        }
        let clips = !desk.sel.clips.is_empty();
        let track = desk.sel.track.and_then(|t| desk.p.track(t));
        match act {
            Act::Cut | Act::Copy | Act::Duplicate | Act::MuteClips | Act::RenameClip | Act::LoopClips | Act::Nudge(..) | Act::Transpose(_) | Act::ClipsToAudio => clips,
            Act::TrackToAudio => track.is_some_and(|t| !t.clips.is_empty()),
            Act::Join => desk.sel.clips.len() > 1,
            Act::Hear(_) => recording(desk).is_some(),
            Act::Delete => clips || !self.chosen.ticks.is_empty(),
            Act::Paste | Act::PasteAt(_) => matches!(desk.clipboard, Clipboard::Clips(..) | Clipboard::Blocks(_)),
            Act::DeleteTime => desk.sel.range.is_some(),
            Act::LoopSelection => clips || desk.sel.range.is_some(),
            Act::MuteTrack | Act::ShowAutomation => track.is_some(),
            Act::RenameTrack | Act::SoloTrack | Act::DuplicateTrack | Act::DeleteTrack => track.is_some_and(|t| t.id != MASTER),
            Act::GroupTracks | Act::IntoGroup(_) => !self.picked(desk).is_empty(),
            Act::FoldGroups => !desk.p.groups.is_empty(),
            Act::HearMe => track.is_some_and(|t| t.kind == TrackKind::Audio),
            Act::StepMarker(_) => !desk.p.markers.is_empty(),
            Act::StepTrack(_) => !desk.p.tracks.is_empty(),
            _ => true,
        }
    }

    pub(super) fn commands(&mut self, ui: &mut Ui, desk: &mut Desk) {
        self.keep_blocks(desk);
        let mut run = None;
        for (act, name, category, keys, icon, repeats) in ACTS {
            let mut c = Command::new(name).category(category).icon(*icon).enabled(self.can(desk, act));
            if !keys.is_empty() {
                c = c.shortcut(keys);
            }
            if *repeats {
                c = c.repeats();
            }
            if ui.command(c) {
                run = Some(act.clone());
            }
        }
        // The other delete key.
        let delete = Command::new("Delete forward").shortcut("delete").hidden().enabled(self.can(desk, &Act::Delete));
        if ui.command(delete) {
            run = Some(Act::Delete);
        }
        if let Some(a) = run {
            self.run(ui, desk, a);
        }
        if ui.key_pressed(Key::Escape) && self.let_go(desk) {
            ui.consume_key(Key::Escape);
        }
    }

    /// Esc: forget what is selected, one thing after the other.
    fn let_go(&mut self, desk: &mut Desk) -> bool {
        if !self.chosen.ticks.is_empty() {
            self.chosen.ticks.clear();
        } else if !self.blocks.is_empty() {
            self.blocks.clear();
        } else if !self.picked.is_empty() {
            self.picked.clear();
        } else if desk.sel.range.is_some() || !desk.sel.clips.is_empty() {
            desk.sel.range = None;
            desk.sel.clips.clear();
        } else {
            return false;
        }
        true
    }

    pub(super) fn run(&mut self, ui: &mut Ui, desk: &mut Desk, act: Act) {
        if !self.can(desk, &act) {
            return;
        }
        if self.can_block(&act).is_some() {
            return self.block_act(ui, desk, act);
        }
        let ids = desk.sel.clips.clone();
        let track = desk.sel.track.unwrap_or(0);
        match act {
            Act::Cut => {
                copy(desk, self.along);
                desk.edit("Cut clips", |p| ops::delete(p, &ids));
                desk.sel.clips.clear();
            }
            Act::Copy => copy(desk, self.along),
            Act::Paste => self.paste(ui, desk, desk.cursor),
            Act::PasteAt(t) => self.paste(ui, desk, t),
            Act::Duplicate => {
                let (swept, along) = (desk.sel.range, self.along);
                let new = desk.edit("Duplicate clips", |p| match swept {
                    Some(range) => ops::duplicate_part(p, &ids, range, along),
                    None => ops::duplicate(p, &ids, along),
                });
                desk.sel.range = desk.sel.range.map(|(a, b)| (b, b + b - a));
                desk.sel.clips = new;
                self.show_clips(ui, desk);
            }
            Act::Delete => self.delete(desk, &ids),
            Act::SelectAll => {
                desk.sel.clips = desk.p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
                desk.sel.range = None;
            }
            Act::SelectTrackClips => {
                desk.sel.clips = desk.p.track(track).iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
            }
            Act::Split => self.split_here(desk),
            Act::SplitAt(t) => self.split(desk, &ids, t),
            Act::Join => match ops::join(&mut desk.p.clone(), &ids) {
                Ok(id) => {
                    let _ = desk.edit("Join clips", |p| ops::join(p, &ids));
                    desk.sel.clips = [id].into();
                }
                Err(why) => desk.complain(why),
            },
            Act::MuteClips => desk.edit("Mute clips", |p| ops::toggle_mute(p, &ids)),
            Act::LoopClips => {
                let looped = ids.iter().filter_map(|c| desk.p.clip(*c)).all(|c| c.1.loop_len.is_some());
                desk.edit("Repeat content", |p| if looped { ops::unloop(p, &ids) } else { ops::make_loop(p, &ids) });
            }
            Act::Reverse => desk.edit("Reverse", |p| ids.iter().for_each(|c| reverse(p, *c))),
            Act::ClipsToAudio => desk.wants_audio = Order::clips(&desk.p, &ids),
            Act::TrackToAudio => desk.wants_audio = vec![Order { track, clips: None }],
            Act::Hear(wanted) => {
                if let Some(of) = recording(desk) {
                    desk.hear(of, wanted);
                }
            }
            Act::Nudge(n, bar) => {
                let grid = self.grid(desk);
                let step = if bar { desk.p.bar() } else if grid.on { grid.step } else { PPQ / 16 };
                let along = self.along;
                self.repeatable(ui, desk, "Move clips", |p| {
                    ops::shift(p, &ids, n * step, ops::Across::Same, false, along);
                });
                self.show_clips(ui, desk);
            }
            Act::Transpose(by) => self.repeatable(ui, desk, "Transpose", |p| ops::transpose(p, &ids, by)),
            Act::LoopSelection => {
                let range = desk.sel.range.or_else(|| ops::extent(&desk.p, &ids));
                if let Some(r) = range {
                    desk.edit("Set loop range", |p| (p.loop_range, p.loop_on) = (r, true));
                }
            }
            Act::InsertTime => {
                let (a, b) = desk.sel.range.unwrap_or((desk.cursor, desk.cursor + desk.p.bar()));
                desk.edit("Insert time", |p| ops::insert_time(p, a, b - a));
                desk.sel.clips.clear();
            }
            Act::DeleteTime => {
                if let Some((a, b)) = desk.sel.range.take() {
                    desk.edit("Delete time", |p| ops::delete_time(p, a, b));
                    desk.sel.clips.clear();
                }
            }
            Act::OpenTrack => {
                let r = self.layout.row(track).map(|r| r.main).unwrap_or(self.layout.lanes);
                crate::parts::dive(ui, desk, Place::Track(track), r);
            }
            Act::PinTrack => desk.toggle_pin(&Place::Track(track)),
            Act::PinClip(c) => desk.toggle_pin(&Place::Clip(c)),
            Act::Open => {
                if let Some(&c) = ids.first() {
                    let r = self.clip_rect(desk, c).unwrap_or(self.layout.lanes);
                    crate::parts::dive(ui, desk, Place::Clip(c), r);
                }
            }
            Act::ClipAt(t) => {
                let hue = desk.next_hue();
                let (a, b) = super::input::gap(&desk.p, Some(track), t);
                let id = desk.edit("New clip", |p| ops::draw_clip(p, Some(track), a, b, hue));
                desk.sel.clips = [id].into();
            }
            Act::Shell(name) => {
                let found = ui.commands().iter().find(|c| c.name == name).map(|c| c.id);
                if let Some(id) = found {
                    ui.invoke(id);
                }
            }
            Act::Begin(device) => {
                desk.add_stock(device, None);
                super::new_clip(desk);
            }
            Act::Lane(a) => self.lane_act(desk, a),
            Act::AddMarker => self.add_marker(ui, desk, if desk.playing() { desk.now() as Tick } else { desk.cursor }),
            Act::MarkerAt(t) => self.add_marker(ui, desk, t),
            Act::RenameClip => {
                if let Some((id, name)) = ids.first().and_then(|c| desk.p.clip(*c)).map(|c| (c.1.id, c.1.name.clone())) {
                    self.start_rename(ui, Named::Clip(id), name);
                }
            }
            Act::ToggleGrid => desk.grid.on = !desk.grid.on,
            Act::Along => self.along = !self.along,
            Act::ZoomAll => {
                let end = song_end(&desk.p);
                self.zoom_to(ui, desk, 0, end, true);
            }
            Act::ZoomSelection => {
                let range = desk.sel.range.or_else(|| ops::extent(&desk.p, &ids)).or(Some(desk.p.loop_range).filter(|r| r.1 > r.0));
                if let Some((a, b)) = range {
                    self.zoom_to(ui, desk, a, b, false);
                }
            }
            Act::Zoom(k) => {
                let mut to = self.axis;
                let x = to.px(desk.now() / PPQ as f64);
                let w = self.layout.lanes.w;
                to.zoom_at(if (0.0..w).contains(&x) { x } else { w * 0.5 }, k);
                self.back = None;
                self.glide_to(ui, to);
            }
            Act::StepMarker(by) => step_marker(desk, by),
            Act::AllAutomation => self.all_automation(desk),
            _ => self.track_act(ui, desk, track, act),
        }
    }

    fn track_act(&mut self, ui: &mut Ui, desk: &mut Desk, track: u64, act: Act) {
        let change = |desk: &mut Desk, name: &str, f: &dyn Fn(&mut Track)| {
            desk.edit(name, |p| {
                if let Some(t) = p.track_mut(track) {
                    f(t);
                }
            })
        };
        match act {
            Act::MuteTrack => change(desk, "Mute track", &|t| t.strip.mute = !t.strip.mute),
            Act::SoloTrack => change(desk, "Solo track", &|t| t.strip.solo = !t.strip.solo),
            Act::HearMe => desk.hear_live(track),
            Act::ShowAutomation => {
                desk.look(&[track], |t| t.show_automation = !t.show_automation);
                if desk.p.track(track).is_some_and(|t| t.show_automation) {
                    desk.show_lane = Some((track, None));
                }
            }
            Act::Output(to) => change(desk, "Set output", &|t| t.output = to),
            Act::RenameTrack => {
                let name = desk.p.track(track).map(|t| t.name.clone()).unwrap_or_default();
                self.start_rename(ui, Named::Track(track), name);
            }
            Act::DuplicateTrack => {
                if let Some(new) = desk.edit("Duplicate track", |p| ops::duplicate_track(p, track)) {
                    desk.select_track(new);
                }
            }
            Act::DeleteTrack => {
                let next = beside(&self.layout, track, 1).or_else(|| beside(&self.layout, track, -1));
                desk.edit("Delete track", |p| p.remove_track(track));
                desk.sel.track = None;
                desk.sel.clips.retain(|c| desk.p.clip(*c).is_some());
                if let Some(t) = next.filter(|t| *t != MASTER) {
                    desk.select_track(t);
                }
            }
            Act::GroupTracks | Act::IntoGroup(_) | Act::Member(..) | Act::FoldGroup(_) | Act::FoldGroups | Act::RenameGroup(_) | Act::Ungroup(_) => {
                self.group_act(ui, desk, act);
            }
            Act::StepTrack(by) => {
                let first = self.layout.rows.first().map(|r| r.track);
                if let Some(t) = beside(&self.layout, track, by).or(first.filter(|_| track == 0)) {
                    desk.select_track(t);
                    self.show_row(t);
                }
            }
            _ => {}
        }
    }

    /// Whether the automation of any track is shown.
    pub(super) fn shows_automation(p: &Project) -> bool {
        p.all_tracks().any(|t| t.show_automation && !t.automation.is_empty())
    }

    fn all_automation(&mut self, desk: &mut Desk) {
        let on = !Self::shows_automation(&desk.p);
        let all: Vec<u64> = desk.p.all_tracks().filter(|t| if on { !t.automation.is_empty() } else { t.show_automation }).map(|t| t.id).collect();
        if on && all.is_empty() {
            return desk.notice("Nothing is automated yet. Right-click any fader or knob to begin.");
        }
        desk.look(&all, |t| t.show_automation = on);
        for t in all.into_iter().filter(|_| on) {
            self.tidy_lanes(desk, t);
        }
    }

    /// A track with many lanes opens with those that move the most; the rest
    /// is folded. Only once: after that it stays as one leaves it.
    pub(super) fn tidy_lanes(&mut self, desk: &mut Desk, track: u64) {
        let Some(t) = desk.p.track(track).filter(|t| t.automation.len() > MANY) else { return };
        if !self.opened.insert(track) || t.automation.iter().any(|l| l.folded) {
            return;
        }
        let keep = lanes::liveliest(t, MANY);
        desk.look(&[track], |t| {
            for (i, l) in t.automation.iter_mut().enumerate() {
                l.folded = !keep.contains(&i);
            }
        });
    }

    /// Fold or unfold one lane, or all of the track.
    pub(super) fn fold(&mut self, desk: &mut Desk, track: u64, lane: Option<usize>, on: bool) {
        self.opened.insert(track);
        self.chosen.ticks.clear();
        desk.look(&[track], |t| {
            for (_, l) in t.automation.iter_mut().enumerate().filter(|(i, _)| lane.is_none_or(|n| n == *i)) {
                l.folded = on;
            }
        });
    }

    fn lane_act(&mut self, desk: &mut Desk, act: LaneAct) {
        if let LaneAct::Add(target) = act {
            let Some(track) = desk.sel.track else { return };
            desk.edit("Add automation", |p| {
                if let Some(t) = p.track_mut(track) {
                    t.show_automation = true;
                    t.lane_mut(target.clone());
                }
            });
            desk.show_lane = Some((track, Some(target)));
            return;
        }
        let Hit::Lane { track, lane, grab } = self.menu_on.0 else { return };
        match act {
            LaneAct::DeletePoints => return self.delete(desk, &BTreeSet::new()),
            LaneAct::Fold => {
                let on = desk.p.track(track).and_then(|t| t.automation.get(lane)).is_some_and(|l| !l.folded);
                return self.fold(desk, track, Some(lane), on);
            }
            LaneAct::FoldAll(on) => return self.fold(desk, track, None, on),
            _ => {}
        }
        self.change_lane(desk, track, lane, grab, act);
    }

    pub(super) fn change_lane(&mut self, desk: &mut Desk, track: u64, lane: usize, grab: Grab, act: LaneAct) {
        lanes::act(desk, track, lane, grab, act);
        self.chosen.ticks.clear();
    }

    /// Repeats of the same within a short time are one undo step.
    pub(super) fn repeatable(&mut self, ui: &Ui, desk: &mut Desk, name: &str, f: impl FnOnce(&mut Project)) {
        if ui.time() - self.nudged > NUDGE_PAUSE {
            desk.seal();
        }
        self.nudged = ui.time();
        desk.drag(name, id_of(&(name, "repeat")), f);
    }

    fn delete(&mut self, desk: &mut Desk, ids: &BTreeSet<u64>) {
        if self.chosen.ticks.is_empty() {
            desk.edit("Delete clips", |p| ops::delete(p, ids));
            desk.sel.clips.clear();
            return;
        }
        lanes::delete(desk, &mut self.chosen);
    }

    fn paste(&mut self, ui: &mut Ui, desk: &mut Desk, at: Tick) {
        let Clipboard::Clips(mut held, mut along) = desk.clipboard.clone() else { return self.paste_blocks(ui, desk, at) };
        let onto = desk.sel.track;
        if !desk.copied_here() {
            blocks::leave_devices(&mut along);
        }
        let sounds = desk.luggage.clone();
        let new = desk.edit("Paste clips", |p| {
            let names = sounds.unpack(p);
            held.iter_mut().for_each(|(_, c)| rename(&mut c.content, &names));
            ops::paste(p, &held, &along, at, onto)
        });
        if new.is_empty() {
            desk.undo();
            return desk.complain("There is no track these clips fit on");
        }
        desk.sel.clips = new;
        // Paste again to continue.
        if let Some((_, end)) = ops::extent(&desk.p, &desk.sel.clips) {
            if desk.playing() { desk.cursor = end } else { desk.locate(end) }
        }
        self.show_clips(ui, desk);
    }

    pub(super) fn split(&mut self, desk: &mut Desk, ids: &BTreeSet<u64>, at: Tick) {
        let cuts = ids.iter().filter_map(|c| desk.p.clip(*c)).any(|c| c.1.start < at && c.1.end() > at);
        if cuts {
            desk.sel.clips = desk.edit("Split clip", |p| ops::split(p, ids, at));
        }
    }

    /// Split what is selected, or everything on the selected track.
    fn split_here(&mut self, desk: &mut Desk) {
        let mut ids = desk.sel.clips.clone();
        if ids.is_empty() {
            ids = desk.sel.track.and_then(|t| desk.p.track(t)).iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
        }
        if let Some((a, b)) = desk.sel.range {
            desk.sel.clips = desk.edit("Split clips", |p| {
                ops::split(p, &ids, b);
                ops::split(p, &ids, a)
            });
            return;
        }
        let at = if desk.playing() { self.grid(desk).snap(desk.now() as Tick) } else { desk.cursor };
        if !ids.iter().filter_map(|c| desk.p.clip(*c)).any(|c| c.1.start < at && c.1.end() > at) {
            return desk.notice("Put the playhead inside a clip to split it");
        }
        self.split(desk, &ids, at);
    }

    fn add_marker(&mut self, ui: &mut Ui, desk: &mut Desk, at: Tick) {
        let at = at.max(0);
        if desk.p.markers.iter().any(|m| m.tick == at) {
            return;
        }
        let name = format!("Part {}", desk.p.markers.len() + 1);
        desk.edit("Add marker", |p| {
            p.markers.push(Marker { tick: at, name: name.clone() });
            sort_markers(&mut p.markers);
        });
        if let Some(i) = desk.p.markers.iter().position(|m| m.tick == at) {
            self.start_rename(ui, Named::Marker(i), name);
        }
    }

    /// Scroll to the selected clips.
    fn show_clips(&mut self, ui: &mut Ui, desk: &Desk) {
        if let Some((a, b)) = ops::extent(&desk.p, &desk.sel.clips) {
            self.reveal(ui, a, b);
        }
    }

    fn show_row(&mut self, track: u64) {
        let l = &self.layout;
        let Some(r) = l.row(track).filter(|r| r.track != MASTER) else { return };
        let below = r.bottom() - l.lanes.bottom();
        if r.main.y < l.lanes.y {
            self.scroll -= l.lanes.y - r.main.y;
        } else if below > 0.0 {
            // The track itself stays, however many lanes it has.
            self.scroll += below.min(r.main.y - l.lanes.y);
        }
    }

    /// Bring a lane that was asked for elsewhere into view and light it up.
    pub(super) fn show_lane(&mut self, ui: &Ui, desk: &mut Desk, lay: &Layout) {
        let Some((track, target)) = desk.show_lane.take() else { return };
        self.tidy_lanes(desk, track);
        if let Some(g) = desk.p.track(track).and_then(|t| t.group) {
            desk.fold_group(g, false);
        }
        if let Some(target) = &target {
            desk.look(&[track], |t| t.automation.iter_mut().filter(|l| l.target == *target).for_each(|l| l.folded = false));
        }
        let lay = &Layout::new(&desk.p, lay.heads.union(lay.floor), self.head_w, self.zoom, self.scroll.round());
        self.layout = lay.clone();
        let from = self.scroll;
        self.show_row(track);
        let Some(target) = target else { return };
        let lane = desk.p.track(track).and_then(|t| t.automation.iter().position(|l| l.target == target));
        let Some(r) = lane.and_then(|i| lay.row(track)?.lanes.get(i).copied()) else { return };
        if track != MASTER {
            let r = r.translate(vec2(0.0, from - self.scroll));
            self.scroll -= (lay.lanes.y - r.y).max(0.0);
            self.scroll += (r.bottom() - lay.lanes.bottom()).max(0.0);
        }
        self.lit = Some((track, target, ui.time()));
    }

    fn clip_rect(&self, desk: &Desk, clip: u64) -> Option<innards_ui::Rect> {
        let (t, c) = desk.p.clip(clip)?;
        let row = self.layout.row(t.id)?;
        Some(super::clips::place(c, &self.time, row.body()).intersect(self.layout.stage()))
    }

    // ---- context menus ----------------------------------------------------------------

    pub(super) fn stage_menu(&mut self, ui: &mut Ui, desk: &mut Desk, stage: &Response) {
        let mut out = None;
        let (hit, at) = self.menu_on;
        ui.context_menu(stage, |m| match hit {
            Hit::Clip { id, .. } => self.clip_menu(m, desk, id, at, &mut out),
            Hit::Block { .. } => self.block_menu(m, desk, at, &mut out),
            Hit::Lane { track, lane, grab } => {
                if matches!(desk.clipboard, Clipboard::Blocks(_)) {
                    row(m, &mut out, Act::PasteAt(at), "Paste here", true);
                    m.separator();
                }
                self.lane_menu(m, desk, track, lane, grab, &mut out);
            }
            Hit::Empty(track) => self.space_menu(m, desk, track, at, &mut out),
            // Folded lanes are asked about as lanes.
            Hit::Strip { .. } | Hit::Nothing => {}
        });
        if let Some(a) = out {
            self.run(ui, desk, a);
        }
    }

    fn clip_menu(&self, m: &mut Menu, desk: &Desk, id: u64, at: Tick, out: &mut Option<Act>) {
        let Some((_, c)) = desk.p.clip(id) else { return };
        let notes = c.notes().is_some();
        let cuts = c.start < at && at < c.end();
        row(m, out, Act::Open, if notes { "Open notes" } else { "Open audio" }, true);
        row(m, out, Act::RenameClip, "Rename", true);
        if menu_row(m, desk, &Place::Clip(id)) {
            *out = Some(Act::PinClip(id));
        }
        m.separator();
        for (act, text) in [(Act::Cut, "Cut"), (Act::Copy, "Copy"), (Act::Duplicate, "Duplicate"), (Act::Delete, "Delete")] {
            row(m, out, act, text, true);
        }
        m.separator();
        row(m, out, Act::SplitAt(at), "Split here", cuts);
        row(m, out, Act::Join, "Join", desk.sel.clips.len() > 1);
        check(m, out, Act::LoopClips, "Repeat content", c.loop_len.is_some());
        check(m, out, Act::MuteClips, "Mute", c.muted);
        if let Content::Audio(a) = &c.content {
            check(m, out, Act::Reverse, "Reverse", a.reverse);
            m.separator();
            row(m, out, Act::Hear(Wanted::Voice), "Sing this with a voice", self.can(desk, &Act::Hear(Wanted::Voice)));
            row(m, out, Act::Hear(Wanted::Notes), "Make notes from this", self.can(desk, &Act::Hear(Wanted::Notes)));
        } else {
            m.submenu("Transpose", |m| {
                for (n, text) in [(12, "Octave up"), (1, "Semitone up"), (-1, "Semitone down"), (-12, "Octave down")] {
                    row(m, out, Act::Transpose(n), text, true);
                }
            });
        }
        row(m, out, Act::ClipsToAudio, "Turn into audio", true);
        m.separator();
        row(m, out, Act::LoopSelection, "Loop this part", true);
        row(m, out, Act::ZoomSelection, "Zoom to selection", true);
    }

    fn space_menu(&self, m: &mut Menu, desk: &Desk, track: Option<u64>, at: Tick, out: &mut Option<Act>) {
        let t = track.and_then(|t| desk.p.track(t));
        if t.is_some_and(|t| t.kind == TrackKind::Instrument) {
            row(m, out, Act::ClipAt(self.menu_at), "New clip here", true);
        }
        row(m, out, Act::PasteAt(at), "Paste here", self.can(desk, &Act::Paste));
        if t.is_some_and(|t| !t.clips.is_empty()) {
            row(m, out, Act::SelectTrackClips, "Select all clips of this track", true);
        }
        row(m, out, Act::MarkerAt(at), "Add marker here", true);
        m.separator();
        let swept = desk.sel.range.is_some();
        row(m, out, Act::InsertTime, if swept { "Insert this much time" } else { "Insert a bar at the cursor" }, true);
        row(m, out, Act::DeleteTime, "Delete this time", swept);
        row(m, out, Act::LoopSelection, "Loop this part", self.can(desk, &Act::LoopSelection));
        m.separator();
        add_rows(m, out);
    }

    pub(super) fn lane_menu(&self, m: &mut Menu, desk: &Desk, track: u64, lane: usize, grab: Grab, out: &mut Option<Act>) {
        let Some(t) = desk.p.track(track) else { return };
        let Some(l) = t.automation.get(lane) else { return };
        let mut fold = |m: &mut Menu, text: &str, act: LaneAct, on: bool| {
            if m.row(MenuRow { text, disabled: !on, ..Default::default() }) {
                *out = Some(Act::Lane(act));
            }
        };
        let (all, any) = (t.automation.iter().all(|l| l.folded), t.automation.iter().any(|l| l.folded));
        fold(m, if l.folded { "Unfold" } else { "Fold" }, LaneAct::Fold, true);
        fold(m, "Fold all lanes of this track", LaneAct::FoldAll(true), !all);
        fold(m, "Unfold all lanes of this track", LaneAct::FoldAll(false), any);
        m.separator();
        if let Some(act) = lanes::rows(m, l, grab, !self.chosen.ticks.is_empty()) {
            *out = Some(Act::Lane(act));
        }
        m.separator();
        m.submenu("Add lane for", |m| {
            if let Some(target) = lanes::menu(m, &desk.p, t) {
                *out = Some(Act::Lane(LaneAct::Add(target)));
            }
        });
    }

    /// Menu of a track's head. The first value picked is an act, the second
    /// says that the colour is to be chosen.
    pub(super) fn track_menu(&self, m: &mut Menu, desk: &Desk, t: &Track, out: &mut Option<Act>) -> bool {
        let master = t.id == MASTER;
        let mut colour = false;
        row(m, out, Act::OpenTrack, "Open devices", true);
        if menu_row(m, desk, &Place::Track(t.id)) {
            *out = Some(Act::PinTrack);
        }
        if !master {
            row(m, out, Act::RenameTrack, "Rename", true);
            colour = m.row(MenuRow { text: "Colour…", hue: Some(theme::hue(t.hue)), ..Default::default() });
            row(m, out, Act::DuplicateTrack, "Duplicate", true);
            if t.kind != TrackKind::Bus {
                row(m, out, Act::TrackToAudio, "Turn into audio", !t.clips.is_empty());
            }
            row(m, out, Act::DeleteTrack, "Delete", true);
            if t.kind != TrackKind::Bus {
                self.grouping_rows(m, desk, t, out);
            }
        }
        m.separator();
        check(m, out, Act::MuteTrack, "Mute", t.strip.mute);
        if !master {
            check(m, out, Act::SoloTrack, "Solo", t.strip.solo);
            if t.kind == TrackKind::Audio {
                check(m, out, Act::HearMe, "Hear yourself", desk.singer() == Some(t.id));
            }
            m.submenu("Output", |m| {
                check(m, out, Act::Output(None), "Master", t.output.is_none());
                for b in desk.p.valid_outputs(t.id).into_iter().filter(|b| *b != MASTER).filter_map(|b| desk.p.track(b)) {
                    check(m, out, Act::Output(Some(b.id)), &b.name, t.output == Some(b.id));
                }
            });
        }
        m.separator();
        check(m, out, Act::ShowAutomation, "Show automation", t.show_automation);
        m.submenu("Automate", |m| {
            if let Some(target) = lanes::menu(m, &desk.p, t) {
                *out = Some(Act::Lane(LaneAct::Add(target)));
            }
        });
        colour
    }
}

/// The kinds of tracks one can add.
pub fn add_rows(m: &mut Menu, out: &mut Option<Act>) {
    for (icon, text, name, key) in [
        (Icon::Piano, "Instrument track", "Add instrument track", "cmd+t"),
        (Icon::Waveform, "Audio track", "Add audio track", "cmd+shift+t"),
        (Icon::Mixer, "Bus", "Add bus", "cmd+alt+t"),
    ] {
        if m.item_with(icon, text, key) {
            *out = Some(Act::Shell(name));
        }
    }
}

/// The row `by` further down, if any.
fn beside(lay: &Layout, track: u64, by: i32) -> Option<u64> {
    let i = lay.rows.iter().position(|r| r.track == track)? as i32 + by;
    usize::try_from(i).ok().and_then(|i| lay.rows.get(i)).map(|r| r.track)
}

fn copy(desk: &mut Desk, along: bool) {
    let mut held = ops::clips(&desk.p, &desk.sel.clips);
    let mut moves = if along { blocks::under_clips(&desk.p, &held) } else { vec![] };
    let first = held.first().map_or(0, |c| c.1.start);
    held.iter_mut().for_each(|c| c.1.start -= first);
    moves.iter_mut().for_each(|h| h.from -= first);
    let sounds: Vec<String> = held.iter().filter_map(|(_, c)| match &c.content {
        Content::Audio(a) => Some(a.sample.clone()),
        Content::Notes(_) => None,
    }).collect();
    desk.clipboard = Clipboard::Clips(held, moves);
    desk.pack_sounds(sounds);
}


fn step_marker(desk: &mut Desk, by: i32) {
    let now = if desk.playing() { desk.now() as Tick } else { desk.cursor };
    // Going back while it plays: a little after a marker still counts as at it.
    let slack = if desk.playing() { PPQ } else { 0 };
    let marks = desk.p.markers.iter().map(|m| m.tick);
    let to = if by > 0 { marks.filter(|t| *t > now).min() } else { marks.filter(|t| *t < now - slack).max().or(Some(0)) };
    if let Some(t) = to {
        desk.locate(t);
    }
}
