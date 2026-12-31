# An instrument inside other music programs

A trial. `crates/plugin` takes one instrument of innards, prism, to other
programs as a plugin: as an Audio Unit, the kind that macOS brings, and as a
VST3, the kind that Windows programs use and many on a Mac.
The VST3 has a window with the front panel, drawn by innards itself. The Audio
Unit has none yet: there the other program shows the knobs its own way.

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

## How it is made

| | |
|---|---|
| `player.rs` | The instrument: knobs, notes, presets, and what a song keeps of it. Knows nothing about plugins, so any other kind can use it. |
| `au.rs` | The same as an Audio Unit. The shapes and numbers come from Apple's headers. |
| `vst3.rs` | The same as a VST3. The shapes and numbers come from the crate `vst3`, which is made from Steinberg's headers. |
| `face.rs` | The front panel: a song with nothing but the instrument in it, shown by the same code as in innards. It follows the knobs of the plugin, and tells what somebody does to it. |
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

* A window for the Audio Unit, and the wiring in all of them.
* Knobs that can be chosen, for patches that somebody has rewired.
* Other instruments, samples and effects.
* A try in Sonar and Reason. So far REAPER 7.86 has played the VST3, on Linux with
  Wine: notes, pedal, automation, presets, and a project saved and opened again.
