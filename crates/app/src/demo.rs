//! A little looping arpeggio so there's something to hear without a
//! MIDI keyboard.

use innards_engine::Event;

pub struct Scheduled {
    pub time: f64,
    pub event: Event,
}

const STEP: f64 = 0.15; // a 16th note at 100 bpm
const STEPS_PER_BAR: usize = 16;

/// One loop of the pattern, sorted by time, every note closed before the
/// end. Returns (events, loop length in seconds).
pub fn pattern() -> (Vec<Scheduled>, f64) {
    let chords: [[u8; 4]; 4] = [
        [57, 60, 64, 69], // Am
        [53, 57, 60, 65], // F
        [48, 55, 60, 64], // C
        [55, 59, 62, 67], // G
    ];
    let arp = [0, 1, 2, 3, 2, 1, 3, 2];
    let mut ev = Vec::new();
    let mut on = |t: f64, len: f64, note: u8, velocity: f32| {
        ev.push(Scheduled {
            time: t,
            event: Event::NoteOn { note, velocity },
        });
        ev.push(Scheduled {
            time: t + len,
            event: Event::NoteOff { note },
        });
    };
    for (bar, chord) in chords.iter().enumerate() {
        let t0 = bar as f64 * STEPS_PER_BAR as f64 * STEP;
        on(t0, STEPS_PER_BAR as f64 * STEP * 0.95, chord[0] - 12, 0.55);
        for s in 0..STEPS_PER_BAR {
            let i = arp[s % arp.len()];
            let octave = if s >= 8 { 12 } else { 0 };
            let accent = if s % 4 == 0 { 0.9 } else { 0.6 };
            on(t0 + s as f64 * STEP, STEP * 2.5, chord[i] + octave, accent);
        }
    }
    // note-offs before note-ons at equal times, so retriggers work
    ev.sort_by(|a, b| {
        a.time
            .total_cmp(&b.time)
            .then(matches!(a.event, Event::NoteOn { .. }).cmp(&matches!(b.event, Event::NoteOn { .. })))
    });
    (ev, chords.len() as f64 * STEPS_PER_BAR as f64 * STEP)
}

/// Endless iterator over the pattern, looped.
pub fn looped() -> impl Iterator<Item = Scheduled> {
    let (events, len) = pattern();
    (0u64..).flat_map(move |cycle| {
        let offset = cycle as f64 * len;
        events
            .iter()
            .map(|s| Scheduled {
                time: s.time + offset,
                event: s.event,
            })
            .collect::<Vec<_>>()
    })
}
