# The studio application

`crates/app` is a library (`innards`) plus a small binary. Read `docs/DESIGN.md`
for the look, `crates/ui/README.md` for the toolkit, `crates/app/src/desk.rs`
for state.

The same application runs in a browser ([WEB.md](WEB.md)), so nothing in it uses
`std::fs`, `std::thread`, `Instant` or `SystemTime` directly: they come from
`innards_host`. On a page everything happens on one thread, sound included. What
isn't urgent goes through `innards_host::work`, in pieces of some milliseconds.

## Structure

* `desk.rs` — `Desk`: project, undo, engine, selection, depth, transport,
  recording, files. No drawing. All edits go through `desk.edit` / `desk.drag` /
  `desk.turn` / `desk.rewire`, never around them.
* `shell.rs` — the frame: top bar, depth rail, stage, dock, browser drawer,
  toasts, the dive transition, global commands.
* `views/*.rs` — one module per view. A view is a struct holding only view state
  (scroll, zoom, hover, drag in progress), `Default`, with
  `pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect)`.
* `recovery.rs` — a copy of unsaved work every 15 seconds, in `recovery/` of the
  user's library, one locked folder per running program. Gone after saving or
  quitting; what a crash leaves behind is offered at the next start. A sound
  being recorded is written beside it as it comes.
* `desk/moves.rs` — hands on knobs. A control that is moved with `desk.drag` or
  `desk.turn` is held until `desk.seal()`: so long its lane is kept from the
  engine, and the hand is heard. During a recording what the hand does is
  written into the lane, thinned out, in place of what was there; all moves and
  notes of a recording are one undo step. More than three knobs of a device at
  once is a preset and not a hand. Mod wheel, pitch bend and pressure of a
  keyboard are written the same way.
* `take.rs` — from recorded events or sound to clips: latency, loops, count-in.
* `tape.rs` — the way of the microphone's sound: the audio callback fills a
  queue, a thread empties it into memory and the recovery folder, and keeps the
  outline that the arrangement draws meanwhile. All of a take is in memory, and
  the drift between the clocks of two devices isn't corrected: see the limits
  in `README.md`.
* `saving.rs` — songs are saved on a thread, one after the other, each as it was
  when that was asked for. Quitting and opening wait for it. Before the project
  file is replaced it has to be the one that was read or written last;
  otherwise, or if the folder is gone, nothing is written and the shell asks.
* `audio.rs` — speakers, microphone, MIDI keyboards. A thread looks for
  keyboards that come and go, and lets go of the keys of those that went.
* `desk/ears.rs` — hearing yourself. `audio::Ears` opens the microphone a second
  time, with short buffers, and fills the queue of `innards_song::ear`. The
  audio side takes frames out at the microphone's own pace, corrects the drift
  between the clocks, and adds them to the track before its devices. The track
  isn't delayed to line up with the others while somebody is heard through it.
  It isn't part of the song: no undo step, not saved.
* `parts/lanes/` — automation, for every view that shows it: drawing (`mod.rs`),
  gestures (`edit.rs`), the list to choose a control from (`picker.rs`), and
  what a fader or knob shows of its lane (`knob.rs`). `desk.show_lane` brings a
  lane into view in the arrangement.
  `blocks.rs` finds the movement in a curve and cuts out, puts in, stretches and
  repeats pieces of it. Blocks aren't stored: a bar of stillness divides them,
  and `Lane::cuts` where there is none. A piece lies on `[from, to)`; the curve
  around it stays as it is, and what is taken away leaves the value from before.
  If a block leads to another level, the stillness after it is at that level
  (not for what only goes along with clips).
* `desk.look` — changes how tracks are shown (lanes open or folded). It is saved
  with the song, but is no undo step and leaves no unsaved dot.
* `parts/*.rs` — pieces that several views share: faceplate, section
  views (envelope, filter, scope…), waveform cache, note thumbnails, meters.
  `nodeface/layouts.rs` finds places for patches without any on a thread of its
  own, but only in the real window: tests and pictures wait for them.
  `bounce.rs` turns a track or clips into audio in the background, in pieces, with what they
  listen to, as one undo step. `zones.rs` knows which sound a sampler plays
  where; pads, pictures of samples and the zone view all put sounds in through
  it. `pick.rs` is the list behind "Replace sound…".

A view never opens another one directly; it calls `desk.dive(Place::…)`,
`desk.surface()` or sets `desk.dock`.

## Frame

```
┌ top bar 44: ◖window buttons◗ song name · ⟲⟳ │ ▶ ● ⟲ metronome, count-in │ 05.3.2 · 118.00 · 4/4 · F♯ minor │ spectrum/meter · cpu │ browser ⌘K ┐
│d│                                                                                             │ b │
│e│                      stage: the current Place                                               │ r │
│p│                                                                                             │ o │
│t├─────────────────────────────────────────────────────────────────────────────────────────────┤ w │
│h│  dock (Song only, resizable, can be closed): devices | clip | mixer                         │ s │
└─┴─────────────────────────────────────────────────────────────────────────────────────────────┴ e ┘
```

* **Depth rail** (left, 52 px): one tile per level from Home down to here; each
  tile is a tiny live drawing of that level (arrangement as coloured strips,
  device in its hue, patch as dots and lines). Click to surface.
* **Dive**: the target view grows out of the rectangle that was double-clicked;
  surfacing reverses it.
* **Browser drawer** (right, toggled by ⌘B): devices, presets, samples, demos;
  search on top; everything can be dragged to where it makes sense.

## Views

* **home** — first impression. The name, a live, slowly moving x-ray of a real
  patch as backdrop, demo songs as large "films" (each a mini-arrangement in its
  hues with style and blurb), recent projects, "New song".
* **arrange** — track heads (name, mute/solo/arm, fader, meter), clips showing
  their real contents (notes, waveforms), automation lanes under tracks, ruler
  with markers, tempo and loop range, playhead with afterglow. Everything you
  expect: move, copy (⌥-drag), resize, loop-extend, split, join, duplicate, mute,
  rename, transpose, rubber band, snap, zoom to pointer, follow.
  Clips of notes cover what they are put on. The ends of two sounds that overlap
  go over into each other (`ops::lay`), as long as the overlap is; sounds that
  someone laid on top of each other before leave each other alone.
  The curve button on each head shows how many controls of the track are
  automated and opens their lanes (also `a`); hidden, they shimmer through the
  clips. The curve button above the heads does that for all tracks (`⇧a`). The
  chevron of a lane folds it to a strip, with ⌥ all lanes of the track; a track
  with more than four opens with those that move the most. "⋯" and a right-click
  have the rest, also removing.
  Where a curve moves it is a block with a header, which is used like a clip:
  drag, ⌥-drag, ⌘D, ⌘C/⌘V (also onto another lane), arrows, ⌫, ⌘-click or `s` to
  cut, `j` to join. Its right end stretches it, with ⌥ it repeats. Below the
  header one edits points as ever.
  Clips that are moved, copied or pasted take the automation under them along,
  unless the link beside the magnet is off. On another track that is volume, pan,
  sends to the same bus and what a keyboard bends; knobs of devices stay.
* **roll** — piano roll / drum grid / lyrics / velocity and per-clip tools
  (quantise, humanise, swing, legato, scale lock, chords stamp, strum, invert,
  reverse, stretch). Notes ignite when played.
  The strip under the notes shows velocity or any fader or knob of the track:
  what is automated already is one click away, "Automate a knob" lists the rest.
  It is the lane of the arrangement, over the time of the clip.
* **mixer** — channel strips with inserts, sends, pan, width, fader, meters with
  peak hold, goniometer/spectrum of the selected or master channel.
  With many channels in the dock the strips get slim; the selected one unfolds.
* **rack** (dock "devices" and Place::Track) — faceplates in a row, each a
  translucent plate over its living wiring. Presets, bypass, reorder by drag,
  side chain picker, dive.
  A device that is held down for being far too loud says so here and in its
  mixer channel, with the way to mend it (`patch/problems.rs`).
* **patch** — the wiring: boxes and live cables. Add from a palette, wire by
  dragging, insert on cable, group into sub-patch / dissolve, rename, inspect a port
  (scope), expose a knob on the faceplate, fold. Broken wiring explains itself.
  A cable brings what it needs (`patch/connect.rs`): keys become a frequency, an
  envelope into a frequency goes through a sweep, a second sound gets a mixer,
  voices are added up; ⌥ on the drop gives the plain cable. The small open
  patches for that are in `devices/src/blocks.rs`. Everyday words for parts are
  in `patch/words.rs`; `patch/craft.rs` builds whole devices by hand and counts
  the actions.
  `patch/front.rs` is the list "Front" in the inspector while nothing is
  selected: the sections of the faceplate, their names, order, pictures and knobs.
  `patch/inside.rs` moves parts across the line where the voices are added up:
  "Move into the voice" (on an effect in the rack and in the wiring of the synth)
  gives every key its own copy, opened by that key's own envelope; "Take out of
  the voice" makes all keys share one. Settings become the resting place of the
  knobs, automation comes along, both are one undo step, and what can't be moved
  says why.
* **bench** — the circuit: schematic with live voltages and currents, component
  values by scroll/typing, add/rotate/delete/rewire parts, probe with a scope,
  "burnt" warnings, stock variations.
* **zones** — which sound a sampler plays on which key and how hard it is struck:
  zones over a keyboard, moved and resized by hand, with everything about the
  chosen one below. Opened from the plate of the device or its box in the wiring.
* **sample** — waveform editor: trim, normalise, fade, reverse, slice at onsets,
  loop points, root key, stretch/pitch, "make instrument", "slice to pads".
  "Sing this with a voice" and "Make notes from this" (also in the menu of audio
  clips) work in the background: `sung.rs`, `Desk::hear`.
* **palette** — ⌘K: every command, device, preset, song, track by name.

## Checking

`innards shot <place> <file.png> [--demo ID] [--size WxH] [--at BAR]` renders any
place headlessly with audio running so that signals are alive. Look at the
pictures. Drive interactions with `innards_ui::Headless` in tests.

## Rules for views

* Everything needed is on `Desk`: `desk.p` (project), `desk.now()` (smooth
  playhead in ticks), `desk.level(track)` (levels of this frame: never call
  `studio.meter` yourself, reading resets it), `desk.studio.device(id)` (probes,
  watches, compile info of a running device), `desk.studio.error(id)`.
* Dive with `parts::dive(ui, desk, Place::…, rect)`, where `rect` is what was
  double-clicked: the new view grows out of it.
* Undo: one gesture is one step. While a control reports `changed()` use
  `desk.drag(name, key, …)` / `desk.turn(…)`; on `edit.ended` call
  `desk.seal()`. Single actions use `desk.edit(name, …)`. Names are shown as
  "Undo: name".
* What a view shows can vanish at any time through undo: look things up by id
  every frame and draw nothing when they are gone.
* During a dive a view is drawn inert together with another one, and the same
  view type may be drawn twice (patch in patch). Keep per-place state keyed by
  place, not in single fields.
* Commands are declared with `ui.command(Command::new(…).category(…).shortcut(…))`
  only while they apply; they then show up in the ⌘K palette by themselves.
  Taken everywhere: space, enter, r, l, k, f, ⌘ with n o s e z k b j t , . 1 2 3 ↑.
  With "letter keys play notes" on, letters never arrive.
* Esc first lets go of what a view holds (`wants_escape`), then goes up a level.
* Nothing may allocate or compute per frame what it can cache (waveform peaks,
  layouts). Target: under 4 ms of CPU per frame for a song with 24 tracks.
* `crate::fixture::song()` is a song without stock content for tests;
  `innards shot` uses it unless told `--demo`.
