# An instrument inside other music programs

A trial. `crates/plugin` takes one instrument of innards, prism, to other
programs as a plugin: as an Audio Unit, the kind that macOS brings, and as a
VST3, the kind that Windows programs use and many on a Mac.
The VST3 has a window with the front panel, drawn by innards itself, and behind
it the wiring. The Audio Unit has none yet: there the other program shows the
knobs its own way.

    cargo mac plugin

builds `out/plugin/innards-test.vst3`, which belongs into
`~/Library/Audio/Plug-Ins/VST3`, and `out/plugin/innards-test.component`. Copy
the latter into `~/Library/Audio/Plug-Ins/Components` and have Apple's checker
look at it:

    auval -v aumu tst1 Inrd
    auval -oop -v aumu tst1 Inrd     # in a process of its own

A plugin that was only just copied may take macOS some seconds to notice.

On Windows

    cargo web plugin

builds `out/plugin/innards-test.vst3`, a folder that belongs into
`C:\Program Files\Common Files\VST3`. GitHub does that for the branch `windows`
and has Steinberg's `validator` check it: see `.github/workflows/windows.yml`.

## The inside

A double-click on the panel, or the arrow at its top right, opens the wiring in
the same views as in innards, with the sound of the moment in its cables. Esc or
*Front panel* leads back. The window takes any size.

* **Rewire while it plays.** The new wiring goes on where the old one was, as in
  innards: `Desk::rewire` compiles it and the thread with the sound swaps it in.
  What can't be compiled isn't heard; the last one that could goes on.
* **Undo** in the wiring is innards' own and ends with the window. Turns of a
  knob that come from the other program are no steps in it. *As it came* puts
  the original wiring back.
* **Spare knobs.** A program learns the knobs of a plugin once, so a knob that
  somebody adds inside can't be a new one. There are 16 spare knobs instead: a
  new knob gets the next one by itself, which then has its name, as in “wobble
  (spare 1)”. The menu at the top right shows them all, and gives and takes them.
* **What a song keeps** is the text with the knobs, as before, and after it the
  wiring, if it isn't the original one: a small `.innards` song with only this
  instrument in it and the sounds it plays. So it is checked like any song from
  somebody else. If it can't be read, the original plays, the window says so, and
  what was saved stays as it is until somebody changes the wiring.
* **Keys.** On the panel all keys are for the other program. In the wiring those
  that do something there are ours, and all others, such as space, still go to
  the other program.
* *Listen here* is over when the window closes.

## How it is made

| | |
|---|---|
| `player.rs` | The instrument: knobs, notes, presets, and what a song keeps of it. Knows nothing about plugins, so any other kind can use it. |
| `au.rs` | The same as an Audio Unit. The shapes and numbers come from Apple's headers. |
| `vst3.rs` | The same as a VST3. The shapes and numbers come from the crate `vst3`, which is made from Steinberg's headers. |
| `face.rs` | The front panel and the wiring: a song with nothing but the instrument in it, shown by the same code as in innards. It follows the knobs of the plugin, and tells what somebody does to it. |
| `view.rs`, `window/` | A place for it in the window of the other program. Everything there is done by the thread with the windows. |
| `tests/` | Open, play and turn it with the calls that other programs use, on Windows and on a Mac also with a mouse in its window. |

* The thread that makes sound never waits and never asks for memory. If somebody
  resets the plugin at that very moment, one buffer is silent.
* A knob is known by a number made from its name. Renaming a knob in innards
  breaks its automation in other programs' songs.
* All knobs are saved, also those at their default, so that a later innards with
  other defaults leaves old songs as they were.
* The trial has its own code, `tst1`. The real one needs another.

## What is missing

* A window for the Audio Unit. It plays a wiring that was saved, but there is no
  way to change it.
* The tempo of the song in the pictures: they run at 120.
* Other instruments, and effects.
* A try in Sonar and Reason. So far REAPER 7.86 has played the VST3. On a Mac:
  the window, a changed wiring, a spare knob that is automated, and all of that
  saved and opened again. On Linux with Wine: notes, pedal, automation, presets.
