//! Work that may take long, away from the interface.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use innards_host::work::{self, Next};
use innards_ui::Waker;

/// Something being made on another thread. Dropping it means nobody waits
/// for the result any more.
pub struct Job<T> {
    rx: Receiver<T>,
    /// When it was begun, for "still working" signs.
    pub since: f64,
    polled: bool,
}

pub enum Poll<T> {
    Working,
    Done(T),
    /// It gave up.
    Failed,
}

impl<T: Send + 'static> Job<T> {
    pub fn new(waker: Waker, now: f64, f: impl FnOnce() -> T + Send + 'static) -> Self {
        let (tx, rx) = channel();
        work::spawn(move || {
            let _ = tx.send(f());
            waker.wake();
        });
        Self { rx, since: now, polled: false }
    }

    /// Something long that is made in pieces, until one of them has the
    /// result: in a browser the sound needs its turn in between.
    pub fn pieces(waker: Waker, now: f64, mut piece: impl FnMut() -> Option<T> + Send + 'static) -> Self {
        let (tx, rx) = channel();
        work::repeat(move || {
            let Some(x) = piece() else { return Next::Now };
            let _ = tx.send(x);
            waker.wake();
            Next::Never
        });
        Self { rx, since: now, polled: false }
    }

    /// The first look waits for a moment, so that quick work is done in the
    /// frame it was asked for. With `patient` it waits as long as it takes.
    pub fn poll(&mut self, patient: bool) -> Poll<T> {
        let first = !std::mem::replace(&mut self.polled, true);
        if patient {
            return work::wait(&self.rx).map_or(Poll::Failed, Poll::Done);
        }
        if first && let Ok(x) = work::wait_for(&self.rx, Duration::from_millis(8)) {
            return Poll::Done(x);
        }
        match self.rx.try_recv() {
            Ok(x) => Poll::Done(x),
            Err(TryRecvError::Empty) => Poll::Working,
            Err(TryRecvError::Disconnected) => Poll::Failed,
        }
    }
}
