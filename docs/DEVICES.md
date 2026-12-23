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
