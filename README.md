# innards

A modular synthesis engine where every device is an open patch, all the way
down to sample-level primitives — and an editor that lets you open any device
and rewire its insides while it plays.

```bash
cargo run --release                    # the editor (opens/creates patch.ron here)
cargo run --release -- my-synth.ron    # …or a specific patch
cargo run --release -- snapshot out.png --open voice/carrier   # render the UI headlessly
cargo run --release -- play            # no UI; first MIDI input, else a demo arpeggio
cargo run --release -- play --rewire   # hot-swap between two voice wirings every 4.8 s
cargo run --release -- render out.wav --seconds 20 [--rewire]
cargo run --release -- dump            # device hierarchy + compiled program
cargo test
```

## Editor

![The voice device opened in the editor](docs/editor.png)

* **Double-click a device** to open it; **esc** or the breadcrumbs go back up.
  Every stock device opens, down to `add` / `mul` / `z⁻¹`.
* **Edits affect only the instance you opened.** Devices share one definition
  until you change one, then that instance gets its own copy (copy-on-write
  on `Arc<Patch>`), so tweaking the carrier's oscillator leaves the LFO alone.
* Every edit recompiles (well under a millisecond) and hot-swaps into the
  running audio, keeping oscillator phases and envelope levels. A broken patch
  (e.g. a feedback loop without `z⁻¹`) shows the error and keeps playing the
  last good version.
* Cable colours show what the compiler worked out: **blue** mono, **orange**
  poly, **grey** folded to a constant, **dark** not reaching the output.
* Drag from an output to patch; grab a cable's input end to move or unplug
  it. Right-click or tab adds nodes; ⌫ deletes; ⌘Z / ⇧⌘Z undo/redo; ⌘S saves;
  ⌥-scroll on a number changes it; 0 fits the view.
* Play with keys A–K (Z/X octave), the on-screen keys, a MIDI keyboard, or
  space for the demo arpeggio. Knobs on the right are every `param` in the
  patch.

The UI is a custom renderer on wgpu (`crates/app/src/gfx`): one instanced
pipeline drawing SDF rounded rects, anti-aliased line segments and glyphs from
a fontdue atlas. No widget toolkit.

## Patch files

RON, one entry per distinct device definition, instances refer to them by
name (`crates/engine/src/file.rs`). Node positions are stored when you move
something; unplaced nodes are laid out automatically by signal flow.

## Pipeline

```
Patch (hierarchical, editable, saved)        graph.rs, builder.rs
  → flatten: sub-patches dissolve into wires  flatten.rs
  → liveness, mono/poly inference, toposort   compile.rs
  → Program: flat register machine            program.rs
  → hot-swapped into Engine on audio thread   engine.rs
```

* **Everything is primitives.** Oscillators, envelopes and filters in
  `library.rs` are patches of `add`/`mul`/`wrap`/`sin2pi`/`z⁻¹`. Nothing
  native: if a stock device isn't efficient this way, the primitives aren't
  good enough yet.
* **Feedback** only through `z⁻¹` (one-sample delay). A loop with no delay is a
  compile error naming the nodes involved.
* **Stable identity.** Every stateful node is keyed by its path
  (`/voice/carrier/phasor/phase`). On recompile, state for every key that still
  exists carries over, so editing a patch doesn't reset oscillators or
  envelopes. New nodes start at zero.
* **Audio thread is clean.** Programs arrive via a lock-free queue and leave via
  another, so the audio thread never allocates, frees or locks. Knobs are
  atomics in a `ParamBank` with slots that stay put across recompiles.

## Mono / poly rules

1. **The voice sources make a region poly.** `voice.note / gate / velocity /
   trigger` are per-voice, and anything downstream of one is poly. This is
   inferred, never declared.
2. **Mono → poly is implicit.** A mono signal (LFO, knob) wired into a poly
   region is broadcast to every voice for free (stride-0 operand).
3. **Poly → mono must be explicit** (`voice.sum`). Outputs must be mono; the
   compiler refuses otherwise and tells you where.
4. **Voice allocation is outside the graph**, at the instrument boundary
   (`voices.rs`). Patches only see per-voice lanes.
5. **Rack cables between devices are mono.** Poly lives inside instruments;
   inserts and effects run after the sum. A future "poly cable" type for
   MPE-style routing is an opt-in extension.

Poly values are `voices` contiguous registers, so each instruction is a loop
over lanes: the shape a SIMD or JIT backend wants.

## Next steps

* Control-rate hoisting (work that only depends on knobs runs per block).
* Cranelift JIT backend behind the same `Program` interface.
* Crossfade on structural swaps; per-param smoothing.
* Editor: rename nodes, edit device inputs/outputs, box-select, copy/paste,
  "save device as…" to a user library, front-panel layouts per device.
* Rack view (front/back panels) on top of the same patch model.
* CLAP/VST3 export via nih-plug.
