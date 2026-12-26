//! Hearing yourself: the microphone, live through the devices of an audio
//! track. It belongs to whoever sits here and not to the song, so it is no
//! undo step and isn't saved.

use innards_song::TrackKind;

use super::Desk;
use crate::audio::{self, Ears};

/// Seconds of nothing but zeros after which something must be wrong.
pub(super) const PATIENCE: f32 = 3.0;
pub(super) const ALLOWED: &str = if innards_host::WEB {
    "Is the right one chosen in the browser, and allowed in the settings of the system?"
} else {
    "Is it allowed in System Settings, under Privacy?"
};

#[derive(Default)]
pub(super) struct OwnEars {
    /// The track, and the microphone; none in tests and pictures.
    on: Option<(u64, Option<Ears>)>,
    waited: f32,
}

impl Desk {
    /// The track that somebody is heard through.
    pub fn singer(&self) -> Option<u64> {
        self.ears.on.as_ref().map(|h| h.0)
    }

    /// Put the microphone through this track, or stop that.
    pub fn hear_live(&mut self, track: u64) {
        if self.singer() == Some(track) {
            return self.hear_nobody();
        }
        if self.p.track(track).is_none_or(|t| t.kind != TrackKind::Audio) {
            return self.complain("Only audio tracks hear the microphone");
        }
        let ears = match self.ears.on.take() {
            Some((_, ears)) => ears,
            None if self.is_offline() => None,
            None => match Ears::open(self.studio.ear(), &self.library) {
                Ok(e) => Some(e),
                Err(e) => return self.complain(format!("Can't hear you: {}", audio::plain(&e))),
            },
        };
        self.ears = OwnEars { on: Some((track, ears)), waited: 0.0 };
        self.studio.hear(track);
        // A browser doesn't say what it plays through.
        if self.is_live() && (innards_host::WEB || self.output_name().to_lowercase().contains("speaker")) {
            self.notice("You are heard. Use headphones: the microphone also hears these speakers, and they can start to howl");
        }
    }

    pub fn hear_nobody(&mut self) {
        self.studio.hear(0);
        self.ears = OwnEars::default();
    }

    /// Find out how late the microphone is, in silence.
    #[cfg(any(test, target_family = "wasm"))]
    pub fn measure_microphone(&mut self) {
        self.stop_recording();
        self.stop();
        audio::measure();
    }

    /// Another engine: open the microphone again for it.
    pub(super) fn hear_again(&mut self) {
        if let Some(track) = self.singer() {
            self.ears = OwnEars::default();
            self.hear_live(track);
        }
    }

    pub(super) fn follow_ears(&mut self, dt: f32) {
        let Some((track, ears)) = &self.ears.on else { return };
        let (track, gone) = (*track, ears.as_ref().is_some_and(Ears::is_gone));
        let why = ears.as_ref().and_then(Ears::trouble).unwrap_or("the microphone is gone");
        let quiet = ears.as_ref().is_some_and(Ears::is_deaf);
        if self.p.track(track).is_none_or(|t| t.kind != TrackKind::Audio) {
            self.hear_nobody();
        } else if self.studio.howled() {
            self.hear_nobody();
            self.complain("The microphone was switched off, since it heard the speakers and began to howl. With headphones it can't");
        } else if gone {
            self.hear_nobody();
            self.complain(format!("Can't hear you any more: {why}"));
        } else if quiet {
            let before = self.ears.waited;
            self.ears.waited += dt;
            if before < PATIENCE && self.ears.waited >= PATIENCE {
                self.complain(format!("Nothing comes from the microphone. {ALLOWED}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_microphone_goes_through_one_audio_track() {
        let mut d = Desk::offline();
        let (a, b, i) = d.edit("tracks", |p| {
            (p.add_track("a", TrackKind::Audio, 0.0), p.add_track("b", TrackKind::Audio, 0.0), p.add_track("i", TrackKind::Instrument, 0.0))
        });
        let undo = d.history.revision;
        d.hear_live(i);
        assert_eq!(d.singer(), None);
        assert!(d.notices.pop().unwrap().bad);
        d.hear_live(a);
        assert_eq!(d.singer(), Some(a));
        let sing = d.studio.ear();
        let heard = |d: &mut Desk, t: u64| {
            for _ in 0..20 {
                sing.put(d.studio.sample_rate(), (0..480).map(|k| [(k as f32 * 0.1).sin() * 0.3; 2]));
                d.run(480.0 / d.studio.sample_rate());
            }
            d.tick(0.01);
            d.level(t).peak[0] > 0.05
        };
        assert!(heard(&mut d, a) && !heard(&mut d, b));
        d.hear_live(b);
        heard(&mut d, b);
        assert!(heard(&mut d, b) && !heard(&mut d, a), "one at a time");
        d.hear_live(b);
        heard(&mut d, b);
        assert!(d.singer().is_none() && !heard(&mut d, b));
        assert_eq!(d.history.revision, undo, "nothing of the song changed");
        // A track that is deleted takes it along.
        d.hear_live(a);
        d.edit("delete", |p| p.tracks.retain(|t| t.id != a));
        d.tick(0.01);
        assert_eq!(d.singer(), None);
    }

    #[test]
    fn a_howl_ends_by_itself() {
        let mut d = Desk::offline();
        let a = d.edit("track", |p| p.add_track("a", TrackKind::Audio, 0.0));
        d.hear_live(a);
        let sing = d.studio.ear();
        for _ in 0..150 {
            sing.put(d.studio.sample_rate(), (0..480).map(|k| [(k as f32 * 0.3).sin(); 2]));
            d.run(480.0 / d.studio.sample_rate());
        }
        d.tick(0.01);
        assert_eq!(d.singer(), None);
        assert!(d.notices.last().unwrap().text.contains("howl"));
    }
}
