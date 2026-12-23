//! frame by frame: the stock chip with its three pitch movements torn out
//! and rebuilt the way an old console did them, from a counter and tables.
//!
//! Sixty times a second the machine wakes up, adds one to a counter and
//! writes a new pitch to the sound chip. That is all an arpeggio, a vibrato
//! or a drum ever was. Here the counter is one box, and each of the three
//! movements is another that looks up the counter in a list. The song
//! rewrites the arpeggio's list for every chord: see the lanes of "Pulse two".

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{NodeKind, ParamSpec, Patch, PatchBuilder, Port, Section, Unit, View, VoiceMode};

type B = PatchBuilder;

/// A knob that only knows whole numbers.
fn whole(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).steps().doc(doc)
}

pub fn patch() -> Arc<Patch> {
    let stock = innards_devices::patch("chip").expect("the stock chip exists");
    let mut p = (*stock).clone();
    p.name = "frame by frame".into();
    p.meta.blurb = "A console pulse whose arpeggio, vibrato and sweep are built from one frame counter and three little tables.".into();
    p.meta.hue = 0.47;
    p.meta.voice = Some(VoiceMode::mono(0.0, false));

    let clock = p.add_node("frame counter".into(), NodeKind::Sub(frame_counter()), [0.0, 0.0]);
    let mut swap = |old: &str, name: &str, new: Arc<Patch>| {
        let node = p.nodes.iter_mut().find(|n| n.label == old).expect("the stock chip has this part");
        node.label = name.into();
        node.kind = NodeKind::Sub(new);
        let id = node.id;
        p.connect(Port { node: clock, port: 0 }, Port { node: id, port: 0 }).expect("numbers fit numbers");
    };
    swap("arpeggio", "arpeggio table", arpeggio());
    swap("vibrato", "vibrato table", vibrato());
    swap("slide", "sweep table", sweep());
    // The new box has no place yet; let the editor arrange everything.
    p.nodes.iter_mut().for_each(|n| n.pos = None);

    let section = |title: &str, view, params: &[&str], source: Option<&str>| Section {
        title: title.into(),
        view,
        params: params.iter().map(|s| s.to_string()).collect(),
        source: source.map(Into::into),
    };
    let keep = |title: &str| stock.meta.sections.iter().find(|s| s.title == title).cloned().expect("section exists");
    let mut first = keep("Channel 1");
    first.params.retain(|k| k != "vibrato");
    p.meta.sections = vec![
        first,
        keep("Channel 2"),
        section("Frame counter", View::Knobs, &["frames"], None),
        section("Arpeggio table", View::Knobs, &["chord notes", "frames per note", "step 2", "step 3", "step 4"], None),
        section("Vibrato table", View::Steps, &["vibrato", "vibrato wait", "vibrato frames"], Some("vibrato table/eight steps")),
        section("Sweep table", View::Knobs, &["sweep", "sweep frames"], None),
        keep("Volume"),
        keep("Output"),
    ];
    Arc::new(p)
}

/// Counts from zero with every note.
fn frame_counter() -> Arc<Patch> {
    let mut b = B::new("frame counter");
    let rate = b.knob(ParamSpec::new("frames", 60.0, 10.0, 120.0).unit(Unit::Hz).doc("How often per second the machine may change its mind. Turn it down to watch the trick happen."));
    let trig = b.voice_trigger();
    // A very slow ramp is a stopwatch: sixteen seconds from 0 to 1.
    let slow = b.konst(1.0 / 16.0);
    let ramp = b.kernel("stopwatch", "lfo", Config::default(), &[("hz", slow), ("trig", trig)]);
    let seconds = b.scale(ramp.out("phase"), 16.0);
    let seconds = b.label(seconds, "seconds");
    let frames = b.mul(seconds, rate);
    let frame = b.floor(frames);
    b.output("frame", frame);
    b.build()
}

/// Round and round through up to four notes: a chord on one channel.
fn arpeggio() -> Arc<Patch> {
    let mut b = B::new("arpeggio table");
    let frame = b.input("frame");
    let notes = b.knob(whole("chord notes", 1.0, 1.0, 4.0, "How many notes of the table are played before it starts over; 1 is a plain note."));
    let hold = b.knob(whole("frames per note", 2.0, 1.0, 16.0, "Frames before the next note: 1 is a buzz, 2 a shimmer, 8 a tune."));
    let turns = b.div(frame, hold);
    let turns = b.floor(turns);
    // Remainder of a division, a shade above so that rounding can't miss.
    let turns = b.offset(turns, 0.02);
    let round = b.div(turns, notes);
    let place = b.wrap(round);
    let place = b.mul(place, notes);
    let place = b.floor(place);
    let place = b.label(place, "place in the table");
    let mut out = b.konst(0.0);
    for (k, usual) in [(2, 4.0), (3, 7.0), (4, 12.0)] {
        let spec = ParamSpec::new(&format!("step {k}"), usual, -24.0, 24.0).steps().unit(Unit::Semitones);
        let note = b.knob(spec.doc("What this line of the table adds to the key you play."));
        let before = b.konst(k as f32 - 1.5);
        let reached = b.gt(place, before);
        out = b.select(reached, note, out);
    }
    b.output("semitones", out);
    b.build()
}

/// Up, up, back, down, down, back: eight steps that start late.
fn vibrato() -> Arc<Patch> {
    let mut b = B::new("vibrato table");
    let frame = b.input("frame");
    let depth = b.knob(ParamSpec::new("vibrato", 0.0, 0.0, 1.0).unit(Unit::Percent).doc("How far the table bends the pitch; at the top, a semitone either way."));
    let wait = b.knob(whole("vibrato wait", 18.0, 0.0, 120.0, "Frames before the vibrato begins: a singer holds the note first."));
    let hold = b.knob(whole("vibrato frames", 1.0, 1.0, 8.0, "Frames per step: more is slower."));
    let since = b.sub(frame, wait);
    let zero = b.konst(0.0);
    let since = b.max(since, zero);
    let place = b.div(since, hold);
    let one = b.konst(1.0);
    let points = [0.0, 0.5, 1.0, 0.5, 0.0, -0.5, -1.0, -0.5].map(|y| [y, 0.9]).to_vec();
    let table = b.kernel("eight steps", "steps", Config { points, ..Default::default() }, &[("beats", place), ("rate", one)]);
    // Squared, so that the small amounts have most of the knob.
    let depth = b.mul(depth, depth);
    let bend = b.mul(table.out("value"), depth);
    let begun = b.gt(since, zero);
    let bend = b.mul(bend, begun);
    b.output("semitones", bend);
    b.build()
}

/// Starts away from the note and walks home, one step per frame.
fn sweep() -> Arc<Patch> {
    let mut b = B::new("sweep table");
    let frame = b.input("frame");
    let step = b.knob(ParamSpec::new("sweep", 0.0, -12.0, 12.0).unit(Unit::Semitones).doc("Size of each step on the way to the note. Large ones make lasers and drums."));
    let count = b.knob(whole("sweep frames", 4.0, 0.0, 64.0, "How many steps away the note begins."));
    let left = b.sub(count, frame);
    let zero = b.konst(0.0);
    let left = b.max(left, zero);
    let left = b.label(left, "steps left");
    let away = b.mul(left, step);
    b.output("semitones", away);
    b.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_dsp::SamplePool;
    use innards_engine::{Clock, CompileOptions, Event, Host, Timed};

    #[test]
    fn faceplate_is_complete() {
        let faults = innards_devices::check::structure(&patch(), &[]);
        assert!(faults.is_empty(), "{faults:?}");
        let r = innards_devices::check::measure("frame by frame", &patch(), &Default::default(), &SamplePool::default());
        println!("rms {:.1} peak {:.1} cpu {:.1}%", r.rms_db, r.peak_db, r.cpu);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
    }

    /// Cycles per second in each frame of a held A3, from the rising edges.
    fn pitches(knobs: &[(&str, f32)], frames: usize) -> Vec<f32> {
        let (host, mut e) = Host::new(&patch(), CompileOptions::new(48_000.0, 1), VoiceMode::mono(0.0, false)).expect("compiles");
        for (k, v) in [("echo", 0.0), ("second", 0.0), ("steps", 0.0), ("sustain", 1.0), ("wave", 2.0)].iter().chain(knobs) {
            assert!(host.set_param(k, *v), "no knob {k}");
        }
        // Slow frames of a tenth of a second, long enough to count waves in.
        host.set_param("frames", 10.0);
        (0..frames)
            .map(|f| {
                let on = [Timed { frame: 0, event: Event::on(57, 0.8) }];
                let (mut l, mut r) = (vec![0.0f32; 4800], vec![0.0f32; 4800]);
                e.process(&Clock::default(), &[], if f == 0 { &on } else { &[] }, &mut [&mut l, &mut r]);
                let up: Vec<usize> = (400..4400).filter(|&i| l[i - 1] <= 0.0 && l[i] > 0.0).collect();
                (up.len() - 1) as f32 * 48_000.0 / (up[up.len() - 1] - up[0]) as f32
            })
            .collect()
    }

    fn semitones(hz: Vec<f32>) -> Vec<f32> {
        hz.iter().map(|h| 12.0 * (h / 220.0).log2()).collect()
    }

    fn near(got: Vec<f32>, want: &[f32]) {
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.12), "{got:?} is not {want:?}");
    }

    #[test]
    fn the_arpeggio_reads_its_table() {
        let knobs = [("chord notes", 3.0), ("frames per note", 1.0), ("step 2", 3.0), ("step 3", 8.0)];
        near(semitones(pitches(&knobs, 7)), &[0.0, 3.0, 8.0, 0.0, 3.0, 8.0, 0.0]);
        let knobs = [("chord notes", 4.0), ("frames per note", 2.0)];
        near(semitones(pitches(&knobs, 8)), &[0.0, 0.0, 4.0, 4.0, 7.0, 7.0, 12.0, 12.0]);
    }

    #[test]
    fn vibrato_waits_and_sweep_walks_home() {
        let knobs = [("vibrato", 1.0), ("vibrato wait", 2.0)];
        near(semitones(pitches(&knobs, 9)), &[0.0, 0.0, 0.0, 0.5, 1.0, 0.5, 0.0, -0.5, -1.0]);
        let knobs = [("sweep", 2.0), ("sweep frames", 3.0)];
        near(semitones(pitches(&knobs, 5)), &[6.0, 4.0, 2.0, 0.0, 0.0]);
    }
}
