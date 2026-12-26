//! Work without threads: a queue, done bit by bit.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};

use crate::time::{Duration, Instant};

type Task = Box<dyn FnOnce()>;

#[derive(Default)]
struct Queue {
    /// Somebody waits for these.
    soon: VecDeque<Task>,
    /// And nobody for these; not before the time that goes with them.
    spare: VecDeque<(Option<Instant>, Task)>,
}

thread_local! {
    static QUEUE: RefCell<Queue> = RefCell::default();
}

pub fn add(f: Task) {
    QUEUE.with_borrow_mut(|q| q.soon.push_back(f));
}

pub fn add_spare(after: Duration, f: Task) {
    let at = (!after.is_zero()).then(|| Instant::now() + after);
    QUEUE.with_borrow_mut(|q| q.spare.push_back((at, f)));
}

/// Nobody waits for them, but whatever is so late has its turn anyway.
const TOO_LATE: Duration = Duration::from_secs(2);

/// Do one thing. With `all`, also what nobody waits for. False if there was
/// nothing to do.
pub fn one(all: bool) -> bool {
    // Files that are still on their way may be needed by any of them.
    if crate::fs::is_fetching() {
        return false;
    }
    let task = QUEUE.with_borrow_mut(|q| {
        q.soon.pop_front().or_else(|| {
            let now = Instant::now();
            let due = |t: &(Option<Instant>, Task)| if all { t.0.is_none_or(|t| t <= now) } else { t.0.is_some_and(|t| t + TOO_LATE <= now) };
            let i = q.spare.iter().position(due)?;
            q.spare.remove(i).map(|t| t.1)
        })
    });
    // The queue is free again: it may want to add to it.
    task.map(|f| f()).is_some()
}

/// Work until then. What has begun is finished, however long that takes, so
/// nothing is begun when time is up already.
#[cfg_attr(test, allow(dead_code))]
pub fn go_on(until: Instant, all: bool) {
    while Instant::now() < until && one(all) {}
}

/// Nothing is waiting to be done now.
#[cfg_attr(test, allow(dead_code))]
pub fn is_idle() -> bool {
    let now = Instant::now();
    QUEUE.with_borrow(|q| q.soon.is_empty() && q.spare.iter().all(|t| t.0.is_some_and(|t| t > now)))
}

/// Do what is waiting until the answer is there. If it doesn't come from
/// that, it never will.
pub fn work_for<T>(rx: &Receiver<T>, patience: Duration) -> Result<T, RecvTimeoutError> {
    let since = Instant::now();
    loop {
        match rx.try_recv() {
            Ok(x) => return Ok(x),
            Err(TryRecvError::Disconnected) => return Err(RecvTimeoutError::Disconnected),
            Err(TryRecvError::Empty) => {}
        }
        if since.elapsed() >= patience || !one(true) {
            return Err(RecvTimeoutError::Timeout);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn what_somebody_waits_for_goes_first() {
        let (tx, rx) = channel();
        let say = |x: i32| {
            let tx = tx.clone();
            Box::new(move || {
                let _ = tx.send(x);
            })
        };
        add_spare(Duration::ZERO, say(3));
        add_spare(Duration::from_secs(1000), say(4));
        add(say(1));
        add(say(2));
        assert!(!is_idle());
        assert_eq!(work_for(&rx, Duration::MAX), Ok(1));
        assert_eq!(work_for(&rx, Duration::ZERO), Err(RecvTimeoutError::Timeout));
        go_on(Instant::now() + Duration::from_secs(5), true);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [2, 3]);
        assert!(is_idle());
        // What is much too late is done when time is short, too.
        QUEUE.with_borrow_mut(|q| q.spare.push_back((Instant::now().checked_sub(TOO_LATE), say(5))));
        add_spare(Duration::ZERO, say(6));
        assert!(one(false) && !one(false));
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [5]);
        one(true);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [6]);
        assert_eq!(work_for(&rx, Duration::MAX), Err(RecvTimeoutError::Timeout));
    }
}
