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
* `midi.rs` — what keyboards and controllers say, whoever brings it: `audio.rs`
  on a computer, `audio_web.rs` on a page. Notes, pedal and wheels go straight to
  the engine; knobs wait in the `Hub`, without locks, until the desk's next frame.
* `desk/links.rs` — controllers that move knobs (`parts/links.rs` is what one sees of
  it). The links are in the song (`innards_song::links`): those of a device's
  knobs in the device, so that they are copied, moved and removed with it. When
  one is made, the messages of a second tell what the hardware is: a knob with
  128 or 16384 places, one without ends (three ways of counting), or a button. Values go through
  `moves.rs` like those of a hand and are let go after 0.8 seconds of silence;
  that is also the end of the undo step. A control that is linked loses its
  other meaning, even wheel (1) and pedal (64). If the controller isn't there,
  any other one stands in for it, except with those two, which are for playing.
* `desk/midi_file.rs` — MIDI files in and out; the format is `innards_song::smf`.
  `gm.rs` has the device for each of the 128 standard instruments and drum kits,
  and the number for each device. A file joins an open song at the playhead (or
  where it was dropped) as one undo step and leaves its tempo alone; the notes
  then follow the song's bars.
* `updates.rs` — whether there is a newer version, when somebody presses the button.
* `take.rs` — from recorded events or sound to clips: latency, loops, count-in.
  Notes know their tick, but a microphone hears everything in one go, and its
  sound is laid along the song as that was heard. So its take ends (and is kept)
  when the playhead, the tempo played so far, or a loop that has gone round
  changes, or when the output becomes another one. If the song only slips,
  because the computer was too busy, the take is two clips that meet there. Only
  notes played on the take's own track are in it, not those one hears while
  editing (`Desk::strike`), and the hands stay on that track meanwhile.
* `desk/luggage.rs` — the sounds that whatever was copied needs, for pasting it
  into another song, under another name if that is taken there, and whose they
  are.
* `tape.rs` — the way of the microphone's sound: the audio callback fills a
  queue, a thread empties it into memory and the recovery folder, and keeps the
  outline that the arrangement draws meanwhile. All of a take is in memory, and
  the drift between the clocks of two devices isn't corrected: see the limits
  in `README.md`.
* `saving.rs` — songs are saved on a thread, one after the other, each as it was
  when that was asked for. Quitting and opening wait for it. Before the project
  file is replaced it has to be the one that was read or written last;
  otherwise, or if the folder is gone, nothing is written and the shell asks.
* `audio.rs` — speakers, microphone, MIDI inputs; `audio_web.rs` is the same for a page,
  where a recording may have to wait for its microphone (`Desk::follow_coming`).
  `delay.rs` puts into words how late that is. A thread looks for
  keyboards that come and go, and lets go of the keys of those that went.
* `desk/ears.rs` — hearing yourself. `audio::Ears` opens the microphone a second
  time, with short buffers, and fills the queue of `innards_song::ear`. The
  audio side takes frames out at the microphone's own pace, corrects the drift
  between the clocks, and adds them to the track before its devices. No track
  keeps sound back to line up with the others (see ARCHITECTURE.md), so it is
  heard at once, through buses too.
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

* `news.rs` — reads `CHANGES.md`, which is part of the program, and remembers in
  `version.txt` of the user's library which version was here last. After an
  update the start page has a line about it, until it is put away. Who has never
  used innards doesn't get one. `innards shot home x.png --news` shows it.
* `mishap.rs` — an app that the Finder starts has no terminal. A panic, and an
  error at the start, go into `~/Library/Logs/innards.log`, and if the window
  can't open at all, an alert names that file.

**Files from outside** come in one way, whether they are dropped on the window,
double-clicked in the Finder, dropped on the icon in the Dock or named on the
command line: `Views::files_dropped`, then `handover::come_in`. A new kind of
file is added there, and in `OWN` or `TAKEN` of `crates/pack/src/mac.rs` so that
the Finder knows it. The Finder's message reaches `ui/src/shell/opened.rs`, for
which winit has no event.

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
  device in its hue, patch as dots and lines). Click to surface. On Home it
  stays as long as a song is open, with the song and its pins as ways back.
* **Pins** (bottom of the rail, `shell/pins.rs`): places kept at hand: the
  mixer, a track's devices, a clip, any wiring or circuit, a sound. The small
  pin at the corner of the tile one is at pins it, and so do the menus of
  tracks, clips, devices and tiles. A click goes straight there, with the
  places it is in on the way up. Drag to sort; alt+1 to alt+9 are the first
  nine. They are saved with the song (`innards_song::pins`) and are edits like
  any other. A pin whose place was deleted isn't shown, as undo may bring it
  back; opening a song lets go of it. What doesn't fit is in a menu, and phones
  have them all in theirs.
* **Dive**: the target view grows out of the rectangle that was double-clicked;
  surfacing reverses it.
* **Browser drawer** (right, toggled by ⌘B): devices, presets, samples, demos;
  search on top; everything can be dragged to where it makes sense.

## Fingers

The whole program works by touch, in a browser on a tablet or phone. What
fingers do becomes what a mouse and a trackpad would have done before any view
sees it (`crates/ui/src/ui/touch.rs`), so there is one rule everywhere:

* A tap is a click, two are a double-click.
* **One finger scrolls, whatever it starts on.** Only controls (knobs, faders,
  keys: `Sense::DRAG_NOW`) and handles (`Sense::GRIP`) follow it at once.
* **Things are picked up by holding still** for 0.38 s: a ring closes around the
  finger. Then dragging moves the thing, or on empty ground chooses with a
  frame. Letting go without moving is a right-click.
* Two fingers scroll and zoom at once; one above the other they zoom the height
  of tracks and notes. A tap with two is undo, with three redo.
* What is chosen shows its handles: the ends of clips, notes and blocks, fades,
  curve points, sockets. A finger beside a small thing means that thing.
* The strip at the edge (`shell/strip.rs`) has what takes a key elsewhere. It
  runs the commands of the current view by their shortcuts, so a view gets its
  "Duplicate" by declaring ⌘D. "Copy" and "Several" stand in for ⌥ and ⇧ while
  they are on. "Keys" shows a keyboard that takes every finger.

For a view this means: declare senses rightly, ask `ui.reach(px)` for how near
counts as on it, `ui.row_height(px)` for rows, `ui.is_touch()` where something
otherwise only shows under the pointer (a finger that is lifted points at
nothing: `ui.pointer()` is `None`). `Sense::NUDGE` is for controls that scroll
to change: fingers scroll what is behind them. `Sense::SIDEWAYS` and `UPRIGHT`
let the other direction through. Texts are written for a mouse; tooltips and
toasts turn "Double-click" into "Double-tap" by themselves, others do with
`ui.hands(text)`.

`shell/small.rs` is the frame on phones, for windows below 640 by 480: one thing
at a time (song, devices, clip, mixer, home) with a bar at the bottom, or at the
side when the phone lies. Its top bar keeps play, record, the clock, the name and
undo; the rest of the transport is in the menu. The arrangement has narrow heads
there; a tap brings out the controls of a track. Anything larger has the full frame.

`innards shot … --touch --size 412x915` shows it, with `--do tap:NAME`,
`taps:NAME` (twice), `hold:NAME`, `finger:A>B` (a swipe), `pull:A>B` (hold, then
drag); tests are in `shell/fingers.rs`.

## Views

* **home** — first impression. The name, a live, slowly moving x-ray of a real
  patch as backdrop, demo songs as large "films" (each a mini-arrangement in its
  hues with style and blurb), recent projects, "New song".
* **arrange** — track heads (name, mute/solo/arm, fader, meter), clips showing
  their real contents (notes, waveforms), automation lanes under tracks, ruler
  with markers, tempo and loop range, playhead with afterglow. Everything you
  expect: move, copy (⌥-drag), resize, loop-extend, split, join, duplicate, mute,
  rename, transpose, rubber band, snap, zoom to pointer, follow.
  The flag "END" in the ruler says where an export stops (`Project::ends_at`).
  Until somebody drags it, it stands faintly after the last clip, and the export
  goes on until nothing is heard any more. Then it stops there to the sample; what
  still sounds fades out before, over half the time since the last clip, but no
  more than four seconds.
  Clips of notes cover what they are put on. The ends of two sounds that overlap
  go over into each other (`ops::lay`), as long as the overlap is; sounds that
  someone laid on top of each other before leave each other alone.
  A recording begins at a second of its file (`AudioClip::start`), never at a
  beat (`offset` is for loops and notes; `Clip::pin` turns one into the other):
  so a new tempo doesn't move what one hears. What was shown to its end still is
  afterwards (`ops::keep_ends`, after every edit). `desk::torture` watches both.
  The curve button on each head shows how many controls of the track are
  automated and opens their lanes (also `a`); hidden, they shimmer through the
  clips. The curve button above the heads does that for all tracks (`⇧a`). The
  chevron of a lane folds it to a strip, with ⌥ all lanes of the track; a track
  with more than four opens with those that move the most. "⋯" and a right-click
  have the rest, also removing.
  Tracks picked with ⇧ or ⌘ become a group with ⌘G (`arrange/groups.rs`): a title
  above them that folds them to one strip, in which the clips and hits of all are
  still to be seen; `⇧g` folds all groups. Tracks are dragged into groups and out
  of them, or put there with the menus. A group is only for the eye and for muting,
  soloing and choosing faders together: what one hears goes through buses as
  before. `Project::tidy_groups`, after every edit, keeps the tracks of a group next
  to each other. Folding is a look, and no step to undo.
  Where a curve moves it is a block with a header, which is used like a clip:
  drag, ⌥-drag, ⌘D, ⌘C/⌘V (also onto another lane), arrows, ⌫, ⌘-click or `s` to
  cut, `j` to join. Its right end stretches it, with ⌥ it repeats. Below the
  header one edits points as ever.
  Stretching a clip works on what it plays and two seconds around that, not on
  the whole recording. Time that is put in is empty, and curves stand still in
  it; where time is taken out, a curve goes on from what it had come to.
  Clips that are moved, copied or pasted take the automation under them along,
  unless the link beside the magnet is off. On another track that is volume, pan,
  sends to the same bus and what a keyboard bends; knobs of devices stay.
* **roll** — piano roll / drum grid / lyrics / velocity and per-clip tools
  (quantise, humanise, swing, legato, scale lock, chords stamp, strum, invert,
  reverse, stretch). Notes ignite when played. With nothing picked, commands are
  for the notes one can hear, and only what needs the room makes a clip longer.
  The line of words has one place for each chord (`innards_song::score::chords`,
  as the voices see it). Typing changes the notes whose words are different, and
  moves later ones only if there are more or fewer syllables (`notes/words.rs`).
  Under a note stand the sounds that are sung, or “?” if the singer can't read it.
  The strip under the notes shows velocity or any fader or knob of the track:
  what is automated already is one click away, "Automate a knob" lists the rest.
  It is the lane of the arrangement, over the time of the clip.
* **mixer** — channel strips with inserts, sends, pan, width, fader, meters with
  peak hold, goniometer/spectrum of the selected or master channel.
  With many channels in the dock the strips get slim; the selected one unfolds.
  Groups of tracks have a card before their channels, which folds them away. A
  click on it chooses them all, so that their faders move together.
  Here and everywhere, faders and knobs stand where their curves have them right
  now (`lanes::shown`), and a hand goes on from there. Let go of, they follow
  their curves again, and a message offers “Keep my setting”, which switches the
  curves off (`desk/moves.rs`).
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
* **show** — the visualiser (⇧⌘F, the eye in the top bar, "⋯" on a phone,
  `innards demo ID --show`): the whole window is a stage. `score.rs` works out
  once per change of the song what there will be to see: lanes, lines of lyrics,
  who sings them, who has the tune. Everything after that depends only on the
  playhead, so jumping about needs no memory. `stage.rs` is the floor: a ring
  per track in its hue, voices inside, drums outside; notes come from the back
  along both sides, sound at the side, and go out towards the front; the beam
  there is the track's level, left and right, with its real waveform in it;
  behind the floor stands the spectrum of the mix. `cast.rs` shows every voice
  as a head in space (`parts/bust.rs`) whose mouth follows its chip; whoever has
  the words stands in the middle and turns to another angle with every line. From
  the side the cut through the mouth (`parts/head.rs`) shines through.
  While nobody sings, `insides.rs` opens up what plays instead: the camera
  (`tour.rs`) flies from the device into its wiring and on into what is in there,
  with the real signals in the cables; the others play in small pictures at the
  sides. `machine.rs` lays all of it out on a thread of its own, since a big
  instrument takes longer than a frame.
  `cargo run --release -p innards --example heads OUT.png` draws heads from all
  sides. `words.rs` sets the lyrics. When nobody sings, the
  instrument with the tune is there with its live wiring. The controls go away
  after a while without the pointer; a tap brings them or sends them away. It
  leaves by itself when a command goes elsewhere.
* **packs** — `packs.rs` is the shelf in the user's library and takes things out
  of packs (a `Graft`: devices with their sounds); `shell/donor.rs` has the two
  dialogs: making one, and the card of one that arrived or is kept. Whoever has
  a pack file pushes it to `Desk::arrived`; whoever wants to make one sets
  `Desk::giving`. The effects that an instrument brought go again when another
  takes its place (`Desk::brought_by`, until the song is closed). The browser
  lists them in a section of their own. Devices that the user saves with sounds
  of their own are `.organ` files, too. The format and who owns what: `docs/FORMAT.md`.
* **palette** — ⌘K: every command, device, preset, song, track by name.

## Checking

`innards shot <place> <file.png> [--demo ID] [--size WxH] [--at BAR]` renders any
place headlessly with audio running so that signals are alive. Look at the
pictures. `--do "cc:21>40,41,42"` turns a knob on a controller that isn't there.
Drive interactions with `innards_ui::Headless` in tests.

`innards film SONG OUT.mp4 [--from S --seconds S]` films the visualiser: every
picture takes as long as it needs, and shows what is heard at its moment. So
nothing on the stage may go by the real time, only by `ui.time()` and `ui.dt()`.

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
  With "letter keys play notes" on, letters never arrive, except `r`, which
  records while no note is held.
* Esc first lets go of what a view holds (`wants_escape`), then goes up a level.
* Nothing may allocate or compute per frame what it can cache (waveform peaks,
  layouts). Target: under 4 ms of CPU per frame for a song with 24 tracks.
* `crate::fixture::song()` is a song without stock content for tests;
  `innards shot` uses it unless told `--demo`.
