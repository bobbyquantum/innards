//! A few helper threads for the audio callback.
//!
//! Jobs come in an order in which a job only depends on earlier ones.
//! Everyone, including the caller, takes the next one and, if needed, spins
//! until its dependencies are done; since they were all taken earlier, that
//! can't deadlock.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};

#[cfg_attr(target_family = "wasm", path = "pool/crew_web.rs")]
mod crew;
use crew::Crew;
#[cfg(target_family = "wasm")]
pub use crew::help;

/// Work that can be run from several threads at once.
pub(crate) trait Jobs: Sync {
    fn count(&self) -> usize;
    /// The job to be taken as number `turn`. The best order starts with what
    /// the most work waits for.
    fn turn(&self, turn: usize) -> usize {
        turn
    }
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
    /// Helpers work for a sound card and have deadlines.
    live: AtomicBool,
}

pub(crate) struct Pool {
    shared: Arc<Round>,
    crew: Crew,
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
            live: AtomicBool::new(false),
        });
        let crew = Crew::hire(helpers, &shared);
        Self { shared, crew }
    }

    /// From now on this is for a sound card, not for a file.
    pub fn go_live(&self) {
        self.shared.live.store(true, Ordering::Relaxed);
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
            self.crew.wake(n - 1);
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
        self.crew.leave();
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
        let i = jobs.turn(i);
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
    let _flush = Flush::on();
    let mut live = false;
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
        if !live && s.live.load(Ordering::Relaxed) {
            live = true;
            meet_deadlines();
        }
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
#[cfg(windows)]
fn raise_priority() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn SetThreadPriority(thread: *mut std::ffi::c_void, priority: i32) -> i32;
    }
    const HIGHEST: i32 = 2;
    // SAFETY: only affects the calling thread.
    unsafe { SetThreadPriority(GetCurrentThread(), HIGHEST) };
}
#[cfg(not(any(target_os = "macos", windows)))]
fn raise_priority() {}

/// Ask for the scheduling that the sound card's own thread has. Without it a
/// busy machine lets the callback wait for a helper that waits for a core.
/// Returns whether the system agreed.
#[cfg(target_os = "macos")]
fn meet_deadlines() -> bool {
    #[repr(C)]
    struct Timebase {
        numer: u32,
        denom: u32,
    }
    /// `thread_time_constraint_policy`, in ticks of the machine's clock.
    #[repr(C)]
    struct Constraint {
        period: u32,
        computation: u32,
        constraint: u32,
        preemptible: i32,
    }
    unsafe extern "C" {
        fn mach_timebase_info(info: *mut Timebase) -> i32;
        fn pthread_self() -> *mut std::ffi::c_void;
        fn pthread_mach_thread_np(thread: *mut std::ffi::c_void) -> u32;
        fn thread_policy_set(thread: u32, flavor: u32, policy: *const Constraint, count: u32) -> i32;
    }
    const TIME_CONSTRAINT: u32 = 2;
    let mut base = Timebase { numer: 1, denom: 1 };
    // SAFETY: plain system calls that only affect the calling thread; the
    // structures have the layout of the system headers. If the request is
    // refused the thread keeps its priority.
    unsafe {
        mach_timebase_info(&mut base);
        let ticks = |ms: f64| (ms * 1e6 * base.denom as f64 / base.numer.max(1) as f64) as u32;
        // Buffers of 10 ms are usual, and nothing may need more than half.
        let wish = Constraint { period: ticks(10.0), computation: ticks(5.0), constraint: ticks(10.0), preemptible: 1 };
        thread_policy_set(pthread_mach_thread_np(pthread_self()), TIME_CONSTRAINT, &wish, 4) == 0
    }
}
/// The class of threads that Windows has for this.
#[cfg(windows)]
fn meet_deadlines() -> bool {
    #[link(name = "avrt")]
    unsafe extern "system" {
        fn AvSetMmThreadCharacteristicsW(task: *const u16, index: *mut u32) -> *mut std::ffi::c_void;
    }
    let task: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
    let mut index = 0;
    // SAFETY: a text that ends in zero. It only affects the calling thread,
    // for as long as that lives.
    !unsafe { AvSetMmThreadCharacteristicsW(task.as_ptr(), &mut index) }.is_null()
}
#[cfg(not(any(target_os = "macos", windows)))]
fn meet_deadlines() -> bool {
    false
}

/// While this lives, the thread treats numbers too small to matter as zero.
/// Decaying filters and tails end up there, and processors may take a
/// hundred times longer for them.
pub(crate) struct Flush {
    before: u64,
}

impl Flush {
    #[cfg(target_arch = "aarch64")]
    pub fn on() -> Self {
        const FZ: u64 = 1 << 24;
        let before: u64;
        // SAFETY: the register only affects floating point in this thread,
        // and no code here relies on denormals.
        unsafe {
            std::arch::asm!("mrs {}, fpcr", out(reg) before, options(nomem, nostack));
            std::arch::asm!("msr fpcr, {}", in(reg) before | FZ, options(nomem, nostack));
        }
        Self { before }
    }
    #[cfg(target_arch = "x86_64")]
    pub fn on() -> Self {
        const FTZ_AND_DAZ: u32 = 1 << 15 | 1 << 6;
        let mut before = 0u32;
        // SAFETY: as above.
        unsafe {
            std::arch::asm!("stmxcsr [{}]", in(reg) &mut before, options(nostack));
            let now = before | FTZ_AND_DAZ;
            std::arch::asm!("ldmxcsr [{}]", in(reg) &now, options(nostack));
        }
        Self { before: before as u64 }
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    pub fn on() -> Self {
        Self { before: 0 }
    }
}

impl Drop for Flush {
    fn drop(&mut self) {
        // SAFETY: puts back what `on` found.
        #[cfg(target_arch = "aarch64")]
        unsafe {
            std::arch::asm!("msr fpcr, {}", in(reg) self.before, options(nomem, nostack));
        }
        #[cfg(target_arch = "x86_64")]
        unsafe {
            let before = self.before as u32;
            std::arch::asm!("ldmxcsr [{}]", in(reg) &before, options(nostack));
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        let _ = self.before;
    }
}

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
    #[cfg(target_os = "macos")]
    fn the_system_grants_deadlines() {
        assert!(std::thread::spawn(meet_deadlines).join().expect("no panic"));
    }

    #[test]
    fn denormals_are_flushed_only_meanwhile() {
        let tiny = std::hint::black_box(1e-40f32);
        let half = std::hint::black_box(0.5f32);
        assert!(tiny * half > 0.0);
        {
            let _flush = Flush::on();
            assert_eq!(std::hint::black_box(tiny) * std::hint::black_box(half), 0.0);
        }
        assert!(std::hint::black_box(tiny) * std::hint::black_box(half) > 0.0);
    }

    #[test]
    fn respects_dependencies_every_round() {
        let pool = Pool::new(3);
        for round in 0..5000 {
            if round == 2500 {
                pool.go_live();
            }
            let deps = (0..12).map(|i| if i < 8 { vec![] } else { vec![i - 8, i - 7, i - 1] }).collect();
            let t = Tree { deps, at: (0..12).map(|_| AtomicUsize::new(0)).collect(), clock: AtomicUsize::new(0) };
            pool.run(&t);
            assert_eq!(t.clock.load(Ordering::SeqCst), 12);
        }
    }
}
