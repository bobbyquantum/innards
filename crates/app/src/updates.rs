//! Is there a newer version? Only asked when somebody presses the button, and
//! GitHub is told nothing but that somebody asked. The page needs none of it: it
//! is always the newest and says so itself.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use innards_ui::Waker;

use crate::desk::Desk;
use crate::{links, news};

/// What is known about newer versions.
#[derive(Default)]
pub enum Updates {
    #[default]
    NotAsked,
    Asking(Receiver<Option<String>>),
    Newest,
    /// This one is there.
    Newer(String),
    NoAnswer,
}

impl Updates {
    /// `how` finds the address that the latest release has.
    pub fn ask(&mut self, waker: Waker, how: impl FnOnce() -> Option<String> + Send + 'static) {
        if matches!(self, Self::Asking(_)) {
            return;
        }
        let (tx, rx) = channel();
        *self = Self::Asking(rx);
        innards_host::work::spawn(move || {
            // Nobody waits any more when the program was closed.
            _ = tx.send(how());
            waker.wake();
        });
    }

    /// Take in the answer if it has come.
    pub fn follow(&mut self) {
        let Self::Asking(rx) = self else { return };
        *self = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok(Some(address)) => Self::judge(&address, news::VERSION),
            Ok(None) | Err(TryRecvError::Disconnected) => Self::NoAnswer,
        };
    }

    fn judge(address: &str, mine: &str) -> Self {
        let there = address.rsplit_once("/tag/v").map(|(_, v)| v.trim());
        match there.and_then(|v| Some((v, number(v)?))) {
            Some((v, n)) if Some(n) > number(mine) => Self::Newer(v.into()),
            Some(_) => Self::Newest,
            None => Self::NoAnswer,
        }
    }

    /// In a few words.
    pub fn text(&self) -> String {
        match self {
            Self::NotAsked => String::new(),
            Self::Asking(_) => "Asking GitHub…".into(),
            Self::Newest => "You have the newest version".into(),
            Self::Newer(v) => format!("{v} is ready"),
            Self::NoAnswer => "GitHub didn't answer".into(),
        }
    }
}

/// `1.2.3`, and nothing else.
pub(crate) fn number(v: &str) -> Option<[u32; 3]> {
    let mut parts = v.split('.').map(|n| n.parse().ok());
    let n = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(n)
}

impl Desk {
    pub fn check_for_updates(&mut self, waker: Waker) {
        let offline = self.is_offline();
        self.updates.ask(waker, move || if offline { None } else { innards_host::leads_to(links::LATEST) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        let of = |v: &str| Updates::judge(&format!("{}/releases/tag/v{v}", links::HOME), "0.9.2");
        assert!(matches!(of("0.9.2"), Updates::Newest) && matches!(of("0.9.1"), Updates::Newest));
        for v in ["0.9.3", "0.9.10", "0.10.0", "1.0.0"] {
            assert!(matches!(of(v), Updates::Newer(n) if n == v), "{v}");
        }
        for v in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.3/../evil"] {
            assert!(matches!(of(v), Updates::NoAnswer), "{v}");
        }
        assert!(matches!(Updates::judge(links::HOME, "0.9.2"), Updates::NoAnswer));
        assert!(number(news::VERSION).is_some() && links::LATEST.starts_with(links::HOME));
    }
}
