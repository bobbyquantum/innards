//! Everything the editor can do, each as one undo step.

use std::collections::HashSet;
use std::sync::Arc;

use innards_engine::{Curve, Edge, NodeId, NodeKind, ParamSpec, Patch, Port, Prim, patch_at};
use innards_song::Target;
use innards_ui::{Rect, Ui, Vec2, rect, vec2};

use super::finder::{Pick, Purpose};
use super::{Here, Level, PatchView, connect, edits, inside, overview};
use crate::desk::{Clipboard, Desk, Listen};
use crate::parts::nodeface::{Role, input_facts};

/// Something to be done after the frame was drawn.
#[derive(Clone, Debug)]
pub(super) enum Do {
    Add,
    /// A new part wired to this port; `true` if that is an output.
    AddFor(Port, bool),
    InsertOn(Edge),
    InsertKind(Edge, NodeKind),
    /// A stock device dropped at a point.
    Stock(&'static str, Vec2),
    /// A new input (`true`) or output of this patch.
    AddPort(bool),
    Connect { from: Port, to: Port, was: Option<Port> },
    Cut(Port),
    MoveBy(Vec2, Option<(NodeId, Edge)>),
    CopyBy(Vec2),
    Nudge(Vec2),
    Delete,
    Copy,
    Cut_,
    Paste,
    Duplicate,
    Group,
    Dissolve,
    Bypass,
    Swap,
    Rename,
    NameIt(NodeId, String),
    DiveSelected,
    Dive(Vec<NodeId>),
    Tidy,
    Fit,
    SelectAll,
    Select(NodeId),
    Inspector,
    ShowInspector,
    Listen(Port),
    ListenSelected,
    StopListening,
    Expose(Port),
    /// The input under the pointer becomes a knob.
    ExposeHere,
    /// The simplest synth, to start from.
    Start,
    /// Keep a patch as a part for other devices.
    Keep(NodeId),
    /// Make all copies of the patch we are in the same as this one.
    Alike,
    /// A pair of inputs for the sound of another track.
    SideChain,
    /// Put a part into some cables, its second input set to a number.
    Tame(Vec<Edge>, Prim, Option<f32>),
    SaveDevice,
    ResetInput(Port),
    FreeNumber(Port),
    KnobToNumber(NodeId),
    /// About the knob that another program sees in its place.
    Spare(String, crate::parts::spares::Act),
    /// An effect behind this synth becomes part of its voice.
    Fetch(u64),
    /// A part goes from behind the voices into them, or (`false`) back.
    IntoVoice(NodeId, bool),
}

impl PatchView {
    pub(super) fn run(&mut self, ui: &mut Ui, desk: &mut Desk, stage: Rect, here: &Here, l: &mut Level, d: Do) {
        let p = here.patch();
        let chosen = edits::with_docked(p, &l.sel);
        match d {
            Do::Add => {
                let at = if ui.pointer().is_some_and(|q| stage.contains(q)) { l.pointer } else { l.canvas.center };
                self.finder.open(ui, desk, here, Purpose::Place, at);
            }
            Do::AddFor(port, out) => {
                let at = l.pointer;
                self.finder.open(ui, desk, here, Purpose::Wire { fixed: port, out }, at);
            }
            Do::InsertOn(e) => {
                let at = l.pointer;
                self.finder.open(ui, desk, here, Purpose::Insert(e), at);
            }
            Do::Swap => {
                if let Some(id) = l.one()
                    && let Some(i) = l.scene.get(id)
                {
                    let at = i.at;
                    self.finder.open(ui, desk, here, Purpose::Swap(id), at);
                }
            }
            Do::InsertKind(e, kind) => {
                let at = middle_of(l, e);
                let label = crate::parts::nodeface::title(&kind).to_lowercase();
                let id = here.edit(desk, l, "Insert part", |p| {
                    let id = edits::insert(p, e, &label, kind, at);
                    make_room(p, l, id, e);
                    id
                });
                l.expect = id.map(|i| [i].into());
            }
            Do::Spare(name, act) => crate::parts::spares::act(desk, here.device, &name, act),
            Do::Stock(id, at) => {
                if let Some(s) = innards_devices::patch(id) {
                    self.place(desk, here, l, Pick::Kind(NodeKind::Sub(s)), Purpose::Place, at);
                }
            }
            Do::AddPort(input) => {
                let at = [l.pointer.x.round(), l.pointer.y.round()];
                let id = here.edit(desk, l, if input { "Add input" } else { "Add output" }, |p| {
                    let names = if input { &p.inputs } else { &p.outputs };
                    let base = if input { "in" } else { "out" };
                    let name = (1..).map(|i| if i == 1 { base.into() } else { format!("{base} {i}") }).find(|n| !names.contains(n)).unwrap_or_default();
                    if input { p.add_input(&name, at) } else { p.add_output(&name, at) }
                });
                l.expect = id.map(|i| [i].into());
                l.rename = None;
            }
            Do::Connect { from, to, was } => {
                let plain = ui.mods().alt;
                let done = here.edit(desk, l, if was.is_some() { "Move cable" } else { "Connect" }, |p| {
                    if let Some(w) = was {
                        p.disconnect(w);
                    }
                    if plain {
                        let _ = p.connect(from, to);
                        return connect::Plugged::default();
                    }
                    let done = connect::plug(p, here.site(), from, to);
                    done.new.iter().for_each(|id| step_aside(p, Some(l), *id));
                    done
                });
                if let Some(text) = done.and_then(|d| d.told) {
                    desk.notice(text);
                }
                l.cable = Some(to);
                l.sel.clear();
            }
            Do::Cut(to) => {
                here.edit(desk, l, "Cut cable", |p| p.disconnect(to));
                l.cable = None;
            }
            Do::MoveBy(delta, on) => {
                let sel = l.sel.clone();
                here.edit(desk, l, if on.is_some() { "Insert part" } else { "Move" }, |p| {
                    shift(p, &sel, delta);
                    if let Some((id, e)) = on {
                        let _ = p.splice(id, e);
                    }
                });
            }
            Do::Nudge(delta) => {
                let sel = l.sel.clone();
                let places = l.scene.places();
                let key = crate::desk::id_of(&(here.device, here.level, "nudge"));
                desk.rewire_drag("Move", key, here.device, here.path, |p| {
                    edits::settle(p, &places);
                    shift(p, &sel, delta);
                });
            }
            Do::CopyBy(delta) => {
                let ids = here.edit(desk, l, "Duplicate", |p| {
                    let f = p.copy(&chosen);
                    p.paste(&f, [delta.x, delta.y])
                });
                l.expect = ids.map(|v| v.into_iter().collect());
            }
            Do::Delete => {
                if let Some(to) = l.cable.take() {
                    return self.run(ui, desk, stage, here, l, Do::Cut(to));
                }
                let mut edges: Vec<NodeId> = l.sel.iter().copied().filter(|n| p.is_boundary(*n)).collect();
                if here.path.is_empty() {
                    // Its left and right stay; what listens to other tracks may go.
                    edges.retain(|n| matches!(p.node(*n).map(|n| &n.kind), Some(NodeKind::Input(i)) if *i >= 2));
                    if edges.is_empty() && chosen.is_empty() && !l.sel.is_empty() {
                        desk.notice("The device's own inputs and outputs stay");
                    }
                }
                if chosen.is_empty() && edges.is_empty() {
                    return;
                }
                let gone = here.edit(desk, l, "Delete", |p| {
                    let gone = edges.into_iter().filter_map(|n| remove_port(p, n)).collect::<Vec<_>>();
                    p.remove_healing(&chosen);
                    gone
                });
                // The cables outside follow the sockets that are left.
                if let (Some(gone), Some((id, up))) = (gone, here.path.split_last()) {
                    let device = here.device;
                    desk.extend(|project| {
                        let d = project.device_mut(device)?;
                        let p = innards_engine::patch_at_mut(&mut d.patch, up)?;
                        for (input, i) in gone {
                            close_gap(p, *id, input, i);
                        }
                        edits::sweep(p);
                        Some(())
                    });
                }
                l.sel.clear();
            }
            Do::Copy | Do::Cut_ => {
                let f = innards_engine::Fragment { from: edits::owed(&here.root, here.path), ..fragment(p, l, &chosen) };
                let mut sounds = Vec::new();
                innards_song::pack::mentioned(&Patch { nodes: f.nodes.clone(), ..Patch::default() }, &mut sounds);
                desk.clipboard = Clipboard::Nodes(f);
                desk.pack_sounds(sounds);
                self.copied = desk.p.device(here.device).map(|d| (here.device, d.1.params.clone()));
                if matches!(d, Do::Cut_) {
                    here.edit(desk, l, "Cut", |p| p.remove_healing(&chosen));
                    l.sel.clear();
                }
            }
            Do::Paste => {
                let Clipboard::Nodes(mut f) = desk.clipboard.clone() else { return };
                // Its sounds come along; what they are called here is found
                // out on a copy, so that all of it is one step.
                let sounds = desk.luggage.clone();
                let names = sounds.unpack(&mut desk.p.clone());
                let mut parts = Arc::new(Patch { nodes: f.nodes, ..Patch::default() });
                innards_song::pack::rename(&mut parts, &names);
                f.nodes = Arc::unwrap_or_clone(parts).nodes;
                let c = edits::corner(&f);
                let at = if ui.pointer().is_some_and(|q| stage.contains(q)) { l.pointer } else { l.canvas.center };
                let by = [(at.x - c[0]).round(), (at.y - c[1]).round()];
                let (mut f, knobs) = welcome(&here.root, f);
                let section = here.root.meta.sections.last().map_or("Knobs".to_string(), |s| s.title.clone());
                let mut known = Vec::new();
                crate::packs::origins(&here.root, &mut known);
                f.from.retain(|o| !known.contains(o));
                let ids = here.edit(desk, l, "Paste", |p| {
                    p.meta.from.append(&mut f.from);
                    p.paste(&f, by)
                });
                if ids.is_some() {
                    desk.extend(|p| _ = sounds.unpack(p));
                }
                l.expect = ids.map(|v| v.into_iter().collect());
                // Knobs that are new here come with their settings, and to
                // the front.
                let set = self.copied.as_ref().filter(|c| c.0 != here.device).map(|c| c.1.clone()).unwrap_or_default();
                let device = here.device;
                let stayed = self.copied.as_ref().is_some_and(|c| c.0 == device);
                if !knobs.is_empty() {
                    desk.extend(|p| {
                        // One that was cut out here finds its settings again.
                        let new = knobs.iter().filter(|(old, new)| !stayed || old != new);
                        forget_knobs(p, device, &new.map(|k| k.1.clone()).collect());
                        let Some(d) = p.device_mut(device) else { return };
                        for (old, new) in &knobs {
                            edits::show_on_front(Arc::make_mut(&mut d.patch), new, &section);
                            if let Some(v) = set.get(old) {
                                d.params.insert(new.clone(), *v);
                            }
                        }
                    });
                }
            }
            Do::Duplicate => {
                let ids = here.edit(desk, l, "Duplicate", |p| {
                    let f = p.copy(&chosen);
                    p.paste(&f, [28.0, 28.0])
                });
                l.expect = ids.map(|v| v.into_iter().collect());
            }
            Do::Group => {
                if chosen.is_empty() {
                    return;
                }
                let names: Vec<&str> = p.nodes.iter().filter(|n| l.sel.contains(&n.id)).map(|n| n.label.as_str()).collect();
                let name = if names.len() == 1 { format!("{} group", names[0]) } else { "group".to_string() };
                let name = edits::group_name(&here.root, p, &name);
                let id = here.edit(desk, l, "Group", |p| {
                    let id = p.group(&chosen, &name)?;
                    if let Some(NodeKind::Sub(s)) = p.node_mut(id).map(|n| &mut n.kind) {
                        outputs_aside(Arc::make_mut(s));
                    }
                    step_aside(p, Some(l), id);
                    Some(id)
                });
                let id = id.flatten();
                if let Some(id) = id {
                    here.follow(desk, |path| {
                        let mine = path.strip_prefix(here.path)?;
                        Some(if chosen.contains(mine.first()?) { [here.path, &[id], mine].concat() } else { path.to_vec() })
                    });
                    l.expect = Some([id].into());
                    l.rename = None;
                }
            }
            Do::Dissolve => {
                let Some(id) = l.one() else { return };
                let Some(NodeKind::Sub(inner)) = p.node(id).map(|n| n.kind.clone()) else { return };
                if p.node(id).is_some_and(|n| n.off) {
                    desk.notice("Switch it on first: its parts would sound again");
                    return;
                }
                // Its parts come out where they are seen inside.
                let mut auto = std::collections::HashMap::new();
                let scene = crate::parts::nodeface::Scene::new(&inner, &mut auto);
                let places = scene.places();
                let ids = here.edit(desk, l, "Dissolve", |p| {
                    if let Some(NodeKind::Sub(s)) = p.node_mut(id).map(|n| &mut n.kind) {
                        edits::settle(Arc::make_mut(s), &places);
                    }
                    p.dissolve(id)
                });
                let was = inner.nodes.iter().map(|n| n.id).filter(|n| !inner.is_boundary(*n));
                let now: std::collections::HashMap<NodeId, NodeId> = was.zip(ids.iter().flatten().copied()).collect();
                here.follow(desk, |path| match path.strip_prefix(here.path)? {
                    [group, part, rest @ ..] if *group == id => Some([here.path, &[*now.get(part)?], rest].concat()),
                    _ => Some(path.to_vec()),
                });
                l.expect = ids.map(|v| v.into_iter().collect());
            }
            Do::Bypass => {
                let off = !p.nodes.iter().filter(|n| l.sel.contains(&n.id)).all(|n| n.off);
                let sel = l.sel.clone();
                here.edit(desk, l, if off { "Switch off" } else { "Switch on" }, |p| {
                    for id in sel {
                        if !p.is_boundary(id)
                            && let Some(n) = p.node_mut(id)
                        {
                            n.off = off;
                        }
                    }
                });
            }
            Do::Rename => {
                if let Some(n) = l.one().and_then(|i| p.node(i)) {
                    l.rename = Some((n.id, shown_name(p, n)));
                }
            }
            Do::NameIt(id, name) => self.name_it(desk, here, l, id, name.trim()),
            Do::DiveSelected => {
                if let Some(id) = l.one() {
                    self.enter(ui, desk, stage, here, l, id);
                }
            }
            Do::Dive(path) => desk.dive(crate::desk::Place::Patch { device: here.device, path }),
            Do::Tidy => {
                let fresh = l.scene.arranged();
                // Hold the picture still: the middle stays the middle.
                let old = l.scene.bounds.center();
                let boxes = l.scene.items.iter().filter_map(|i| {
                    let q = fresh.get(&i.id)?;
                    Some(rect(q[0], q[1], i.face.size.x, i.face.size.y))
                });
                let new = boxes.reduce(|a, b| a.union(b)).map_or(old, |b| b.center());
                let by = vec2((old.x - new.x).round(), (old.y - new.y).round());
                for i in &l.scene.items {
                    if let Some(q) = fresh.get(&i.id) {
                        l.glide.insert(i.id, i.at - (vec2(q[0], q[1]) + by));
                    }
                }
                let places = fresh.into_iter().map(|(k, q)| (k, [q[0] + by.x, q[1] + by.y])).collect();
                desk.rewire("Tidy", here.device, here.path, |p| {
                    for n in &mut p.nodes {
                        if !l.scene.docked.contains_key(&n.id) {
                            n.pos = None;
                        }
                    }
                    edits::settle(p, &places);
                });
            }
            Do::Fit => {
                let chosen = l.scene.items.iter().filter(|i| l.sel.contains(&i.id)).map(|i| i.rect()).reduce(|a, b| a.union(b));
                let close = chosen.map(|world| super::close_up(stage, world));
                // Again: from there to everything.
                let there = |c: &innards_ui::widgets::Canvas| (c.zoom / l.canvas.zoom - 1.0).abs() < 0.01 && c.center.distance(l.canvas.center) * c.zoom < 3.0;
                l.canvas = close.filter(|c| !there(c)).unwrap_or_else(|| overview(stage, l.scene.bounds));
            }
            Do::SelectAll => l.sel = l.scene.index.keys().copied().collect(),
            Do::Select(id) => {
                l.sel = [id].into();
                l.cable = None;
                if let Some(i) = l.scene.get(id) {
                    l.canvas.center = i.rect().center();
                }
            }
            Do::SaveDevice => {
                self.save = true;
                ui.request_redraw();
            }
            Do::Inspector => self.inspector.open = !self.inspector.open,
            Do::ShowInspector => self.inspector.open = true,
            Do::Listen(port) => {
                let to = Listen { device: here.device, path: here.path.to_vec(), port };
                let same = desk.listening() == Some(&to);
                desk.listen_to((!same).then_some(to));
            }
            Do::ListenSelected => {
                let Some(id) = l.one() else { return };
                let i = self.inspector.output(id).min(p.node(id).map_or(0, |n| n.kind.num_outputs().saturating_sub(1)));
                let port = match p.node(id).map(|n| &n.kind) {
                    Some(NodeKind::Output(_)) => p.edge_into(Port { node: id, port: 0 }).map(|e| e.from),
                    _ => Some(Port { node: id, port: i }),
                };
                if let Some(port) = port {
                    self.run(ui, desk, stage, here, l, Do::Listen(port));
                }
            }
            Do::StopListening => desk.listen_to(None),
            Do::Expose(to) => self.expose(desk, here, l, to),
            Do::ExposeHere => match input_at(l, l.pointer) {
                Some(to) => self.expose(desk, here, l, to),
                None => desk.notice("Point at an input first, then press P to make it a knob"),
            },
            Do::Start => {
                let new = here.edit(desk, l, "Start with a simple voice", |p| {
                    let new = connect::simple_voice(p);
                    new.iter().flatten().for_each(|id| step_aside(p, Some(l), *id));
                    new
                });
                l.expect = Some(HashSet::new());
                l.fit = new.is_some();
            }
            Do::Keep(id) => {
                let Some(n) = p.node(id) else { return };
                let NodeKind::Sub(s) = &n.kind else { return };
                let mut s = (**s).clone();
                let known = s.meta.from.clone();
                s.meta.from.extend(edits::owed(&here.root, here.path).into_iter().filter(|o| !known.contains(o)));
                match desk.library.save_part(&s, &n.label, &desk.p) {
                    Ok(name) => desk.notice(format!("“{name}” is among the parts now, for every device")),
                    Err(e) => desk.complain(format!("Couldn't keep it: {e}")),
                }
            }
            Do::Alike => {
                let Some(this) = patch_at(&here.root, here.path).cloned() else { return };
                let (this, device) = (Arc::new(this), here.device);
                let n = desk.edit("Change all copies", |project| {
                    project.device_mut(device).map_or(0, |d| edits::make_alike(&mut d.patch, here.path, &this))
                });
                let copies = if n == 1 { "The other copy is".to_string() } else { format!("The {n} other copies are") };
                desk.notice(format!("{copies} the same as this one now"));
            }
            Do::SideChain => {
                let at = p.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Input(_))).filter_map(|n| l.scene.get(n.id)).map(|i| i.rect());
                let below = at.reduce(|a, b| a.union(b)).map_or([l.pointer.x, l.pointer.y], |b| [b.x, b.bottom() + 40.0]);
                let ids = here.edit(desk, l, "Add side chain", |p| {
                    let ids = [("side l", 0.0), ("side r", 50.0)].map(|(n, y)| p.add_input(n, [below[0], below[1] + y]));
                    ids.iter().for_each(|id| step_aside(p, Some(l), *id));
                    ids
                });
                l.expect = ids.map(|i| i.into());
                desk.notice("Pick the track with the headphones on the front");
            }
            Do::Tame(edges, prim, v) => {
                let label = crate::parts::nodeface::title(&NodeKind::Prim(prim.clone())).to_lowercase();
                let places: Vec<[f32; 2]> = edges.iter().map(|e| middle_of(l, *e)).collect();
                let ids = here.edit(desk, l, if v.is_some() { "Turn it down" } else { "Tame the loop" }, |p| {
                    let mut ids = Vec::new();
                    for (e, at) in edges.iter().zip(places) {
                        let id = edits::insert(p, *e, &label, NodeKind::Prim(prim.clone()), at);
                        if let Some(v) = v {
                            edits::set_input(p, Port { node: id, port: 1 }, v);
                        }
                        make_room(p, l, id, *e);
                        ids.push(id);
                    }
                    ids
                });
                l.expect = ids.map(|v| v.into_iter().collect());
                self.trouble = None;
            }
            Do::Fetch(id) => {
                // Where things are seen is where they stay.
                let places = l.scene.places();
                let mine = id != here.device && here.path.is_empty();
                if let Some(synth) = inside::move_in(desk, id, mine.then_some(&places)) {
                    l.fit = true;
                    if id == here.device {
                        // It was open: go on where it is now.
                        desk.go([crate::desk::Place::Patch { device: synth, path: vec![] }]);
                    }
                }
            }
            Do::IntoVoice(id, enter) => {
                let places = l.scene.places();
                let (device, path) = (here.device, here.path);
                let mut root = here.root.clone();
                let name = p.node(id).map_or(String::new(), crate::parts::nodeface::name_of);
                match inside::inside(&root, path, id) {
                    Some(now) if now == enter => {
                        let why = if enter { "is in the voice already" } else { "is shared by all keys already" };
                        return desk.notice(format!("“{name}” {why}"));
                    }
                    Some(_) => {}
                    None => return desk.complain(format!("“{name}” is not in the way of the sound from the voices to the output.")),
                }
                if let Some(p) = innards_engine::patch_at_mut(&mut root, path) {
                    edits::settle(p, &places);
                }
                match if enter { inside::enter(&mut root, id) } else { inside::leave(&mut root, id) } {
                    Ok(text) => {
                        let was = desk.studio.error(device).is_some();
                        desk.edit(if enter { "Move into the voice" } else { "Take out of the voice" }, |p| {
                            if let Some(d) = p.device_mut(device) {
                                d.patch = root;
                            }
                        });
                        if desk.studio.error(device).is_some() && !was {
                            desk.undo();
                            return desk.complain("The wiring wouldn't work like that, so it stays as it was.");
                        }
                        l.expect = Some([id].into());
                        l.fit = true;
                        desk.notice(text);
                    }
                    Err(why) => desk.complain(why),
                }
            }
            Do::ResetInput(to) => {
                here.edit(desk, l, "Reset value", |p| p.disconnect(to));
            }
            Do::FreeNumber(to) => {
                let at = l.input(to).unwrap_or(l.pointer);
                here.edit(desk, l, "Show number", |p| {
                    if let Some(e) = p.edge_into(to)
                        && let Some(n) = p.node_mut(e.from.node)
                    {
                        n.pos = Some([(at.x - 110.0).round(), (at.y - 13.0).round()]);
                    }
                });
            }
            Do::KnobToNumber(id) => {
                let Some(NodeKind::Prim(Prim::Param(s))) = p.node(id).map(|n| &n.kind) else { return };
                let v = here.knob(desk, &s.name, s.default);
                let name = s.name.clone();
                let places = l.scene.places();
                let (device, path) = (here.device, here.path);
                desk.edit("Turn into a number", |project| {
                    let Some(d) = project.device_mut(device) else { return };
                    if let Some(p) = innards_engine::patch_at_mut(&mut d.patch, path) {
                        edits::settle(p, &places);
                        edits::knob_to_number(p, id, v);
                    }
                    let mut left = HashSet::new();
                    edits::knob_names(&d.patch, &mut left);
                    if !left.contains(&name) {
                        edits::hide_from_front(Arc::make_mut(&mut d.patch), &name);
                    }
                });
            }
        }
    }

    fn name_it(&mut self, desk: &mut Desk, here: &Here, l: &mut Level, id: NodeId, name: &str) {
        let p = here.patch();
        let Some(n) = p.node(id) else { return };
        if name.is_empty() || shown_name(p, n) == name {
            return;
        }
        match &n.kind {
            NodeKind::Prim(Prim::Param(s)) => {
                let mut taken = HashSet::new();
                edits::knob_names(&here.root, &mut taken);
                if taken.contains(name) {
                    return desk.complain(format!("There is already a knob called {name}"));
                }
                let new = ParamSpec { name: name.into(), ..s.clone() };
                respec(desk, here, &s.name, new);
            }
            NodeKind::Input(i) | NodeKind::Output(i) => {
                let (i, input) = (*i, matches!(n.kind, NodeKind::Input(_)));
                let clash = if input { &p.inputs } else { &p.outputs }.iter().any(|x| x == name);
                if clash {
                    return desk.complain(format!("{name} is already taken"));
                }
                here.edit(desk, l, "Rename", |p| {
                    let list = if input { &mut p.inputs } else { &mut p.outputs };
                    if let Some(x) = list.get_mut(i) {
                        *x = name.into();
                    }
                    if let Some(n) = p.node_mut(id) {
                        n.label = format!("{}:{name}", if input { "in" } else { "out" });
                    }
                });
            }
            _ => {
                here.edit(desk, l, "Rename", |p| {
                    let name = p.fresh_label(&name.replace('/', "·"));
                    if let Some(n) = p.node_mut(id) {
                        // A group has no other name than this one.
                        if let NodeKind::Sub(s) = &mut n.kind
                            && s.meta.category.is_empty()
                        {
                            Arc::make_mut(s).name = name.clone();
                        }
                        n.label = name;
                    }
                });
                here.follow(desk, |path| Some(path.to_vec()));
            }
        }
    }

    /// Give an input a knob on the front of the device.
    fn expose(&mut self, desk: &mut Desk, here: &Here, l: &mut Level, to: Port) {
        let p = here.patch();
        // What is swept keeps its sweep: the knob goes in front of it.
        let to = connect::set_point(p, to);
        let Some((range, unit, default, doc)) = input_facts(p, to) else { return };
        let socket = l.scene.get(to.node).and_then(|i| i.face.inputs.get(to.port));
        let value = match socket.and_then(|s| s.rest.as_ref()) {
            Some(r) => r.value,
            None => p.edge_into(to).map_or(default, |e| self.value_at(desk, here, e.from)),
        };
        let named = matches!(p.node(to.node).map(|n| &n.kind), Some(NodeKind::Prim(Prim::Kernel(_) | Prim::Circuit { .. }) | NodeKind::Sub(_)));
        let mut taken = HashSet::new();
        edits::knob_names(&here.root, &mut taken);
        let node = p.node(to.node).map_or(String::new(), |n| n.label.clone());
        let base = if named { connect::purpose(p, to) } else { "amount".into() };
        let name = [base.clone(), format!("{node} {base}")].into_iter().chain((2..).map(|i| format!("{base} {i}"))).find(|n| !taken.contains(n)).unwrap_or(base);
        let range = if named { range } else { crate::parts::nodeface::free_range(value) };
        let curve = if range.min > 0.0 && range.max / range.min >= 50.0 { Curve::Log } else { Curve::Linear };
        use innards_engine::Unit as E;
        use innards_ui::widgets::Unit as U;
        let unit = match unit {
            U::Hz => E::Hz,
            U::Seconds => E::Seconds,
            U::Db => E::Db,
            U::Semitones => E::Semitones,
            U::Cents => E::Cents,
            U::Percent => E::Percent,
            _ => E::None,
        };
        let spec = ParamSpec { curve, unit, doc, ..ParamSpec::new(&name, value.clamp(range.min, range.max), range.min, range.max) };
        let at = l.input(to).unwrap_or(l.pointer);
        let places = l.scene.places();
        let (device, path) = (here.device, here.path);
        let section = here.root.meta.sections.last().map_or("Knobs".to_string(), |s| s.title.clone());
        let id = desk.edit("Make a knob", |project| {
            forget_knobs(project, device, &[name.clone()].into());
            let d = project.device_mut(device)?;
            let p = innards_engine::patch_at_mut(&mut d.patch, path)?;
            edits::settle(p, &places);
            let id = edits::add_knob(p, to, spec, [(at.x - 240.0).round(), (at.y - 17.0).round()]);
            step_aside(p, Some(l), id);
            edits::show_on_front(Arc::make_mut(&mut d.patch), &name, &section);
            Some(id)
        });
        if let Some(id) = id {
            l.expect = Some([id].into());
            self.inspector.open = true;
            desk.notice(format!("New knob “{name}” in the section {section}"));
        }
    }

    /// Put something from the finder where it was asked for.
    pub(super) fn place(&mut self, desk: &mut Desk, here: &Here, l: &mut Level, pick: Pick, purpose: Purpose, at: Vec2) {
        let kind = match pick {
            Pick::Kind(k) => k,
            Pick::Stock(id) => match innards_devices::patch(id) {
                Some(p) => NodeKind::Sub(p),
                None => return,
            },
            // Its sounds come into the song with it.
            Pick::Own(saved, _) => match desk.load_own(&saved) {
                Ok(p) => NodeKind::Sub(p),
                Err(e) => return desk.complain(format!("Can't read “{}”: {e}", saved.name)),
            },
        };
        let kind = match kind {
            // There are no keys to be touched in an effect.
            NodeKind::Sub(s) if !here.site().instrument && s.meta.category == innards_devices::blocks::CATEGORY && s.name == "amplifier" => NodeKind::Sub(innards_devices::blocks::plain_amplifier()),
            k => k,
        };
        let label = match &kind {
            NodeKind::Prim(p) => match p {
                Prim::Kernel(k) if matches!(k.kind.as_str(), "adsr" | "ahd" | "env.points") => "envelope".into(),
                Prim::Kernel(k) => k.def().map_or(k.kind.clone(), |d| d.title.to_lowercase()),
                Prim::Param(_) => "knob".into(),
                Prim::Const(_) => "number".into(),
                _ => crate::parts::nodeface::title(&kind).to_lowercase(),
            },
            _ => crate::parts::nodeface::title(&kind).to_lowercase(),
        };
        let at = [(at.x / 4.0).round() * 4.0, (at.y / 4.0).round() * 4.0];
        // Knobs are global by name: a new one needs its own.
        let mut taken = HashSet::new();
        edits::knob_names(&here.root, &mut taken);
        let fresh = |kind: NodeKind, label: &str| match kind {
            NodeKind::Prim(Prim::Param(mut s)) => {
                s.name = (1..).map(|i| if i == 1 { label.to_string() } else { format!("{label} {i}") }).find(|n| !taken.contains(n)).unwrap_or_default();
                (s.name.clone(), NodeKind::Prim(Prim::Param(s)))
            }
            NodeKind::Sub(s) => {
                let mut inside = HashSet::new();
                edits::knob_names(&s, &mut inside);
                (label.to_string(), NodeKind::Sub(own_knobs(s, label, &inside, &taken)))
            }
            k => (label.to_string(), k),
        };
        let (label, kind) = fresh(kind, &label);
        let knob = matches!(kind, NodeKind::Prim(Prim::Param(_))).then(|| label.clone());
        let mut new_knobs = HashSet::new();
        match &kind {
            NodeKind::Prim(Prim::Param(s)) => _ = new_knobs.insert(s.name.clone()),
            NodeKind::Sub(s) => edits::knob_names(s, &mut new_knobs),
            _ => {}
        }
        let mut told = None;
        let id = match purpose {
            Purpose::Place => here.edit(desk, l, &format!("Add {label}"), |p| {
                let label = p.fresh_label(&label);
                let id = p.add_node(label, kind, at);
                connect::set_rest(p, id);
                step_aside(p, Some(l), id);
                supply(p, l, here, id, None);
                id
            }),
            Purpose::Wire { fixed, out } => here.edit(desk, l, &format!("Add {label}"), |p| {
                let label = p.fresh_label(&label);
                let id = p.add_node(label, kind, at);
                connect::set_rest(p, id);
                let port = best_port(p, id, fixed, out);
                let size = face_size(p, id, port, out);
                if let Some(n) = p.node_mut(id) {
                    // The new socket ends up under the pointer.
                    n.pos = Some([at[0] - if out { 0.0 } else { size.0 }, at[1] - size.1]);
                }
                let new = Port { node: id, port };
                let done = if out { connect::plug(p, here.site(), fixed, new) } else { connect::plug(p, here.site(), new, fixed) };
                told = done.told;
                step_aside(p, Some(l), id);
                done.new.iter().for_each(|n| step_aside(p, Some(l), *n));
                supply(p, l, here, id, out.then_some(port));
                id
            }),
            Purpose::Insert(e) => {
                let at = middle_of(l, e);
                here.edit(desk, l, &format!("Insert {label}"), |p| {
                    let id = edits::insert(p, e, &label, kind, at);
                    connect::set_rest(p, id);
                    connect::both_through(p, id, e);
                    make_room(p, l, id, e);
                    supply(p, l, here, id, None);
                    id
                })
            }
            Purpose::Swap(id) => here.edit(desk, l, &format!("Swap for {label}"), |p| {
                let was = face_of(p, id).map(|f| f.size);
                let new = edits::swap(p, id, kind, &label);
                if let Some(was) = was {
                    spread_out(p, id, was);
                }
                // What stands in a cable now, as if put there by hand.
                for (n, e) in new {
                    make_room(p, l, n, e);
                }
                id
            }),
        };
        let Some(id) = id else { return };
        if !new_knobs.is_empty() {
            desk.extend(|p| forget_knobs(p, here.device, &new_knobs));
        }
        if let Some(text) = told {
            desk.notice(text);
        }
        l.expect = Some([id].into());
        l.cable = None;
        let new = desk.p.device(here.device).and_then(|d| patch_at(&d.1.patch, here.path)).and_then(|p| Some((p.node(id)?.pos?, face_of(p, id)?.size)));
        if let Some((at, size)) = new {
            l.reveal(self.stage, rect(at[0], at[1], size.x, size.y));
        }
        if let Some(k) = knob {
            let section = here.root.meta.sections.last().map_or("Knobs".to_string(), |s| s.title.clone());
            // Part of the same step.
            let device = here.device;
            desk.extend(|p| {
                if let Some(d) = p.device_mut(device) {
                    edits::show_on_front(Arc::make_mut(&mut d.patch), &k, &section);
                }
            });
            self.inspector.open = true;
        }
    }
}

/// The input whose row is at `q`.
fn input_at(l: &Level, q: Vec2) -> Option<Port> {
    let i = l.scene.items.iter().find(|i| i.rect().inset(-14.0).contains(q))?;
    let far = |s: &crate::parts::nodeface::Socket| (i.at.y + s.at.y - q.y).abs();
    let (k, s) = i.face.inputs.iter().enumerate().min_by(|a, b| far(a.1).total_cmp(&far(b.1)))?;
    (far(s) < 12.0).then_some(Port { node: i.id, port: k })
}

/// Parts from elsewhere: knobs whose names mean something else here get new
/// ones. Tells the knobs this device doesn't have yet, by old and new name.
fn welcome(root: &Patch, f: innards_engine::Fragment) -> (innards_engine::Fragment, Vec<(String, String)>) {
    let (mut mine, mut theirs) = (HashSet::new(), HashSet::new());
    edits::knob_names(root, &mut mine);
    let mut p = Patch { nodes: f.nodes, edges: f.edges, ..Patch::default() };
    edits::knob_names(&p, &mut theirs);
    let mut names: Vec<String> = theirs.iter().cloned().collect();
    names.sort();
    let mut new = Vec::new();
    for name in names {
        let Some(spec) = find_knob(&p, &name) else { continue };
        match find_knob(root, &name) {
            // The very same knob: one hand for both.
            Some(s) if s == spec => {}
            Some(_) => {
                let free = (2..).map(|i| format!("{name} {i}")).find(|n| !mine.contains(n) && !theirs.contains(n)).unwrap_or_default();
                edits::respec(&mut p, &name, &ParamSpec { name: free.clone(), ..spec });
                mine.insert(free.clone());
                new.push((name, free));
            }
            None => new.push((name.clone(), name)),
        }
    }
    (innards_engine::Fragment { nodes: p.nodes, edges: p.edges, from: f.from }, new)
}

/// Give a new part what the keys and the song have for it.
fn supply(p: &mut Patch, l: &Level, here: &Here, id: NodeId, taken: Option<usize>) {
    for n in connect::feed(p, here.site(), id, taken) {
        step_aside(p, Some(l), n);
    }
}

/// A stock device inside another one keeps its knobs apart by prefixing
/// those whose names are in use.
fn own_knobs(s: Arc<Patch>, label: &str, inside: &HashSet<String>, taken: &HashSet<String>) -> Arc<Patch> {
    let clash: Vec<&String> = inside.iter().filter(|n| taken.contains(*n)).collect();
    if clash.is_empty() {
        return s;
    }
    let mut p = (*s).clone();
    for name in clash {
        if let Some(spec) = find_knob(&p, name) {
            let new = (1..)
                .map(|i| if i == 1 { format!("{label} {name}") } else { format!("{label} {i} {name}") })
                .find(|n| !taken.contains(n) && !inside.contains(n))
                .unwrap_or_default();
            edits::respec(&mut p, name, &ParamSpec { name: new, ..spec });
        }
    }
    Arc::new(p)
}

fn find_knob(p: &Patch, name: &str) -> Option<ParamSpec> {
    p.nodes.iter().find_map(|n| match &n.kind {
        NodeKind::Prim(Prim::Param(s)) if s.name == name => Some(s.clone()),
        NodeKind::Sub(s) => find_knob(s, name),
        _ => None,
    })
}

/// Change a knob everywhere: in the wiring, on the front, its setting and
/// its automation.
pub(super) fn respec(desk: &mut Desk, here: &Here, name: &str, new: ParamSpec) {
    let device = here.device;
    desk.edit(if new.name == name { "Change knob" } else { "Rename knob" }, |p| change_knob(p, device, name, &new));
}

pub(super) fn change_knob(p: &mut innards_song::Project, device: u64, name: &str, new: &ParamSpec) {
    if let Some(d) = p.device_mut(device) {
        edits::respec(Arc::make_mut(&mut d.patch), name, new);
        if let Some(v) = d.params.remove(name) {
            d.params.insert(new.name.clone(), v.clamp(new.min, new.max));
        }
        if let Some(c) = d.links.remove(name) {
            d.links.insert(new.name.clone(), c);
        }
    }
    if name == new.name {
        return;
    }
    let ids: Vec<u64> = p.all_tracks().map(|t| t.id).collect();
    for id in ids {
        let mine = |t: &Target| matches!(t, Target::Param { device: d, name: n } if *d == device && n == name);
        if p.track(id).is_some_and(|t| t.automation.iter().any(|a| mine(&a.target)))
            && let Some(t) = p.track_mut(id)
        {
            for a in t.automation.iter_mut().filter(|a| mine(&a.target)) {
                a.target = Target::Param { device, name: new.name.clone() };
            }
        }
    }
}

/// These knobs are new, though there may have been others with their names:
/// neither settings nor automation of those are meant for them.
pub(super) fn forget_knobs(p: &mut innards_song::Project, device: u64, names: &HashSet<String>) {
    if let Some(d) = p.device_mut(device) {
        d.params.retain(|n, _| !names.contains(n));
        d.links.retain(|n, _| !names.contains(n));
    }
    let old = |t: &Target| matches!(t, Target::Param { device: d, name } if *d == device && names.contains(name));
    let ids: Vec<u64> = p.all_tracks().filter(|t| t.automation.iter().any(|a| old(&a.target))).map(|t| t.id).collect();
    for id in ids {
        if let Some(t) = p.track_mut(id) {
            t.automation.retain(|a| !old(&a.target));
        }
    }
}

fn shown_name(p: &Patch, n: &innards_engine::Node) -> String {
    match &n.kind {
        NodeKind::Input(i) => p.inputs.get(*i).cloned().unwrap_or_default(),
        NodeKind::Output(i) => p.outputs.get(*i).cloned().unwrap_or_default(),
        NodeKind::Prim(Prim::Param(s)) => s.name.clone(),
        _ => n.label.clone(),
    }
}

fn shift(p: &mut Patch, ids: &HashSet<NodeId>, by: Vec2) {
    for n in p.nodes.iter_mut().filter(|n| ids.contains(&n.id)) {
        if let Some(q) = &mut n.pos {
            *q = [q[0] + by.x, q[1] + by.y];
        }
    }
}

/// A copy with the places nodes are drawn at.
fn fragment(p: &Patch, l: &Level, ids: &[NodeId]) -> innards_engine::Fragment {
    let mut f = p.copy(ids);
    for n in &mut f.nodes {
        n.pos = n.pos.or(l.scene.get(n.id).map(|i| [i.at.x, i.at.y]));
    }
    f
}

fn middle_of(l: &Level, e: Edge) -> [f32; 2] {
    let (a, b) = (l.output(e.from).unwrap_or(l.pointer), l.input(e.to).unwrap_or(l.pointer));
    let c = (a + b) * 0.5;
    [(c.x - 42.0).round(), (c.y - 18.0).round()]
}

/// Push apart what is right of a part that was put into a short cable.
fn make_room(p: &mut Patch, l: &Level, id: NodeId, e: Edge) {
    let size = face_size(p, id, 0, true);
    let width = face_width(p, id);
    // Where things will be, not where they are sliding right now.
    let end = |q: Port, out: bool| {
        let n = p.node(q.node)?.pos.zip(face_of(p, q.node));
        let at = n.and_then(|(at, f)| Some(vec2(at[0], at[1]) + if out { f.outputs.get(q.port) } else { f.inputs.get(q.port) }?.at));
        at.or_else(|| if out { l.output(q) } else { l.input(q) })
    };
    let (Some(a), Some(b)) = (end(e.from, true), end(e.to, false)) else { return };
    let gap = 36.0;
    let y = [a.y - size.1, b.y - size.1];
    let at = [a.x + gap, (y[0] + y[1]) * 0.5];
    let missing = width + 2.0 * gap - (b.x - a.x);
    if b.x < a.x {
        step_aside(p, Some(l), id);
        return;
    }
    if missing > 0.0 {
        for n in p.nodes.iter_mut().filter(|n| n.id != id) {
            if let Some(q) = &mut n.pos
                && q[0] >= b.x - 2.0
            {
                q[0] += missing;
            }
        }
    }
    let x = if missing > 0.0 { at[0] } else { (a.x + b.x - width) * 0.5 };
    if let Some(n) = p.node_mut(id) {
        n.pos = Some([x.round(), at[1].round()]);
    }
    step_aside(p, Some(l), id);
}

/// The outputs of a new group stand right of its widest part.
fn outputs_aside(p: &mut Patch) {
    let is_out = |n: &innards_engine::Node| matches!(n.kind, NodeKind::Output(_));
    let ends = p.nodes.iter().filter(|n| !is_out(n)).filter_map(|n| Some(n.pos?[0] + face_width(p, n.id)));
    let Some(right) = ends.reduce(f32::max) else { return };
    let first = p.nodes.iter().filter(|n| is_out(n)).filter_map(|n| Some(n.pos?[0])).reduce(f32::min).unwrap_or(right);
    let more = right + 80.0 - first;
    if more > 0.0 {
        p.nodes.iter_mut().filter(|n| is_out(n)).filter_map(|n| n.pos.as_mut()).for_each(|q| q[0] += more);
    }
}

/// A part that has grown pushes away what is right of it and below.
fn spread_out(p: &mut Patch, id: NodeId, was: Vec2) {
    let (Some(at), Some(face)) = (p.node(id).and_then(|n| n.pos), face_of(p, id)) else { return };
    let grown = face.size - was;
    for n in p.nodes.iter_mut().filter(|n| n.id != id) {
        let Some(q) = &mut n.pos else { continue };
        if grown.x > 0.0 && q[0] >= at[0] + was.x - 2.0 {
            q[0] += grown.x;
        } else if grown.y > 0.0 && q[1] >= at[1] + was.y - 2.0 && q[0] < at[0] + face.size.x {
            q[1] += grown.y;
        }
    }
}

/// Move a new part to the nearest place where it covers nothing.
pub(super) fn step_aside(p: &mut Patch, l: Option<&Level>, id: NodeId) {
    const AIR: f32 = 14.0;
    let (Some(want), Some(face)) = (p.node(id).and_then(|n| n.pos), face_of(p, id)) else { return };
    let boxes: Vec<Rect> = p
        .nodes
        .iter()
        .filter(|n| n.id != id)
        .filter_map(|n| Some((n.pos?, l.and_then(|l| l.scene.get(n.id)).map(|i| i.face.size).or_else(|| Some(face_of(p, n.id)?.size))?)))
        .map(|(q, size)| rect(q[0], q[1], size.x, size.y).inset(-AIR))
        .collect();
    let want = vec2(want[0], want[1]);
    let free = |q: Vec2| !boxes.iter().any(|b| b.intersects(rect(q.x, q.y, face.size.x, face.size.y)));
    if free(want) {
        return;
    }
    // The nearest gap touches a box on one side at least.
    let xs = boxes.iter().flat_map(|b| [b.x - face.size.x - 1.0, b.right() + 1.0]).chain([want.x]);
    let ys: Vec<f32> = boxes.iter().flat_map(|b| [b.y - face.size.y - 1.0, b.bottom() + 1.0]).chain([want.y]).collect();
    let all = xs.flat_map(|x| ys.iter().map(move |y| vec2(x, *y)));
    let best = all.filter(|q| free(*q)).min_by(|a, b| a.distance(want).total_cmp(&b.distance(want)));
    if let (Some(q), Some(n)) = (best, p.node_mut(id)) {
        n.pos = Some([q.x.round(), q.y.round()]);
    }
}

pub(super) fn face_of(p: &Patch, id: NodeId) -> Option<crate::parts::nodeface::Face> {
    let n = p.node(id)?;
    Some(crate::parts::nodeface::Face::new(p, n, &|i| p.edge_into(Port { node: id, port: i }).is_none().then_some(None)))
}

/// Width of a node and height of one of its sockets.
fn face_size(p: &Patch, id: NodeId, port: usize, input: bool) -> (f32, f32) {
    face_of(p, id).map_or((0.0, 0.0), |f| {
        let s = if input { f.inputs.get(port) } else { f.outputs.get(port) };
        (f.size.x, s.map_or(0.0, |s| s.at.y))
    })
}
fn face_width(p: &Patch, id: NodeId) -> f32 {
    face_of(p, id).map_or(0.0, |f| f.size.x)
}

/// The socket of a new node that suits a cable from (or to) `fixed`.
fn best_port(p: &Patch, id: NodeId, fixed: Port, out: bool) -> usize {
    let role = |n: NodeId, port: usize, input: bool| {
        let f = face_of(p, n)?;
        let s = if input { f.inputs.get(port) } else { f.outputs.get(port) };
        s.map(|s| s.role)
    };
    let want = role(fixed.node, fixed.port, !out).unwrap_or(Role::Audio);
    let n = p.node(id).map_or(0, |n| if out { n.kind.num_inputs() } else { n.kind.num_outputs() });
    // The same name is the best sign that two things belong together.
    let name = if out { p.output_name(fixed) } else { p.input_name(fixed) };
    let named = (0..n).find(|i| {
        let q = Port { node: id, port: *i };
        (if out { p.input_name(q) } else { p.output_name(q) }) == name
    });
    named.or((0..n).find(|i| role(id, *i, out) == Some(want))).unwrap_or(0)
}

/// Remove an input or output of the patch itself: tells which it was
/// (`true` for an input). The ones after it move up.
pub(super) fn remove_port(p: &mut Patch, id: NodeId) -> Option<(bool, usize)> {
    let kind = p.node(id)?.kind.clone();
    p.remove_node(id);
    for n in &mut p.nodes {
        match (&mut n.kind, &kind) {
            (NodeKind::Input(i), NodeKind::Input(gone)) | (NodeKind::Output(i), NodeKind::Output(gone)) if *i > *gone => *i -= 1,
            _ => {}
        }
    }
    match kind {
        NodeKind::Input(i) if i < p.inputs.len() => {
            p.inputs.remove(i);
            Some((true, i))
        }
        NodeKind::Output(i) if i < p.outputs.len() => {
            p.outputs.remove(i);
            Some((false, i))
        }
        _ => None,
    }
}

/// Socket `i` of a sub-patch is gone: drop its cables, move up the others.
fn close_gap(p: &mut Patch, id: NodeId, input: bool, i: usize) {
    let end = |e: &Edge| if input { e.to } else { e.from };
    p.edges.retain(|e| end(e) != Port { node: id, port: i });
    for e in &mut p.edges {
        let q = if input { &mut e.to } else { &mut e.from };
        if q.node == id && q.port > i {
            q.port -= 1;
        }
    }
}
