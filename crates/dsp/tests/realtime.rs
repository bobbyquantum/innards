//! No kernel may allocate or free once it is built.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use innards_dsp::testkit::{make, sine};
use innards_dsp::{BLOCK, Config, Sample, SamplePool, registry};

thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        COUNT.with(|c| c.set(c.get() + 1));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        COUNT.with(|c| c.set(c.get() + 1));
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

#[test]
fn kernels_do_not_touch_the_heap() {
    let mut pool = SamplePool::default();
    let tone = Sample::mono("s", 48_000.0, sine(220.0, 0.4, 48_000.0, 48_000));
    pool.insert("s", Arc::new(tone));
    for def in registry() {
        for mode in 0..4 {
            let cfg = Config {
                sample: Some("s".into()),
                mode,
                ..Default::default()
            };
            let mut k = make(def.kind, &cfg, 48_000.0, &pool);
            let mut ins: Vec<Vec<f32>> =
                def.inputs.iter().map(|p| vec![p.default; BLOCK]).collect();
            let mut outs = vec![vec![0.0f32; BLOCK]; def.outputs.len()];
            let mut shown = [0.0f32; 128];
            for block in 0..600 {
                for (p, x) in def.inputs.iter().zip(&mut ins) {
                    match p.name {
                        "trig" => x[0] = (block % 90 == 0) as u8 as f32,
                        "gate" => x.fill((block % 90 < 60) as u8 as f32),
                        _ => {
                            let t = (block % 200) as f32 / 200.0;
                            x.fill(p.default + (p.max - p.default) * t);
                        }
                    }
                }
                let ir: Vec<&[f32]> = ins.iter().map(|v| v.as_slice()).collect();
                let mut or: Vec<&mut [f32]> = outs.iter_mut().map(|v| v.as_mut_slice()).collect();
                let before = COUNT.with(Cell::get);
                k.process(&ir, &mut or);
                k.telemetry(&mut shown);
                if block == 450 {
                    k.reset();
                }
                let used = COUNT.with(Cell::get) - before;
                assert_eq!(used, 0, "{} (mode {mode}) used the heap", def.kind);
            }
        }
    }
}
