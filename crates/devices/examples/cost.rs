//! What does a stock device cost? `cost <id> [preset] [seconds]`
use innards_devices::{Preset, find, patch};
use innards_engine::*;
use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let d = find(&a[0]).expect("no such device");
    let p = a.get(1).and_then(|n| d.preset(n)).unwrap_or(Preset::default());
    let secs: f32 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(10.0);
    let q = patch(d.id).unwrap();
    let mode = p.voice.or(q.meta.voice).unwrap_or_default();
    let (h, mut e) = Host::new(&q, CompileOptions::new(48_000.0, 1), mode).unwrap();
    for (k, v) in &p.params { h.set_param(k, *v); }
    for k in [48, 55, 60, 64] { h.send(Event::on(k, 0.8)); }
    let (mut l, mut r) = (vec![0.0; 480], vec![0.0; 480]);
    let mut t = vec![];
    for i in 0..(secs * 100.0) as usize {
        let c = Clock { bpm: 120.0, beat: i as f64 * 0.02, playing: true };
        let s = Instant::now();
        e.process(&c, &[], &[], &mut [&mut l, &mut r]);
        t.push(s.elapsed().as_secs_f32());
    }
    t.sort_by(f32::total_cmp);
    let pc = |q: f32| t[((t.len() - 1) as f32 * q) as usize] * 1e4;
    println!("{}: {} instructions, {} loops, best {:.2}% quartile {:.2}% median {:.2}%", d.id, h.info().instructions, h.info().loops, pc(0.02), pc(0.25), pc(0.5));
}
