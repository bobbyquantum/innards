//! Work beside the interface.
//!
//! On a computer it has threads of its own. A browser gives us none: there
//! it waits in a queue, and the page does as much of it between two frames as
//! the sound leaves time for (see `go_on`). A piece of work can't be
//! interrupted, so whatever takes long should come in pieces: [`repeat`],
//! [`Worker`].

use std::sync::mpsc::{Receiver, RecvError, RecvTimeoutError};
use std::time::Duration;

#[cfg(any(test, target_family = "wasm"))]
#[path = "queue.rs"]
mod queue;
#[cfg(target_family = "wasm")]
pub(crate) use queue::add;
#[cfg(target_family = "wasm")]
pub use queue::{go_on, is_idle};

/// What a piece of work that is done over and over wants next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    /// To go on.
    Now,
    /// To go on after a while.
    After(Duration),
    /// Nothing: it is done.
    Never,
}

/// Do something that somebody waits for.
pub fn spawn(f: impl FnOnce() + Send + 'static) {
    #[cfg(not(target_family = "wasm"))]
    std::thread::spawn(f);
    #[cfg(target_family = "wasm")]
    queue::add(Box::new(f));
}

/// Do something that somebody waits for and that goes much faster when other
/// things have been made before. In a browser helpers of the page make them,
/// several at once; a computer does it all here.
pub fn spawn_after(needs: impl FnOnce() -> Vec<String>, f: impl FnOnce() + Send + 'static) {
    #[cfg(not(target_family = "wasm"))]
    {
        let _ = needs;
        std::thread::spawn(f);
    }
    #[cfg(target_family = "wasm")]
    crate::web::make(needs(), Box::new(f));
}

/// Do something that would be nice to have.
pub fn spare(f: impl FnOnce() + Send + 'static) {
    #[cfg(not(target_family = "wasm"))]
    std::thread::spawn(f);
    #[cfg(target_family = "wasm")]
    queue::add_spare(Duration::ZERO, Box::new(f));
}

/// Do something that comes in pieces.
pub fn repeat(mut piece: impl FnMut() -> Next + Send + 'static) {
    #[cfg(not(target_family = "wasm"))]
    std::thread::spawn(move || {
        loop {
            match piece() {
                Next::Now => {}
                Next::After(d) => std::thread::sleep(d),
                Next::Never => return,
            }
        }
    });
    #[cfg(target_family = "wasm")]
    queue::add_spare(
        Duration::ZERO,
        Box::new(move || match piece() {
            Next::Now => repeat(piece),
            Next::After(d) => queue::add_spare(d, Box::new(move || repeat(piece))),
            Next::Never => {}
        }),
    );
}

/// Somebody who does one thing after the other, in the order they came in.
pub struct Worker<T> {
    #[cfg(not(target_family = "wasm"))]
    orders: std::sync::mpsc::Sender<T>,
    #[cfg(target_family = "wasm")]
    each: std::rc::Rc<std::cell::RefCell<dyn FnMut(T) -> bool>>,
}

impl<T: Send + 'static> Worker<T> {
    /// `each` returns false when nobody wants its results any more.
    pub fn new(each: impl FnMut(T) -> bool + Send + 'static) -> Self {
        Self::after(|| (), each)
    }

    /// Does `first` before anything else.
    pub fn after(first: impl FnOnce() + Send + 'static, mut each: impl FnMut(T) -> bool + Send + 'static) -> Self {
        #[cfg(not(target_family = "wasm"))]
        {
            let (orders, todo) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                first();
                for x in todo {
                    if !each(x) {
                        break;
                    }
                }
            });
            Self { orders }
        }
        #[cfg(target_family = "wasm")]
        {
            let mut first = Some(first);
            let each = move |x| {
                first.take().into_iter().for_each(|f| f());
                each(x)
            };
            Self { each: std::rc::Rc::new(std::cell::RefCell::new(each)) }
        }
    }

    /// False if the worker is gone.
    pub fn send(&self, x: T) -> bool {
        #[cfg(not(target_family = "wasm"))]
        return self.orders.send(x).is_ok();
        #[cfg(target_family = "wasm")]
        {
            let each = self.each.clone();
            queue::add(Box::new(move || {
                each.borrow_mut()(x);
            }));
            true
        }
    }
}

/// Something that takes one turn after another until it is over, and is then
/// handed back.
pub struct Turning<S> {
    #[cfg(not(target_family = "wasm"))]
    thread: std::thread::JoinHandle<S>,
    #[cfg(target_family = "wasm")]
    state: std::rc::Rc<std::cell::RefCell<Option<S>>>,
    #[cfg(target_family = "wasm")]
    turn: fn(&mut S) -> bool,
}

impl<S: Send + 'static> Turning<S> {
    /// `turn` waits by itself for something to do (see [`listen`]) and
    /// returns false when it is over. In a browser it is called `every` so
    /// often.
    #[cfg_attr(target_family = "wasm", allow(unused_mut))]
    pub fn start(mut state: S, turn: fn(&mut S) -> bool, every: Duration) -> Self {
        #[cfg(not(target_family = "wasm"))]
        {
            let _ = every;
            let thread = std::thread::spawn(move || {
                while turn(&mut state) {}
                state
            });
            Self { thread }
        }
        #[cfg(target_family = "wasm")]
        {
            let state = std::rc::Rc::new(std::cell::RefCell::new(Some(state)));
            take_turns(state.clone(), turn, every);
            Self { state, turn }
        }
    }

    /// Wait until it is over, which somebody has to have told it. `None` if
    /// it broke.
    pub fn finish(self) -> Option<S> {
        #[cfg(not(target_family = "wasm"))]
        return self.thread.join().ok();
        #[cfg(target_family = "wasm")]
        {
            let mut s = self.state.borrow_mut().take()?;
            while (self.turn)(&mut s) {}
            Some(s)
        }
    }
}

#[cfg(target_family = "wasm")]
fn take_turns<S: 'static>(state: std::rc::Rc<std::cell::RefCell<Option<S>>>, turn: fn(&mut S) -> bool, every: Duration) {
    queue::add_spare(
        every,
        Box::new(move || {
            // Gone when somebody has finished it.
            let on = state.borrow_mut().as_mut().is_some_and(turn);
            if on {
                take_turns(state, turn, every);
            }
        }),
    );
}

/// Wait for an answer.
pub fn wait<T>(rx: &Receiver<T>) -> Result<T, RecvError> {
    #[cfg(not(target_family = "wasm"))]
    return rx.recv();
    #[cfg(target_family = "wasm")]
    return queue::work_for(rx, Duration::MAX).map_err(|_| RecvError);
}

/// Wait for an answer, but not longer than this.
pub fn wait_for<T>(rx: &Receiver<T>, patience: Duration) -> Result<T, RecvTimeoutError> {
    #[cfg(not(target_family = "wasm"))]
    return rx.recv_timeout(patience);
    #[cfg(target_family = "wasm")]
    return queue::work_for(rx, patience);
}

/// Wait for an order, with nothing else to do meanwhile. In a browser others
/// have: it only looks.
pub fn listen<T>(rx: &Receiver<T>, patience: Duration) -> Result<T, RecvTimeoutError> {
    #[cfg(not(target_family = "wasm"))]
    return rx.recv_timeout(patience);
    #[cfg(target_family = "wasm")]
    {
        let _ = patience;
        rx.try_recv().map_err(|e| match e {
            std::sync::mpsc::TryRecvError::Empty => RecvTimeoutError::Timeout,
            std::sync::mpsc::TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
        })
    }
}

/// Between two looks at whether work is done that somebody waits for.
pub fn rest(d: Duration) {
    #[cfg(not(target_family = "wasm"))]
    std::thread::sleep(d);
    #[cfg(target_family = "wasm")]
    {
        let _ = d;
        queue::one(true);
    }
}
