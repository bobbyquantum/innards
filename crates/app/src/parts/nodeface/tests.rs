use std::collections::HashMap;
use std::sync::Arc;

use innards_engine::{NodeKind, Patch};
use innards_ui::{Align, App, Headless, Ui, rect, theme};

use super::{Scene, arrange::VIEW, outline};

/// Every patch of every stock device and demo song, sub-patches included,
/// each kind once.
fn all() -> Vec<(String, Arc<Patch>)> {
    fn walk(name: String, p: &Arc<Patch>, out: &mut Vec<(String, Arc<Patch>)>) {
        for n in &p.nodes {
            if let NodeKind::Sub(s) = &n.kind {
                walk(format!("{name}/{}", n.label), s, out);
            }
        }
        out.push((name, p.clone()));
    }
    let mut out = Vec::new();
    for d in innards_devices::devices() {
        if let Some(p) = innards_devices::patch(d.id) {
            walk(d.id.into(), &p, &mut out);
        }
    }
    let only = std::env::var("ONLY").unwrap_or_default();
    for s in innards_content::songs::SONGS {
        for t in (s.build)().tracks.iter() {
            for d in t.devices() {
                walk(format!("{}:{}", s.id, t.name), &d.patch, &mut out);
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|(n, p)| {
        let shape: Vec<_> = p.nodes.iter().map(|n| (n.kind.num_inputs(), n.kind.num_outputs(), n.label.clone())).collect();
        let key = format!("{shape:?} {:?}", p.edges.len());
        only.split(',').any(|o| n.contains(o)) && seen.insert(key)
    });
    out
}

/// Numbers and a contact sheet of all automatic layouts:
/// `SHEETS=dir ONLY=jungle,prism cargo test -p innards sheets_of_layouts -- --ignored --nocapture`.
#[test]
#[ignore = "takes a while"]
fn sheets_of_layouts() {
    let mut rows = Vec::new();
    for (name, p) in all() {
        let mut p = (*p).clone();
        p.nodes.iter_mut().for_each(|n| n.pos = None);
        let t = std::time::Instant::now();
        let s = Scene::new(&p, &mut HashMap::new());
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        let b = s.bounds();
        let zoom = (VIEW.x / b.w).min(VIEW.y / b.h).min(1.0);
        let lanes = s.wires.iter().filter(|w| w.lane.is_some()).count();
        rows.push((zoom, ms, s.items.len(), b.w / b.h, lanes, name, Arc::new(p)));
    }
    let n = rows.len().max(1) as f32;
    let mean = rows.iter().map(|r| r.0.ln()).sum::<f32>() / n;
    let slow = rows.iter().map(|r| r.1).fold(0.0, f32::max);
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    for r in &rows {
        println!("zoom {:.2} {:6.2} ms {:4} parts, shape {:4.1}, {:2} lanes  {}", r.0, r.1, r.2, r.3, r.4, r.5);
    }
    println!("{n} patches, mean zoom {:.3}, slowest {slow:.1} ms", mean.exp());
    let Ok(dir) = std::env::var("SHEETS") else { return };
    struct Sheet(Vec<(String, Arc<Patch>)>, usize);
    impl App for Sheet {
        fn frame(&mut self, ui: &mut Ui) {
            let all = ui.window();
            for (i, (name, p)) in self.0.iter().enumerate() {
                let q = rect(all.x, all.y, all.w, all.h);
                let rows = self.1;
                let mut q = q.row(i / self.1, rows, 6.0).col(i % self.1, self.1, 6.0);
                ui.p.plate(q, 4.0, theme::PLATE, 1.0, theme::EDGE);
                let head = q.take_top(14.0);
                ui.p.text_in(head, Align::Left, name, &theme::small());
                outline(p).draw(&mut ui.p, q.inset(6.0), theme::hue(0.5), 1.0, &|_| 0.0);
            }
        }
    }
    let side = if rows.len() < 5 { 2 } else { 4 };
    for (k, some) in rows.chunks(side * side).enumerate() {
        let mut view = Headless::new(1600, 1040, 1.5).unwrap();
        let mut sheet = Sheet(some.iter().map(|r| (r.5.clone(), r.6.clone())).collect(), side);
        view.frame(&mut sheet);
        view.frame(&mut sheet);
        view.screenshot(&std::path::Path::new(&dir).join(format!("sheet{k:02}.png"))).unwrap();
    }
}
