//! On Windows nobody installs innards, so nobody tells Windows what its files
//! are. A button in the settings does. On a Mac the app says it by itself.

use crate::desk::Desk;

#[cfg(windows)]
const OWN: [innards_host::endings::Kind; 3] = [
    (innards_song::file::EXTENSION, "innards.song", "innards song"),
    (innards_song::pack::ORGAN, "innards.organ", "innards instrument"),
    (innards_song::pack::TRANSPLANT, "innards.transplant", "innards instruments"),
];

/// `innards double-click on`, or `off`.
pub fn command(word: &str) -> anyhow::Result<()> {
    let on = match word {
        "on" => true,
        "off" => false,
        _ => anyhow::bail!("usage: innards double-click on, or innards double-click off"),
    };
    #[cfg(windows)]
    {
        turn(on)?;
        println!("A double-click on a song {}", if on { "opens innards" } else { "no longer opens innards" });
        Ok(())
    }
    #[cfg(not(windows))]
    anyhow::bail!("only Windows needs to be told, not to turn it {}", if on { "on" } else { "off" })
}

#[cfg(windows)]
fn turn(on: bool) -> std::io::Result<()> {
    if on { innards_host::endings::take(&OWN, &std::env::current_exe()?) } else { innards_host::endings::leave(&OWN) }
}

impl Desk {
    /// Does a double-click on a song open this innards? Another copy of it
    /// doesn't count: that one may be gone tomorrow.
    pub fn look_at_endings(&mut self) {
        #[cfg(windows)]
        if let Ok(p) = std::env::current_exe() {
            self.opens_files = Some(innards_host::endings::are_ours(&OWN, &p));
        }
    }

    pub fn open_files_here(&mut self, on: bool) {
        if self.is_offline() {
            return;
        }
        #[cfg(windows)]
        {
            let done = turn(on);
            self.look_at_endings();
            match done {
                Ok(()) if on => self.notice("A double-click on a song opens it here, as long as innards stays in this folder"),
                Ok(()) => self.notice("Windows no longer opens songs in innards"),
                Err(e) => self.complain(format!("Windows didn't take it: {}", innards_dsp::words::plain(&e))),
            }
        }
        #[cfg(not(windows))]
        let _ = on;
    }
}
