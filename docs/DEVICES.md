# Building stock devices

A stock device is a `Patch` built in Rust with `PatchBuilder` from primitives,
native kernels and circuits, plus presets. Users *open* these, so a patch is
also documentation of how such an instrument works.

* **Where:** one module per family in `crates/devices/src/`, exporting
  `pub const DEVICES: &[DeviceDef]`, added to `FAMILIES` in `lib.rs`. Read
  `lib.rs`, `check.rs`, `crates/engine/src/{builder,prim,graph,voices}.rs`.
* **Catalogue:** `cargo run -p innards-engine --example kernels [group|kind]`
  prints kernels with ports, ranges and docs.
* **Ports:** instruments have outputs `left`, `right` and no inputs. Effects have
  inputs `left`, `right`, optionally `side l`, `side r` (exactly in this order),
  outputs `left`, `right`.
* **Poly/mono:** anything fed by a voice source is per voice. Collect voices with
  `voice_sum` before the output; put chorus, reverb and output EQ after it (they
  then run once, not per voice). Mono signals broadcast into voices.
* **Structure:** top level 4–12 boxes that read left to right as a block diagram:
  "oscillators → filter → amp → sum → chorus". Bundle detail in sub-patches
  (`instance`) with names a musician understands ("filter envelope", "drift").
  Name nodes with `label` or the chip key; no `node 17`. Don't hide everything in one
  giant kernel if primitives make the idea visible: for instance build FM from
  `op` nodes that people can rewire, mix with `mul`/`sum`, shape with `tanh`.
* **Knobs:** `ParamSpec` with unit, curve (log for Hz and times), a one-sentence
  `doc` saying what you *hear*, and a lower-case human name ("brightness", "bite").
  8–24 knobs for a synth, 3–10 for an effect. Every position useful. The same
  name anywhere in the patch is the same knob.
* **Faceplate:** `section`s in signal order, each with a fitting `View` and
  `source` (labels joined by `/`), covering every knob. `meta(category, blurb, hue)`.
* **Velocity, key tracking, mod wheel, pressure, bend** (bend is already in
  `voice.note`) should all do something musical.
* **Level:** default and presets about −20…−12 dBFS RMS for a 4-note chord, so that
  switching presets doesn't jump. Peaks below 0 dBFS.
* **CPU** (release build, one M1 core): synth ≤ 5 % for a 4-note chord, 8 % for the
  flagship ones; effects ≤ 1.5 %, big reverbs/spectral ≤ 3 %.
* **Presets:** 8–16 for a synth, 4–8 for an effect. Each must sound clearly
  different and be good enough to end up in a song. Descriptive original names,
  no brand names, no artist names. Tag them.
* **Test:** `check::check(DEVICES, &pool)` in the module's tests (it plays every
  preset and measures level, DC, CPU, faceplate completeness), plus tests for what
  makes this device special (measure pitch, envelope times, sidebands, …).

## Circuit devices

Devices whose sound comes from simulated electronics (`crates/devices/src/circuits`).
Open one, open a circuit node in it, and every resistor can be changed while it
plays. They are honest about levels: turning drive, gain or master changes the
tone, and the loudness stays within a few dB.

| id | what it is | cost |
|---|---|---|
| `cleanamp` | clean guitar amplifier with springs and tremolo | 6–8 % |
| `crunchamp` | two gain stages, from edge of breakup to rock | 9–10.5 % |
| `highgain` | tight boost, gate and saturation for metal | 10.5–11.5 % |
| `bassamp` | bass amplifier with a clean path beside it | 8–10 % |
| `overdrive`, `distortion`, `germanium`, `silicon`, `octavefuzz` | drive pedals, mono, with `blend` | 2–3 %, fuzzes 4.5–6 % |
| `wah`, `fetphaser`, `ringmod` | moving pedals | wah 2–3 %, phaser 7 %, ring modulator 7–11 % |
| `valves`, `transistors` | gentle colour for tracks and buses, stereo | valves 6–8 %, transistors 2–3 % |
| `fetcomp` | fast transistor compressor, both sides linked | 4.5–5.5 % |
| `circuitfilter` | four filter circuits, with follower and LFO; mono unless `stereo` is on | 7–8 %, about 14 % with `stereo` on |
| `laddermono` | mono synth with a transistor ladder | 5–10 % |
| `breadboard` | drum kit made of circuits | about 11 % in a busy beat |

Percent of one M1 performance core at 48 kHz while playing, defaults to dearest
preset (`bench_cpu` in the tests; the quickest of five runs, because on a busy
machine a single run reads up to twice as much). A circuit that hears nothing for a
second goes to rest and costs nothing until the next note.

**Levels.** Full scale counts as one volt, a hot guitar pickup. The amplifiers
expect a dry guitar peaking around −6…0 dBFS; set `input` so that hard strokes get
there. A quiet part doesn't just come out quieter, it comes out cleaner. `gain` is
the preamp, `master` the output valves: gain for sustain and bite, master for
thickness. Set the place in the mix with `output` or the channel fader.

**Feeding them.** Guitars: `strum` with its preset "ready for the amp" (dry, mono,
straight from the pickup). The mod wheel lays the palm on the strings: about 0.7
for a chug, 0 to let the chord ring; "chug" is the same as a fixed preset. Bass:
`upright` (or `contrabass` for a real double bass, which needs no amplifier), or
`subline` and `laddermono` for a synth bass. Never feed an amplifier
from a preset with room, chorus or width: it adds both sides up and distorts the
reverb along with the note. Space belongs behind the amplifier.

**Which one for which part**

* Heavy rhythm: `highgain` "chug" or "left and right". Play root and fifth, or
  root, fifth and octave; full triads turn to gravel at this gain. For low tunings
  use "drop tuning", for hard stops "sharp stops". If palm mutes flap, raise
  `tight`; if they sound thin, lower it.
* Rock rhythm: `crunchamp` "rolling chords" or "stadium steps"; triads are fine.
* Lead: `highgain` "endless lead" or `crunchamp` "violin tone", with an echo behind.
* Verses, arpeggios: `cleanamp` "glass picking" or "two in the morning".
* Bass under loud guitars: `bassamp` "under the wall": the lows stay clean and
  even, the growl sits on top. For more growl raise `blend`, for more floor `hold`.
* Pedals go in front of an amplifier: `overdrive` "tight for riffs" into
  `crunchamp` makes a second high-gain sound.

**Double-tracking.** The width of heavy guitars comes from two performances, not
from an effect. Make two tracks with the same riff and different small timing and
velocity changes, pan them hard left and right, and give them different settings:
"left and right" on one side, "chug" or another `speaker` on the other. Use less
gain than for a single guitar, two takes add up. Copying one track and panning the
copy gives mono.

**In the mix.** Cut guitars below 80–100 Hz and leave that to bass and kick. The
cabinets already fall off steeply above 5 kHz; for more edge turn `mic` or
`presence` up before reaching for an EQ.

**Drums.** `breadboard` keys: 36 kick, 38 snare, 39 clap, 41/45/48 toms, 42 and 44
closed hat, 46 open hat, 56 cowbell. It is an electronic kit; for rock and metal take
an acoustic one such as `kit.metal` or `kit.room` and put `fetcomp` "parallel crush"
behind it.

**CPU.** Two high-gain guitars, a bass amplifier and a synth already fill a third of
a core. An amplifier costs as much as several synths. Give one to the parts that
need it, and put a single `valves` on a bus instead of one on every track.
