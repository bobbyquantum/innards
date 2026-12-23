//! The audio thread's half of the interface never touches the heap.

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use innards_circuit::{CircuitSim, stock};
use support::*;

thread_local! {
    static TOUCHED: Cell<u32> = const { Cell::new(0) };
}

struct Counting;

fn count() {
    let _ = TOUCHED.try_with(|t| t.set(t.get() + 1));
}

// SAFETY: forwards everything to the system's allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count();
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static HEAP: Counting = Counting;

#[test]
fn no_heap_on_the_audio_thread() {
    const N: usize = 4_800;
    for s in stock::all() {
        let mut sim = CircuitSim::new(&s.circuit, SR, 2).unwrap();
        let mut edited = CircuitSim::new(&s.circuit, SR, 2).unwrap();
        // Clicks, rubbish and knobs in motion, to visit the rare paths too.
        let mut rough = noise(N);
        rough.iter_mut().step_by(97).for_each(|v| *v = 50.0);
        rough.iter_mut().step_by(1_009).for_each(|v| *v = f32::NAN);
        let turning: Vec<f32> = sine(40.0, 0.5, SR, N).iter().map(|v| v + 0.5).collect();
        let ports = s.circuit.inputs();
        let ins: Vec<&[f32]> =
            ports.iter().map(|p| if p.min < 0.0 { &rough[..] } else { &turning[..] }).collect();
        let mut bufs = vec![vec![0.0f32; N]; s.circuit.outputs().len()];
        let mut outs: Vec<&mut [f32]> = bufs.iter_mut().map(|b| &mut b[..]).collect();

        let before = TOUCHED.get();
        sim.process(&ins, &mut outs);
        edited.copy_state_from(&sim);
        edited.process(&ins, &mut outs);
        edited.reset();
        edited.process(&ins, &mut outs);
        let seen = (edited.net_voltages().len(), edited.part_currents().len());
        assert_eq!(TOUCHED.get(), before, "{} uses the heap, {seen:?}", s.key);
    }
}
