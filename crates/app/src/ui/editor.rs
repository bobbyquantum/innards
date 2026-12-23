//! The patch editor: one level of the hierarchy at a time, with the ability
//! to open any device and edit its insides.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use innards_engine::library::{Library, fm_voice};
use innards_engine::{
    CompileInfo, NodeId, NodeKind, Patch, Port, Prim, Signal, level_key, node_key, patch_at,
    patch_at_mut,
};

use super::theme as t;
use crate::gfx::{Painter, Rect, with_alpha};

const HEADER: f32 = 22.0;
const ROW: f32 = 17.0;
const PORT_HIT: f32 = 9.0;
const DOUBLE_CLICK: Duration = Duration::from_millis(350);

#[derive(Clone, Copy, Debug)]
pub struct View {
    pub pan: [f32; 2],
    pub zoom: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Delete,
    Enter,
    Tab,
    Undo,
    Redo,
    Fit,
}

enum Drag {
    None,
    Pan {
        last: [f32; 2],
    },
    Node {
        id: NodeId,
        grab: [f32; 2],
        pos: [f32; 2],
        moved: bool,
    },
    Cable {
        from: Port,
    },
}

enum Entry {
    Prim(Prim),
    Device(Arc<Patch>),
}

struct Palette {
    at: [f32; 2],
    world: [f32; 2],
    hover: Option<usize>,
}

struct Geom {
    rect: Rect,
    ins: Vec<[f32; 2]>,
    outs: Vec<[f32; 2]>,
}

pub struct Editor {
    pub root: Arc<Patch>,
    pub path: Vec<NodeId>,
    views: HashMap<Vec<NodeId>, View>,
    auto_pos: HashMap<(u64, NodeId), [f32; 2]>,
    drag: Drag,
    cursor: [f32; 2],
    selected: Option<NodeId>,
    palette: Option<Palette>,
    entries: Vec<Entry>,
    undo: Vec<Arc<Patch>>,
    redo: Vec<Arc<Patch>>,
    dirty: bool,
    last_click: Option<(Instant, Option<NodeId>)>,
    last_value_edit: Option<Instant>,
    area: Rect,
}

impl Editor {
    pub fn new(root: Arc<Patch>) -> Self {
        let lib = Library::new();
        let mut entries: Vec<Entry> = vec![
            Entry::Device(lib.sine.clone()),
            Entry::Device(lib.phasor.clone()),
            Entry::Device(lib.adsr.clone()),
            Entry::Device(lib.mtof.clone()),
            Entry::Device(lib.onepole_lp.clone()),
            Entry::Device(lib.time_to_coef.clone()),
            Entry::Device(fm_voice(&lib, false)),
            Entry::Device(fm_voice(&lib, true)),
        ];
        entries.extend(Prim::palette().into_iter().map(Entry::Prim));
        Self {
            root,
            path: Vec::new(),
            views: HashMap::new(),
            auto_pos: HashMap::new(),
            drag: Drag::None,
            cursor: [0.0; 2],
            selected: None,
            palette: None,
            entries,
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
            last_click: None,
            last_value_edit: None,
            area: Rect::default(),
        }
    }

    /// True once after any change that needs a recompile.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn level(&self) -> &Patch {
        patch_at(&self.root, &self.path).unwrap_or(&self.root)
    }

    fn level_mut(&mut self) -> &mut Patch {
        // path is kept valid by `fix_path`
        patch_at_mut(&mut self.root, &self.path).expect("valid path")
    }

    fn checkpoint(&mut self) {
        self.undo.push(self.root.clone());
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn fix_path(&mut self) {
        while patch_at(&self.root, &self.path).is_none() {
            self.path.pop();
        }
        if let Some(sel) = self.selected
            && self.level().node(sel).is_none()
        {
            self.selected = None;
        }
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.root, prev));
            self.fix_path();
            self.dirty = true;
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.root, next));
            self.fix_path();
            self.dirty = true;
        }
    }

    pub fn breadcrumbs(&self) -> Vec<String> {
        let mut out = vec![self.root.name.clone()];
        let mut cur: &Patch = &self.root;
        for id in &self.path {
            let Some(n) = cur.node(*id) else { break };
            out.push(n.label.clone());
            if let NodeKind::Sub(p) = &n.kind {
                cur = p;
            }
        }
        out
    }

    pub fn go_to_depth(&mut self, depth: usize) {
        self.path.truncate(depth);
        self.selected = None;
        self.palette = None;
    }

    fn enter(&mut self, id: NodeId) {
        if matches!(self.level().node(id).map(|n| &n.kind), Some(NodeKind::Sub(_))) {
            self.path.push(id);
            self.selected = None;
        }
    }

    // ---- geometry ----------------------------------------------------------

    fn view(&mut self) -> View {
        if !self.views.contains_key(&self.path) {
            let v = self.fit_view();
            self.views.insert(self.path.clone(), v);
        }
        self.views[&self.path]
    }

    fn view_mut(&mut self) -> &mut View {
        self.view();
        self.views.get_mut(&self.path).unwrap()
    }

    fn to_world(&self, v: View, p: [f32; 2]) -> [f32; 2] {
        [
            (p[0] - self.area.x - v.pan[0]) / v.zoom,
            (p[1] - self.area.y - v.pan[1]) / v.zoom,
        ]
    }

    fn to_screen(&self, v: View, p: [f32; 2]) -> [f32; 2] {
        [
            self.area.x + v.pan[0] + p[0] * v.zoom,
            self.area.y + v.pan[1] + p[1] * v.zoom,
        ]
    }

    /// Lay out nodes that have never been placed: columns by signal-flow
    /// depth, rows ordered to roughly follow their inputs.
    fn ensure_layout(&mut self) {
        let lk = level_key(&self.path);
        let level = self.level();
        if level
            .nodes
            .iter()
            .all(|n| n.pos.is_some() || self.auto_pos.contains_key(&(lk, n.id)))
        {
            return;
        }
        let idx: HashMap<NodeId, usize> =
            level.nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
        let n = level.nodes.len();
        let mut depth = vec![0usize; n];
        for _ in 0..n {
            let mut changed = false;
            for e in &level.edges {
                let (Some(&f), Some(&to)) = (idx.get(&e.from.node), idx.get(&e.to.node)) else {
                    continue;
                };
                // feedback goes *into* a delay: don't let it push depth
                if matches!(level.nodes[to].kind, NodeKind::Prim(Prim::Delay1)) {
                    continue;
                }
                if depth[to] < depth[f] + 1 && depth[f] < n {
                    depth[to] = depth[f] + 1;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // Sources (constants, knobs, voice inputs) sit just left of their
        // first consumer rather than piling up in column 0.
        for i in 0..n {
            let nd = &level.nodes[i];
            if nd.kind.num_inputs() > 0 || matches!(nd.kind, NodeKind::Input(_)) {
                continue;
            }
            let first_use = level
                .edges
                .iter()
                .filter(|e| e.from.node == nd.id)
                .filter_map(|e| idx.get(&e.to.node))
                .map(|&to| depth[to])
                .min();
            if let Some(d) = first_use {
                depth[i] = d.saturating_sub(1);
            }
        }
        let max_depth = depth.iter().copied().max().unwrap_or(0);
        for (i, nd) in level.nodes.iter().enumerate() {
            match nd.kind {
                NodeKind::Input(_) => depth[i] = 0,
                NodeKind::Output(_) => depth[i] = max_depth + 1,
                _ => {}
            }
        }
        let cols = depth.iter().copied().max().unwrap_or(0) + 1;
        let mut rows: Vec<f32> = vec![0.0; n];
        let mut placed: Vec<[f32; 2]> = vec![[0.0; 2]; n];
        for c in 0..cols {
            let mut members: Vec<usize> = (0..n).filter(|&i| depth[i] == c).collect();
            // barycentre of already-placed predecessors
            for &m in &members {
                let preds: Vec<f32> = level
                    .edges
                    .iter()
                    .filter(|e| e.to.node == level.nodes[m].id)
                    .filter_map(|e| idx.get(&e.from.node))
                    .filter(|&&f| depth[f] < c)
                    .map(|&f| placed[f][1])
                    .collect();
                rows[m] = if preds.is_empty() {
                    m as f32 * 1000.0
                } else {
                    preds.iter().sum::<f32>() / preds.len() as f32
                };
            }
            members.sort_by(|&a, &b| rows[a].total_cmp(&rows[b]));
            let mut y = 0.0;
            for &m in &members {
                placed[m] = [c as f32 * 190.0, y];
                y += node_size(&level.nodes[m].kind).1 + 18.0;
            }
        }
        let missing: Vec<(NodeId, [f32; 2])> = level
            .nodes
            .iter()
            .enumerate()
            .map(|(i, nd)| (nd.id, placed[i]))
            .collect();
        for (id, p) in missing {
            self.auto_pos.entry((lk, id)).or_insert(p);
        }
    }

    fn node_pos(&self, lk: u64, node: &innards_engine::Node) -> [f32; 2] {
        if let Drag::Node { id, pos, .. } = &self.drag
            && *id == node.id
        {
            return *pos;
        }
        node.pos
            .or_else(|| self.auto_pos.get(&(lk, node.id)).copied())
            .unwrap_or([0.0, 0.0])
    }

    fn geoms(&self) -> Vec<Geom> {
        let lk = level_key(&self.path);
        self.level()
            .nodes
            .iter()
            .map(|n| {
                let [x, y] = self.node_pos(lk, n);
                let (w, h) = node_size(&n.kind);
                let compact = is_compact(&n.kind);
                let port_y = |i: usize| {
                    if compact {
                        y + h / 2.0
                    } else {
                        y + HEADER + ROW * (i as f32 + 0.5) + 3.0
                    }
                };
                Geom {
                    rect: Rect::new(x, y, w, h),
                    ins: (0..n.kind.num_inputs()).map(|i| [x, port_y(i)]).collect(),
                    outs: (0..n.kind.num_outputs())
                        .map(|i| [x + w, port_y(i)])
                        .collect(),
                }
            })
            .collect()
    }

    fn fit_view(&mut self) -> View {
        self.ensure_layout();
        let g = self.geoms();
        if g.is_empty() || self.area.w <= 0.0 {
            return View {
                pan: [40.0, 40.0],
                zoom: 1.0,
            };
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for r in g.iter().map(|g| g.rect) {
            x0 = x0.min(r.x);
            y0 = y0.min(r.y);
            x1 = x1.max(r.right());
            y1 = y1.max(r.bottom());
        }
        let margin = 50.0;
        let zoom = ((self.area.w - margin * 2.0) / (x1 - x0))
            .min((self.area.h - margin * 2.0) / (y1 - y0))
            .clamp(0.35, 1.3);
        let pan = [
            (self.area.w - (x1 - x0) * zoom) / 2.0 - x0 * zoom,
            (self.area.h - (y1 - y0) * zoom) / 2.0 - y0 * zoom,
        ];
        View { pan, zoom }
    }

    // ---- drawing -----------------------------------------------------------

    pub fn draw(&mut self, p: &mut Painter, area: Rect, info: &CompileInfo) {
        self.area = area;
        self.ensure_layout();
        let v = self.view();
        let lk = level_key(&self.path);
        let geoms = self.geoms();
        let level = self.level();

        // grid
        let step = 24.0 * v.zoom;
        if step > 6.0 {
            let ox = (area.x + v.pan[0]).rem_euclid(step);
            let oy = (area.y + v.pan[1]).rem_euclid(step);
            let mut i = 0;
            let mut x = area.x + ox;
            let major_x = ((area.x + v.pan[0] - x) / step).round() as i64;
            while x < area.right() {
                let major = (i as i64 - major_x).rem_euclid(5) == 0;
                p.rect(
                    Rect::new(x, area.y, 1.0, area.h),
                    if major { t::GRID_MAJOR } else { t::GRID },
                    0.0,
                );
                x += step;
                i += 1;
            }
            let mut y = area.y + oy;
            let major_y = ((area.y + v.pan[1] - y) / step).round() as i64;
            let mut j = 0;
            while y < area.bottom() {
                let major = (j as i64 - major_y).rem_euclid(5) == 0;
                p.rect(
                    Rect::new(area.x, y, area.w, 1.0),
                    if major { t::GRID_MAJOR } else { t::GRID },
                    0.0,
                );
                y += step;
                j += 1;
            }
        }

        let idx: HashMap<NodeId, usize> =
            level.nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
        let signal = |port: Port| {
            info.signals
                .get(&(node_key(lk, port.node), port.port))
                .copied()
                .unwrap_or(Signal::Unused)
        };

        // cables
        let z = v.zoom;
        for e in &level.edges {
            let (Some(&fi), Some(&ti)) = (idx.get(&e.from.node), idx.get(&e.to.node)) else {
                continue;
            };
            let (Some(a), Some(b)) = (geoms[fi].outs.get(e.from.port), geoms[ti].ins.get(e.to.port))
            else {
                continue;
            };
            let (a, b) = (self.to_screen(v, *a), self.to_screen(v, *b));
            draw_cable(p, a, b, signal(e.from), z);
        }

        // nodes
        for (i, n) in level.nodes.iter().enumerate() {
            let g = &geoms[i];
            let tl = self.to_screen(v, [g.rect.x, g.rect.y]);
            let r = Rect::new(tl[0], tl[1], g.rect.w * z, g.rect.h * z);
            if r.right() < area.x || r.x > area.right() || r.bottom() < area.y || r.y > area.bottom()
            {
                continue;
            }
            let selected = self.selected == Some(n.id);
            let rad = 6.0 * z;
            p.rect(
                Rect::new(r.x + 2.0 * z, r.y + 4.0 * z, r.w, r.h),
                t::SHADOW,
                rad,
            );
            p.rect_border(
                r,
                t::NODE,
                rad,
                if selected { t::SELECT } else { t::NODE_EDGE },
                if selected { 2.0 } else { 1.0 },
            );
            let hdr = header_color(&n.kind);
            let inset = if selected { 2.0 } else { 1.0 };
            if is_compact(&n.kind) {
                p.rect(
                    Rect::new(r.x + inset, r.y + inset, r.w - inset * 2.0, r.h - inset * 2.0),
                    hdr,
                    (rad - inset).max(0.0),
                );
            } else {
                p.rect(
                    Rect::new(r.x + inset, r.y + inset, r.w - inset * 2.0, HEADER * z - inset),
                    hdr,
                    (rad - inset).max(0.0),
                );
                p.rect(
                    Rect::new(r.x + inset, r.y + HEADER * z - rad, r.w - inset * 2.0, rad),
                    hdr,
                    0.0,
                );
            }

            let show_text = z > 0.38;
            let fs = 12.0 * z;
            if show_text {
                let (title, sub) = titles(level, n);
                let tw = p.text_width(&title, fs);
                let ty = if is_compact(&n.kind) { 6.5 } else { 4.5 };
                p.text_fit(r.x + 8.0 * z, r.y + ty * z, fs, t::TEXT, &title, r.w - 20.0 * z);
                if let Some(sub) = sub {
                    let room = r.w - 24.0 * z - tw;
                    if room > 30.0 * z {
                        let sw = p.text_width(&sub, 10.0 * z).min(room);
                        p.text_fit(
                            r.right() - 8.0 * z - sw,
                            r.y + 6.0 * z,
                            10.0 * z,
                            with_alpha(t::TEXT, 0.55),
                            &sub,
                            room,
                        );
                    }
                }
            }

            let (in_names, out_names) = port_names(level, n);
            let pr = 4.5 * z;
            for (pi, pos) in g.ins.iter().enumerate() {
                let s = self.to_screen(v, *pos);
                let port = Port {
                    node: n.id,
                    port: pi,
                };
                let col = level
                    .edge_into(port)
                    .map(|e| signal_color(signal(e.from)))
                    .unwrap_or(t::FAINT);
                let connected = level.edge_into(port).is_some();
                p.circle_border(
                    s,
                    pr,
                    if connected { col } else { t::NODE },
                    col,
                    1.5,
                );
                if show_text && let Some(name) = in_names.get(pi) {
                    p.text_fit(
                        s[0] + 9.0 * z,
                        s[1] - 6.5 * z,
                        10.5 * z,
                        t::DIM,
                        name,
                        r.w * 0.55,
                    );
                }
            }
            for (po, pos) in g.outs.iter().enumerate() {
                let s = self.to_screen(v, *pos);
                let col = signal_color(signal(Port {
                    node: n.id,
                    port: po,
                }));
                p.circle_border(s, pr, col, col, 1.5);
                if show_text && let Some(name) = out_names.get(po) {
                    let w = p.text_width(name, 10.5 * z).min(r.w * 0.55);
                    p.text_fit(
                        s[0] - 9.0 * z - w,
                        s[1] - 6.5 * z,
                        10.5 * z,
                        t::DIM,
                        name,
                        r.w * 0.55,
                    );
                }
            }
        }

        // cable being dragged
        if let Drag::Cable { from } = &self.drag
            && let Some(&fi) = idx.get(&from.node)
            && let Some(a) = geoms[fi].outs.get(from.port)
        {
            let a = self.to_screen(v, *a);
            let col = match self.port_at(self.cursor) {
                Some(Hit::In(_)) => t::SELECT,
                _ => with_alpha(t::TEXT, 0.8),
            };
            p.cable(a, self.cursor, 2.5, col);
        }
    }

    pub fn draw_overlay(&mut self, p: &mut Painter) {
        let Some(pal) = &self.palette else { return };
        let (cols, col_w, row_h, head) = (2, 170.0, 19.0, 26.0);
        let devices: Vec<usize> = (0..self.entries.len())
            .filter(|&i| matches!(self.entries[i], Entry::Device(_)))
            .collect();
        let prims: Vec<usize> = (0..self.entries.len())
            .filter(|&i| matches!(self.entries[i], Entry::Prim(_)))
            .collect();
        let rows = devices.len().max(prims.len());
        let w = col_w * cols as f32 + 12.0;
        let h = head + rows as f32 * row_h + 10.0;
        let r = palette_rect(pal.at, w, h, self.area);
        p.rect(Rect::new(r.x + 3.0, r.y + 6.0, r.w, r.h), t::SHADOW, 8.0);
        p.rect_border(r, t::CHROME, 8.0, t::CHROME_EDGE, 1.0);
        for (c, (title, list)) in [("Devices", &devices), ("Primitives", &prims)]
            .into_iter()
            .enumerate()
        {
            let x = r.x + 6.0 + c as f32 * col_w;
            p.text(x + 8.0, r.y + 7.0, 11.0, t::DIM, title);
            for (row, &ei) in list.iter().enumerate() {
                let rr = Rect::new(x, r.y + head + row as f32 * row_h, col_w - 6.0, row_h);
                if pal.hover == Some(ei) {
                    p.rect(rr, with_alpha(t::ACCENT, 0.22), 4.0);
                }
                let label = entry_label(&self.entries[ei]);
                let dot = match &self.entries[ei] {
                    Entry::Device(_) => t::HDR_DEVICE,
                    Entry::Prim(pr) => header_color(&NodeKind::Prim(pr.clone())),
                };
                p.circle([rr.x + 10.0, rr.y + row_h / 2.0], 4.0, dot);
                p.text_fit(rr.x + 20.0, rr.y + 3.0, 12.0, t::TEXT, &label, col_w - 30.0);
            }
        }
    }

    fn palette_entry_at(&self, pos: [f32; 2]) -> Option<usize> {
        let pal = self.palette.as_ref()?;
        let (col_w, row_h, head) = (170.0, 19.0, 26.0);
        let devices: Vec<usize> = (0..self.entries.len())
            .filter(|&i| matches!(self.entries[i], Entry::Device(_)))
            .collect();
        let prims: Vec<usize> = (0..self.entries.len())
            .filter(|&i| matches!(self.entries[i], Entry::Prim(_)))
            .collect();
        let rows = devices.len().max(prims.len());
        let r = palette_rect(
            pal.at,
            col_w * 2.0 + 12.0,
            head + rows as f32 * row_h + 10.0,
            self.area,
        );
        if !r.contains(pos) {
            return None;
        }
        let c = ((pos[0] - r.x - 6.0) / col_w).floor() as usize;
        let row = ((pos[1] - r.y - head) / row_h).floor();
        if row < 0.0 {
            return None;
        }
        [&devices, &prims].get(c)?.get(row as usize).copied()
    }

    // ---- input -------------------------------------------------------------

    pub fn mouse_down(&mut self, pos: [f32; 2], right: bool) {
        self.cursor = pos;
        if self.palette.is_some() {
            if let Some(ei) = self.palette_entry_at(pos) {
                self.insert(ei);
            }
            self.palette = None;
            return;
        }
        if !self.area.contains(pos) {
            return;
        }
        let v = self.view();
        if right {
            self.open_palette(pos);
            return;
        }
        let now = Instant::now();
        let hit = self.port_at(pos);
        match hit {
            Some(Hit::Out(port)) => {
                self.drag = Drag::Cable { from: port };
                return;
            }
            Some(Hit::In(port)) => {
                if let Some(e) = self.level().edge_into(port) {
                    self.checkpoint();
                    self.level_mut().disconnect(port);
                    self.dirty = true;
                    self.drag = Drag::Cable { from: e.from };
                    return;
                }
            }
            None => {}
        }
        let node = self.node_at(pos);
        let double = self
            .last_click
            .is_some_and(|(t0, n)| now - t0 < DOUBLE_CLICK && n == node);
        self.last_click = Some((now, node));
        match node {
            Some(id) => {
                self.selected = Some(id);
                if double {
                    self.enter(id);
                    self.last_click = None;
                    return;
                }
                let lk = level_key(&self.path);
                let n = self.level().node(id).unwrap();
                let np = self.node_pos(lk, n);
                let w = self.to_world(v, pos);
                self.drag = Drag::Node {
                    id,
                    grab: [w[0] - np[0], w[1] - np[1]],
                    pos: np,
                    moved: false,
                };
                // bring to front
                let level = self.level();
                if level.nodes.last().map(|n| n.id) != Some(id) {
                    // reordering is cosmetic; don't checkpoint or recompile
                    let level = self.level_mut();
                    let i = level.nodes.iter().position(|n| n.id == id).unwrap();
                    let n = level.nodes.remove(i);
                    level.nodes.push(n);
                }
            }
            None => {
                self.selected = None;
                if double {
                    self.open_palette(pos);
                    self.last_click = None;
                } else {
                    self.drag = Drag::Pan { last: pos };
                }
            }
        }
    }

    pub fn mouse_move(&mut self, pos: [f32; 2]) {
        self.cursor = pos;
        if self.palette.is_some() {
            let h = self.palette_entry_at(pos);
            if let Some(pal) = &mut self.palette {
                pal.hover = h;
            }
        }
        let v = self.view();
        let world = self.to_world(v, pos);
        match &mut self.drag {
            Drag::Pan { last } => {
                let d = [pos[0] - last[0], pos[1] - last[1]];
                *last = pos;
                let vm = self.view_mut();
                vm.pan[0] += d[0];
                vm.pan[1] += d[1];
            }
            Drag::Node {
                grab, pos: np, moved, ..
            } => {
                let new = [world[0] - grab[0], world[1] - grab[1]];
                if (new[0] - np[0]).abs() + (new[1] - np[1]).abs() > 0.5 {
                    *moved = true;
                }
                *np = new;
            }
            _ => {}
        }
    }

    pub fn mouse_up(&mut self, pos: [f32; 2]) {
        self.cursor = pos;
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Cable { from } => {
                if let Some(Hit::In(to)) = self.port_at(pos) {
                    self.checkpoint();
                    let _ = self.level_mut().connect(from, to);
                    self.dirty = true;
                }
            }
            Drag::Node {
                id,
                pos: np,
                moved: true,
                ..
            } => {
                self.checkpoint();
                if let Some(n) = self.level_mut().node_mut(id) {
                    n.pos = Some(np);
                }
            }
            _ => {}
        }
    }

    /// Scroll: trackpad pans, mouse wheel / ⌘ zooms, ⌥ edits numbers.
    pub fn scroll(&mut self, pos: [f32; 2], dx: f32, dy: f32, wheel: bool, zoom_mod: bool, alt: bool) {
        if !self.area.contains(pos) {
            return;
        }
        if alt {
            self.edit_value(pos, dy, wheel);
            return;
        }
        if wheel || zoom_mod {
            let amount = if wheel { dy * 0.12 } else { dy * 0.01 };
            self.zoom_at(pos, (amount).exp());
        } else {
            let vm = self.view_mut();
            vm.pan[0] += dx;
            vm.pan[1] += dy;
        }
    }

    pub fn zoom_at(&mut self, pos: [f32; 2], factor: f32) {
        let v = self.view();
        let w = self.to_world(v, pos);
        let zoom = (v.zoom * factor).clamp(0.2, 3.0);
        let area = self.area;
        let vm = self.view_mut();
        vm.zoom = zoom;
        vm.pan = [pos[0] - area.x - w[0] * zoom, pos[1] - area.y - w[1] * zoom];
    }

    fn edit_value(&mut self, pos: [f32; 2], dy: f32, wheel: bool) {
        let Some(id) = self.node_at(pos) else { return };
        let Some(NodeKind::Prim(Prim::Const(v))) = self.level().node(id).map(|n| n.kind.clone())
        else {
            return;
        };
        let steps = if wheel { dy.signum() } else { (dy / 12.0).round() };
        if steps == 0.0 {
            return;
        }
        let mag = if v == 0.0 {
            0.01
        } else {
            10f32.powf(v.abs().log10().floor() - 1.0)
        };
        let nv = ((v + steps * mag) / mag).round() * mag;
        let now = Instant::now();
        if self
            .last_value_edit
            .is_none_or(|t0| now - t0 > Duration::from_millis(600))
        {
            self.checkpoint();
        }
        self.last_value_edit = Some(now);
        if let Some(n) = self.level_mut().node_mut(id) {
            n.kind = NodeKind::Prim(Prim::Const(nv));
        }
        self.dirty = true;
    }

    pub fn key(&mut self, key: Key) {
        match key {
            Key::Escape => {
                if self.palette.is_some() {
                    self.palette = None;
                } else if !matches!(self.drag, Drag::None) {
                    self.drag = Drag::None;
                } else if !self.path.is_empty() {
                    self.path.pop();
                    self.selected = None;
                }
            }
            Key::Delete => {
                if let Some(id) = self.selected
                    && !matches!(
                        self.level().node(id).map(|n| &n.kind),
                        Some(NodeKind::Input(_) | NodeKind::Output(_)) | None
                    )
                {
                    self.checkpoint();
                    self.level_mut().remove_node(id);
                    self.selected = None;
                    self.dirty = true;
                }
            }
            Key::Enter => {
                if let Some(id) = self.selected {
                    self.enter(id);
                }
            }
            Key::Tab => self.open_palette(self.cursor),
            Key::Undo => self.undo(),
            Key::Redo => self.redo(),
            Key::Fit => {
                let v = self.fit_view();
                self.views.insert(self.path.clone(), v);
            }
        }
    }

    fn open_palette(&mut self, pos: [f32; 2]) {
        let v = self.view();
        self.palette = Some(Palette {
            at: pos,
            world: self.to_world(v, pos),
            hover: None,
        });
    }

    fn insert(&mut self, ei: usize) {
        let Some(pal) = &self.palette else { return };
        let world = pal.world;
        let (label, kind) = match &self.entries[ei] {
            Entry::Device(d) => {
                let base = d.name.split(' ').next().unwrap_or("device").to_string();
                let mut label = base.clone();
                let mut i = 2;
                while self.level().nodes.iter().any(|n| n.label == label) {
                    label = format!("{base} {i}");
                    i += 1;
                }
                (label, NodeKind::Sub(d.clone()))
            }
            Entry::Prim(Prim::Param { default, min, max, .. }) => {
                let mut i = 1;
                let mut names = Vec::new();
                collect_param_names(&self.root, &mut names);
                while names.contains(&format!("knob {i}")) {
                    i += 1;
                }
                let name = format!("knob {i}");
                (
                    name.clone(),
                    NodeKind::Prim(Prim::Param {
                        name,
                        default: *default,
                        min: *min,
                        max: *max,
                    }),
                )
            }
            Entry::Prim(pr) => (pr.name(), NodeKind::Prim(pr.clone())),
        };
        self.checkpoint();
        let id = self.level_mut().add_node(label, kind, world);
        self.selected = Some(id);
        self.dirty = true;
    }

    // ---- hit testing -------------------------------------------------------

    fn node_at(&self, pos: [f32; 2]) -> Option<NodeId> {
        let v = *self.views.get(&self.path)?;
        let w = self.to_world(v, pos);
        let geoms = self.geoms();
        let level = self.level();
        (0..level.nodes.len())
            .rev()
            .find(|&i| geoms[i].rect.contains(w))
            .map(|i| level.nodes[i].id)
    }

    fn port_at(&self, pos: [f32; 2]) -> Option<Hit> {
        let v = *self.views.get(&self.path)?;
        let geoms = self.geoms();
        let level = self.level();
        let near = |p: [f32; 2]| {
            let s = self.to_screen(v, p);
            (s[0] - pos[0]).hypot(s[1] - pos[1]) <= PORT_HIT.max(6.0 * v.zoom)
        };
        for i in (0..level.nodes.len()).rev() {
            let id = level.nodes[i].id;
            if let Some(o) = geoms[i].outs.iter().position(|p| near(*p)) {
                return Some(Hit::Out(Port { node: id, port: o }));
            }
            if let Some(o) = geoms[i].ins.iter().position(|p| near(*p)) {
                return Some(Hit::In(Port { node: id, port: o }));
            }
        }
        None
    }

    pub fn status_hint(&self) -> Option<String> {
        let id = self.node_at(self.cursor)?;
        let n = self.level().node(id)?;
        Some(match &n.kind {
            NodeKind::Sub(_) => "double-click to open this device".into(),
            NodeKind::Prim(Prim::Const(_)) => "⌥ + scroll to change the value".into(),
            NodeKind::Prim(Prim::Delay1) => "z⁻¹: last sample's value — the only way to close a loop".into(),
            NodeKind::Prim(Prim::VoiceSum) => "sums all voices: the poly → mono boundary".into(),
            NodeKind::Prim(p) if p.is_poly_source() => "per-voice source: makes everything downstream poly".into(),
            NodeKind::Prim(Prim::Param { name, .. }) => format!("front-panel knob “{name}”"),
            _ => return None,
        })
    }
}

enum Hit {
    In(Port),
    Out(Port),
}

fn collect_param_names(p: &Patch, out: &mut Vec<String>) {
    for n in &p.nodes {
        match &n.kind {
            NodeKind::Prim(Prim::Param { name, .. }) => out.push(name.clone()),
            NodeKind::Sub(c) => collect_param_names(c, out),
            _ => {}
        }
    }
}

fn palette_rect(at: [f32; 2], w: f32, h: f32, area: Rect) -> Rect {
    let x = at[0].min(area.right() - w - 8.0).max(area.x + 8.0);
    let y = at[1].min(area.bottom() - h - 8.0).max(area.y + 8.0);
    Rect::new(x, y, w, h)
}

fn entry_label(e: &Entry) -> String {
    match e {
        Entry::Device(d) => d.name.clone(),
        Entry::Prim(Prim::Const(_)) => "constant".into(),
        Entry::Prim(Prim::Param { .. }) => "knob (param)".into(),
        Entry::Prim(p) => p.name(),
    }
}

/// Sources with no inputs (constants, knobs, voice inputs) are one-line pills.
fn is_compact(kind: &NodeKind) -> bool {
    matches!(kind, NodeKind::Prim(p) if p.arity() == 0)
}

fn node_size(kind: &NodeKind) -> (f32, f32) {
    if is_compact(kind) {
        return (118.0, HEADER + 4.0);
    }
    let rows = kind.num_inputs().max(kind.num_outputs()).max(1);
    let w = match kind {
        NodeKind::Sub(_) => 176.0,
        _ => 138.0,
    };
    (w, HEADER + rows as f32 * ROW + 7.0)
}

fn header_color(kind: &NodeKind) -> crate::gfx::Color {
    match kind {
        NodeKind::Sub(_) => t::HDR_DEVICE,
        NodeKind::Input(_) | NodeKind::Output(_) => t::HDR_BOUNDARY,
        NodeKind::Prim(p) => match p {
            Prim::Delay1 => t::HDR_STATE,
            Prim::Const(_) | Prim::SampleRate => t::HDR_CONST,
            Prim::Param { .. } => t::HDR_PARAM,
            Prim::VoiceSum => t::HDR_SUM,
            p if p.is_poly_source() => t::HDR_VOICE,
            _ => t::HDR_MATH,
        },
    }
}

fn signal_color(s: Signal) -> crate::gfx::Color {
    match s {
        Signal::Poly => t::POLY,
        Signal::Mono => t::MONO,
        Signal::Const => t::CONST,
        Signal::Unused => t::UNUSED,
    }
}

fn draw_cable(p: &mut Painter, a: [f32; 2], b: [f32; 2], s: Signal, z: f32) {
    let z = z.clamp(0.5, 1.6);
    match s {
        Signal::Poly => {
            p.cable(a, b, 4.2 * z, t::POLY);
            p.cable(a, b, 1.2 * z, with_alpha(t::BG, 0.75));
        }
        Signal::Mono => p.cable(a, b, 2.4 * z, t::MONO),
        Signal::Const => p.cable(a, b, 1.6 * z, t::CONST),
        Signal::Unused => p.cable(a, b, 1.4 * z, t::UNUSED),
    }
}

pub fn fmt_num(v: f32) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    let s = if a >= 1000.0 {
        format!("{v:.0}")
    } else if a >= 10.0 {
        format!("{v:.1}")
    } else if a >= 0.01 {
        format!("{v:.3}")
    } else {
        format!("{v:.2e}")
    };
    if s.contains('.') && !s.contains('e') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn titles(level: &Patch, n: &innards_engine::Node) -> (String, Option<String>) {
    match &n.kind {
        NodeKind::Prim(Prim::Const(v)) => (fmt_num(*v), None),
        NodeKind::Prim(Prim::Param { name, .. }) => (format!("knob · {name}"), None),
        NodeKind::Prim(p) => (p.name(), None),
        NodeKind::Sub(d) => (
            n.label.clone(),
            (d.name != n.label).then(|| format!("{} ›", d.name)),
        ),
        NodeKind::Input(i) => (
            format!("in · {}", level.inputs.get(*i).map_or("?", |s| s.as_str())),
            None,
        ),
        NodeKind::Output(i) => (
            format!("out · {}", level.outputs.get(*i).map_or("?", |s| s.as_str())),
            None,
        ),
    }
}

fn port_names(level: &Patch, n: &innards_engine::Node) -> (Vec<String>, Vec<String>) {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    match &n.kind {
        NodeKind::Prim(p) => (s(p.port_names()), vec![]),
        NodeKind::Sub(d) => (d.inputs.clone(), d.outputs.clone()),
        NodeKind::Input(i) => (vec![], vec![level.inputs.get(*i).cloned().unwrap_or_default()]),
        NodeKind::Output(i) => (vec![level.outputs.get(*i).cloned().unwrap_or_default()], vec![]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_engine::library::{Variant, demo_instrument};

    fn setup() -> (Editor, Painter) {
        let lib = Library::new();
        let mut ed = Editor::new(demo_instrument(&lib, Variant::Classic));
        let mut p = Painter::new(1.0).unwrap();
        ed.draw(&mut p, Rect::new(0.0, 40.0, 1100.0, 760.0), &CompileInfo::default());
        (ed, p)
    }

    fn screen_of(ed: &mut Editor, label: &str) -> (usize, Rect) {
        let v = ed.view();
        let i = ed.level().nodes.iter().position(|n| n.label == label).unwrap();
        let g = &ed.geoms()[i];
        let tl = ed.to_screen(v, [g.rect.x, g.rect.y]);
        (i, Rect::new(tl[0], tl[1], g.rect.w * v.zoom, g.rect.h * v.zoom))
    }

    fn port_screen(ed: &mut Editor, label: &str, output: bool, port: usize) -> [f32; 2] {
        let v = ed.view();
        let i = ed.level().nodes.iter().position(|n| n.label == label).unwrap();
        let g = &ed.geoms()[i];
        let p = if output { g.outs[port] } else { g.ins[port] };
        ed.to_screen(v, p)
    }

    #[test]
    fn double_click_opens_a_device_and_escape_returns() {
        let (mut ed, _) = setup();
        let (_, r) = screen_of(&mut ed, "voice");
        let c = [r.x + r.w / 2.0, r.y + 8.0];
        ed.mouse_down(c, false);
        ed.mouse_up(c);
        ed.mouse_down(c, false);
        ed.mouse_up(c);
        assert_eq!(ed.breadcrumbs(), vec!["demo FM synth", "voice"]);
        ed.key(Key::Escape);
        assert_eq!(ed.breadcrumbs().len(), 1);
    }

    #[test]
    fn drag_a_cable_then_unplug_and_undo() {
        let (mut ed, _) = setup();
        // voice has an unconnected "feedback" input (port 7) in the classic variant
        let voice = ed.level().nodes.iter().find(|n| n.label == "voice").unwrap().id;
        let to = Port { node: voice, port: 7 };
        assert!(ed.level().edge_into(to).is_none());

        let from = port_screen(&mut ed, "vibrato_lfo", true, 0);
        let dst = port_screen(&mut ed, "voice", false, 7);
        ed.mouse_down(from, false);
        ed.mouse_move(dst);
        ed.mouse_up(dst);
        assert!(ed.take_dirty());
        assert!(ed.level().edge_into(to).is_some(), "cable patched");

        // grab the input end and drop it on empty canvas: unplugged
        ed.mouse_down(dst, false);
        ed.mouse_move([dst[0] + 40.0, dst[1] + 300.0]);
        ed.mouse_up([dst[0] + 40.0, dst[1] + 300.0]);
        assert!(ed.level().edge_into(to).is_none(), "cable removed");

        ed.key(Key::Undo);
        assert!(ed.level().edge_into(to).is_some(), "undo restores it");
    }

    #[test]
    fn dragging_a_node_moves_it_without_recompiling() {
        let (mut ed, _) = setup();
        let (i, r) = screen_of(&mut ed, "tone");
        let start = [r.x + 20.0, r.y + 8.0];
        ed.mouse_down(start, false);
        ed.mouse_move([start[0] + 50.0, start[1] + 80.0]);
        ed.mouse_up([start[0] + 50.0, start[1] + 80.0]);
        let _ = i;
        let n = ed.level().nodes.iter().find(|n| n.label == "tone").unwrap();
        assert!(n.pos.is_some());
        assert!(!ed.take_dirty());
    }

    #[test]
    fn palette_inserts_a_node_and_delete_removes_it() {
        let (mut ed, mut p) = setup();
        let before = ed.level().nodes.len();
        let at = [600.0, 700.0];
        ed.mouse_down(at, true); // right click: palette
        ed.draw_overlay(&mut p);
        // find the "tanh" entry by scanning the palette rows
        let target = (0..ed.entries.len())
            .find(|&i| matches!(&ed.entries[i], Entry::Prim(Prim::Tanh)))
            .unwrap();
        let mut hit = None;
        'scan: for y in (0..800).step_by(4) {
            for x in (0..1100).step_by(8) {
                let pos = [x as f32, y as f32];
                if ed.palette_entry_at(pos) == Some(target) {
                    hit = Some(pos);
                    break 'scan;
                }
            }
        }
        ed.mouse_down(hit.expect("tanh in palette"), false);
        assert_eq!(ed.level().nodes.len(), before + 1);
        assert!(ed.take_dirty());
        ed.key(Key::Delete);
        assert_eq!(ed.level().nodes.len(), before);
    }
}
