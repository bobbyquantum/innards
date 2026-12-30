# innards: architecture

A music studio where every device opens. The song contains tracks, a track
contains devices, a device is a patch, a patch contains patches, and at the
bottom are primitive operations, native kernels and **electrical circuits you
can rewire component by component**. Nothing is sealed.

## Crates (dependency order)

| crate | what it is | depends on |
|---|---|---|
| `innards-host` | files, clocks and work beside the interface: those of `std`, or a browser's | – |
| `innards-circuit` | netlists + real-time circuit solver (MNA/K-method, Newton) | – |
| `innards-dsp` | the `Kernel` trait, native kernels, samples, FFT, analysis | circuit |
| `innards-engine` | patch graph → flat block program; voices; state migration | dsp |
| `innards-devices` | stock synths, samplers, effects and presets, built as patches | engine |
| `innards-song` | project model, sequencer, mixer, threaded engine, offline render, file format | engine |
| `innards-content` | generated factory samples + demo songs | devices, song |
| `innards-ui` | renderer (wgpu), theme, immediate-mode widgets, headless driver | – |
| `innards` (`crates/app`) | the studio application and CLI | all |
| `innards-web`, `innards-pack` | the application on a web page, and `cargo web` and `cargo mac`, which build it ([WEB.md](WEB.md)) and the Mac app ([RELEASE.md](RELEASE.md)) | all |
| `innards-plugin` | a trial: one instrument as a plugin for other music programs ([PLUGIN.md](PLUGIN.md)) | song, devices, engine |

`cargo build` and `cargo test` leave the last three out.

## Ground rules

* **Real-time safety.** Code reached from the audio callback never allocates,
  frees, locks, does I/O or panics. Allocate in constructors. Memory goes back
  to the host thread through a graveyard queue. A device that panics all the
  same is left out, and the person is told, until its patch changes.
* **Numbers.** Audio is `f32`, nominal ±1. Internals may use `f64`. Every
  kernel must survive silence, NaN/inf input, extreme parameters and any sample
  rate from 22.05k to 192k: output stays finite. Flush denormals.
* **Blocks.** Programs run in chunks of at most `BLOCK` (64) frames. A kernel is
  called with any `1..=BLOCK` frames; inside a feedback loop it is called with 1.
* **Speed.** Most signals stand still: knobs, held notes, envelopes at rest.
  Registers know it, arithmetic on them is done once per block, and a kernel
  can offer a short way for resting inputs (`process_steady`). Kernels of one
  kind that don't depend on each other run together and may share SIMD
  registers (`batch`). Every short way gives the same sound as the long one;
  `crates/dsp/tests/fast_paths.rs` checks it for all kernels and
  `crates/content/tests/shortcuts.rs` for all devices. Effects that nobody has
  turned up sleep, and so does every device after five silent seconds (or as
  long as its slowest echo takes), until a sound, a note, a knob or the start of
  the song wakes it. To see what costs what:
  `cargo run --release -p innards-content --example profile -- SONG [from_bar
  to_bar] [--devices | --steps [NAME] | --kernels]`.
* **Determinism.** Same project, same render, bit for bit. Seed all noise.
* **Stable identity.** State is keyed by path of node ids, so editing a patch
  while it plays keeps phases, envelopes and delay lines alive.
* **Dogfooding.** Stock devices are patches made from primitives + kernels, with
  meaningful sub-patches ("voice", "filter env", …). A user who opens one must
  be able to follow and rewire it.
* **Everything tested by measurement.** We can't listen, so tests assert
  frequency, level, aliasing, THD, decay time, stability.
* No downloaded assets. All samples are synthesised by our code. All demo
  music is original.

## Being in time

Some devices look ahead (limiters, singers, everything that works on spectra),
so what they give comes late. Everything else waits for them, but it doesn't
keep sound back: a track that waits *does* later what the transport does.
`innards_song::course` remembers the last seconds of the transport, and every
track reads it so many samples late: its notes, clips, automation, tempo, loops
and stops. Hence

* a rewiring has no sound to lose, since none is on its way,
* notes from a keyboard and the microphone are heard at once, whatever the mix
  waits for, while the arrangement stays in time,
* automation is read where the sound is, also just after a loop has started over.

Tracks wait in whole blocks and as long as they can, so that side chains hear
what sounds at the same time; the few samples that remain are made up for in
`joints::Delay`, one for each cable between tracks. The metronome waits for the
whole mix, and recorded notes and takes are laid where the player heard them.

Audio clips that are cut in the middle, by a stop, a jump, a loop or an edit,
fade out over some milliseconds (`joints::Mend`).

## Domains

Mono and poly regions are inferred. Voice sources (`voice.note`, …) make a
region poly; mono broadcasts into poly; poly → mono needs an explicit
`voice.sum`. Device outputs are mono-domain (left, right). Voice allocation,
glide and unison live outside the graph.

## Devices

A device is a `Patch` with a `Meta` (category, blurb, hue, faceplate sections).

* Instruments: no inputs, outputs `left`, `right`, use voice sources.
* Effects: inputs `left`, `right` (optionally `side l`, `side r`), outputs
  `left`, `right`.

Parameters are `Prim::Param` nodes anywhere in the patch. Same name = same knob.
