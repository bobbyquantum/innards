//! Choosing what to automate: every fader and knob of a track in one list
//! that can be searched, those that already move on top.

use innards_song::{Project, Target, Track, proper_name};
use innards_ui::theme;
use innards_ui::widgets::{ScrollArea, TextField, fuzzy, list};
use innards_ui::{Align, Icon, Id, Key, Placement, Rect, Sense, Ui, Vec2, rect, vec2};

use super::{format, resting, spec, target_name};
use crate::parts::hue_of;

const SIZE: Vec2 = vec2(288.0, 384.0);
const ROW: f32 = 26.0;

struct Entry {
    target: Target,
    name: String,
    group: String,
    /// It has a lane already.
    used: bool,
}

/// One for each view that offers it. Closed until [`Picker::open`].
#[derive(Default)]
pub struct Picker {
    /// Whose controls are shown.
    track: u64,
    query: String,
    /// Place in the list of what Enter takes.
    chosen: usize,
    /// The keyboard moved the choice: keep it in view.
    follow: bool,
}

/// Everything on a track that can be automated, in the order of the panels.
fn entries(p: &Project, t: &Track) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut add = |target: Target, name: String, group: &str| {
        let used = t.lane(&target).is_some();
        out.push(Entry { target, name, group: group.into(), used });
    };
    let known = |target: Target| (target_name(p, t, &target).0, target);
    let strip = [Target::Gain, Target::Pan].into_iter().chain((0..t.sends.len()).map(Target::Send));
    strip.map(known).for_each(|(name, target)| add(target, name, "Channel"));
    if t.instrument.is_some() {
        let hands = [Target::Wheel, Target::Bend, Target::Pressure];
        hands.map(known).into_iter().for_each(|(name, target)| add(target, name, "Playing"));
    }
    for d in t.devices() {
        let specs = d.param_specs();
        let sections = &d.patch.meta.sections;
        let knob = |n: &str| Target::Param { device: d.id, name: n.into() };
        for s in sections {
            let group = if s.title.is_empty() { d.name.clone() } else { format!("{} · {}", d.name, s.title) };
            for n in s.params.iter().filter(|n| specs.iter().any(|s| s.name == **n)) {
                add(knob(n), proper_name(n), &group);
            }
        }
        for s in specs.iter().filter(|s| !sections.iter().any(|q| q.params.contains(&s.name))) {
            add(knob(&s.name), proper_name(&s.name), &d.name);
        }
    }
    out
}

/// Rows of the list: a heading or the number of an entry.
fn found(all: &[Entry], query: &str) -> Vec<Result<usize, String>> {
    let q = query.trim().to_lowercase();
    if !q.is_empty() {
        let fit = |e: &Entry| {
            let name = fuzzy(&q, &e.name).map(|f| f.0 + if e.name.to_lowercase().starts_with(&q) { 1000 } else { 100 });
            // "resonance eq", or the name of a device for all of its knobs.
            let both = fuzzy(&q, &format!("{} {}", e.name, e.group)).map(|f| f.0);
            let group = e.group.to_lowercase().contains(&q).then_some(50);
            [name, both, group].into_iter().flatten().max()
        };
        let mut hits: Vec<_> = all.iter().enumerate().filter_map(|(i, e)| Some((fit(e)?, i))).collect();
        hits.sort_by_key(|h| (-h.0, h.1));
        return hits.into_iter().map(|h| Ok(h.1)).collect();
    }
    let mut out = Vec::new();
    if all.iter().any(|e| e.used) {
        out.push(Err("Automated".to_string()));
        out.extend(all.iter().enumerate().filter(|(_, e)| e.used).map(|(i, _)| Ok(i)));
    }
    let mut last = "";
    for (i, e) in all.iter().enumerate().filter(|(_, e)| !e.used) {
        if e.group != last {
            out.push(Err(e.group.clone()));
            last = &e.group;
        }
        out.push(Ok(i));
    }
    out
}

impl Picker {
    fn field<'a>(id: Id) -> TextField<'a> {
        TextField::with_id(id.with("search")).icon(Icon::Search).placeholder("Any fader or knob")
    }

    /// Show the controls of a track at a button, or hide them again.
    pub fn toggle(&mut self, ui: &mut Ui, id: Id, at: Rect, track: u64) {
        *self = Self { track, chosen: usize::MAX, ..Self::default() };
        ui.toggle_popup(id, at);
        if ui.is_open(id) {
            ui.set_focus(Self::field(id).id(ui));
        }
    }

    /// Call every frame. Returns what was picked.
    pub fn show(&mut self, ui: &mut Ui, id: Id, p: &Project) -> Option<Target> {
        let t = p.track(self.track).filter(|_| ui.is_open(id))?;
        let all = entries(p, t);
        let mut rows = found(&all, &self.query);
        let first = |rows: &[Result<usize, String>]| rows.iter().position(Result::is_ok).unwrap_or(0);
        if rows.get(self.chosen).is_none_or(|r| r.is_err()) {
            self.chosen = first(&rows);
        }
        for (key, by) in [(Key::Down, 1), (Key::Up, rows.len().saturating_sub(1))] {
            if ui.take_raw_key(key) && rows.iter().any(Result::is_ok) {
                loop {
                    self.chosen = (self.chosen + by) % rows.len();
                    if rows[self.chosen].is_ok() {
                        break;
                    }
                }
                self.follow = true;
            }
        }
        let hue = hue_of(t);
        let mut done = None;
        ui.popup(id, SIZE, Placement::Below, |ui, r| {
            let mut r = r.inset(10.0);
            let field = Self::field(id).keep_focus().show(ui, r.take_top(30.0), &mut self.query);
            if field.changed() {
                rows = found(&all, &self.query);
                self.chosen = first(&rows);
            }
            if field.submitted() {
                done = rows.get(self.chosen).and_then(|r| r.as_ref().ok()).copied();
            }
            r.skip_top(6.0);
            if rows.is_empty() {
                let line = r.take_top(30.0).inset_xy(8.0, 0.0);
                ui.p.text_in(line, Align::Left, "No knob of that name on this track", &theme::small());
                return;
            }
            let searching = !self.query.trim().is_empty();
            let view = std::mem::take(&mut self.follow).then(|| rect(0.0, self.chosen as f32 * ROW, 10.0, ROW));
            list(ui, ScrollArea::new("controls").scroll_to(view), r, rows.len(), ROW, |ui, i, q| {
                let k = match &rows[i] {
                    Err(group) => {
                        let line = rect(q.x + 8.0, q.y + 8.0, q.w - 16.0, q.h - 8.0);
                        ui.p.text_in(line, Align::Left, group, &theme::engraved());
                        return;
                    }
                    Ok(k) => *k,
                };
                let e = &all[k];
                let resp = ui.interact(id.with(("control", k)), q, Sense::CLICK);
                ui.name(&e.name, q);
                if resp.hovered && ui.pointer_moved() {
                    self.chosen = i;
                }
                if resp.clicked {
                    done = Some(k);
                }
                let on = i == self.chosen;
                if on {
                    ui.p.fill(q, theme::R_CONTROL, theme::BONE.alpha(0.10));
                }
                let mut x = q.inset_xy(8.0, 0.0);
                let mark = x.take_left(22.0);
                if e.used {
                    ui.p.icon(Icon::Automation, vec2(mark.x + 7.0, mark.center().y), 14.0, hue.base);
                }
                // Where it is, or how it stands.
                let aside = match spec(t, &e.target) {
                    _ if searching || e.used => e.group.clone(),
                    Some(s) => format(&e.target, &s, resting(t, &e.target, &s)),
                    None => String::new(),
                };
                let body = theme::body().size(12.5).color(if on { theme::BONE } else { theme::BONE.alpha(0.88) });
                let name = ui.p.text_in(x, Align::Left, &e.name, &body);
                x.skip_left(name + 12.0);
                let small = theme::small().size(10.5).color(theme::BONE_DIM);
                ui.p.text_in(x, Align::Right, &aside, &small);
            });
        });
        let picked = done.map(|k| all[k].target.clone());
        if picked.is_some() {
            ui.close_popup(id);
            ui.clear_focus();
        }
        picked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_moves_already_comes_first_and_the_rest_is_found_by_name() {
        let mut p = crate::fixture::song();
        let id = p.tracks.iter().find(|t| t.instrument.is_some()).unwrap().id;
        let d = p.track(id).unwrap().instrument.clone().unwrap();
        let knob = d.param_specs()[2].name.clone();
        p.track_mut(id).unwrap().lane_mut(Target::Param { device: d.id, name: knob.clone() });
        let t = p.track(id).unwrap();
        let all = entries(&p, t);
        let names = |q: &str| -> Vec<String> {
            found(&all, q).into_iter().filter_map(|r| Some(all[r.ok()?].name.clone())).collect()
        };
        assert_eq!(names("")[0], proper_name(&knob));
        // Nothing twice, nothing left out.
        assert_eq!(names("").len(), all.len());
        assert_eq!(names("bend")[0], "Pitch bend");
        assert_eq!(names("vol")[0], "Volume");
        assert!(names("no such thing at all").is_empty());
        let knobs = t.devices().map(|d| d.param_specs().len()).sum::<usize>();
        assert_eq!(all.len(), knobs + 2 + t.sends.len() + 3);
    }
}
