//! A few helper threads for the audio callback.
//!
//! Jobs are numbered so that a job only depends on lower numbers. Everyone,
//! including the caller, takes the next number and, if needed, spins until
//! its dependencies are done; since they were all taken earlier, that can't
//! deadlock.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};
use std::thread::{JoinHandle, Thread};

/// Work that can be run from several threads at once.
pub(crate) trait Jobs: Sync {
    fn count(&self) -> usize;
    fn deps(&self, job: usize) -> &[usize];
    /// # Safety
    /// Called exactly once per job per round, after all its dependencies.
    unsafe fn run(&self, job: usize);
}

const MAX_JOBS: usize = 512;

struct Round {
    /// Thin pointer to a fat `&dyn Jobs` living on the caller's stack.
    jobs: AtomicPtr<&'static dyn Jobs>,
    next: AtomicUsize,
    /// Round number in which each job finished.
    done: [AtomicU32; MAX_JOBS],
    round: AtomicU32,
    /// Helpers currently inside the round.
    inside: AtomicUsize,
    quit: AtomicBool,
}

pub(crate) struct Pool {
    shared: Arc<Round>,
    threads: Vec<Thread>,
    joins: Vec<JoinHandle<()>>,
}

impl Pool {
    pub fn new(helpers: usize) -> Self {
        let shared = Arc::new(Round {
            jobs: AtomicPtr::new(std::ptr::null_mut()),
            next: AtomicUsize::new(usize::MAX),
            done: std::array::from_fn(|_| AtomicU32::new(0)),
            round: AtomicU32::new(0),
            inside: AtomicUsize::new(0),
            quit: AtomicBool::new(false),
        });
        let joins: Vec<_> = (0..helpers)
            .filter_map(|i| {
                let s = shared.clone();
                std::thread::Builder::new()
                    .name(format!("innards-dsp-{i}"))
                    .spawn(move || helper(&s))
                    .ok()
            })
            .collect();
        Self { shared, threads: joins.iter().map(|j| j.thread().clone()).collect(), joins }
    }

    /// Run all jobs and return when every one is done.
    pub fn run(&self, jobs: &dyn Jobs) {
        let n = jobs.count();
        if n > MAX_JOBS {
            // Too many to keep track of: one after the other, then.
            for i in 0..n {
                // SAFETY: each once, and dependencies have lower numbers.
                unsafe { jobs.run(i) };
            }
            return;
        }
        let s = &*self.shared;
        let round = s.round.load(Ordering::Relaxed).wrapping_add(1);
        // SAFETY: the pointer is only followed by helpers counted in
        // `inside`, and we don't return until that is zero and the pointer
        // is null again.
        let mut fat: &'static dyn Jobs = unsafe { std::mem::transmute::<&dyn Jobs, &'static dyn Jobs>(jobs) };
        s.round.store(round, Ordering::Relaxed);
        s.next.store(0, Ordering::Relaxed);
        s.jobs.store(&mut fat, Ordering::SeqCst);
        if n > 1 {
            for t in self.threads.iter().take(n - 1) {
                t.unpark();
            }
        }
        work(s, jobs, n, round);
        for d in &s.done[..n] {
            wait(|| d.load(Ordering::Acquire) == round);
        }
        s.jobs.store(std::ptr::null_mut(), Ordering::SeqCst);
        wait(|| s.inside.load(Ordering::SeqCst) == 0);
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::SeqCst);
        self.threads.iter().for_each(|t| t.unpark());
        for j in self.joins.drain(..) {
            let _ = j.join();
        }
    }
}

fn wait(ready: impl Fn() -> bool) {
    let mut spins = 0u32;
    while !ready() {
        spins += 1;
        if spins > 20_000 {
            std::thread::yield_now();
        } else {
            std::hint::spin_loop();
        }
    }
}

fn work(s: &Round, jobs: &dyn Jobs, n: usize, round: u32) {
    loop {
        let i = s.next.fetch_add(1, Ordering::Relaxed);
        if i >= n {
            return;
        }
        for &d in jobs.deps(i) {
            wait(|| s.done[d].load(Ordering::Acquire) == round);
        }
        // SAFETY: `fetch_add` hands out each index once per round and the
        // dependencies have finished.
        unsafe { jobs.run(i) };
        s.done[i].store(round, Ordering::Release);
    }
}

fn helper(s: &Round) {
    raise_priority();
    while !s.quit.load(Ordering::SeqCst) {
        s.inside.fetch_add(1, Ordering::SeqCst);
        let p = s.jobs.load(Ordering::SeqCst);
        if !p.is_null() {
            // SAFETY: non-null while `inside` is held means the caller is
            // still waiting for us.
            let jobs = unsafe { *p };
            let n = jobs.count();
            work(s, jobs, n, s.round.load(Ordering::Relaxed));
        }
        s.inside.fetch_sub(1, Ordering::SeqCst);
        std::thread::park();
    }
}

#[cfg(target_os = "macos")]
fn raise_priority() {
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(qos: u32, relative: i32) -> i32;
    }
    const USER_INTERACTIVE: u32 = 0x21;
    // SAFETY: plain libc call that only affects the calling thread.
    unsafe { pthread_set_qos_class_self_np(USER_INTERACTIVE, 0) };
}
#[cfg(not(target_os = "macos"))]
fn raise_priority() {}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tree {
        deps: Vec<Vec<usize>>,
        at: Vec<AtomicUsize>,
        clock: AtomicUsize,
    }
    impl Jobs for Tree {
        fn count(&self) -> usize {
            self.deps.len()
        }
        fn deps(&self, j: usize) -> &[usize] {
            &self.deps[j]
        }
        unsafe fn run(&self, j: usize) {
            for d in &self.deps[j] {
                assert!(self.at[*d].load(Ordering::SeqCst) > 0);
            }
            self.at[j].store(self.clock.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        }
    }

    #[test]
    fn respects_dependencies_every_round() {
        let pool = Pool::new(3);
        for _ in 0..5000 {
            let deps = (0..12).map(|i| if i < 8 { vec![] } else { vec![i - 8, i - 7, i - 1] }).collect();
            let t = Tree { deps, at: (0..12).map(|_| AtomicUsize::new(0)).collect(), clock: AtomicUsize::new(0) };
            pool.run(&t);
            assert_eq!(t.clock.load(Ordering::SeqCst), 12);
        }
    }
}
