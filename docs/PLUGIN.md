# An instrument inside other music programs

A trial. `crates/plugin` takes one instrument of innards, prism, to other
programs as a plugin. So far that is an Audio Unit, the kind that macOS brings.
It has no window: the other program shows the knobs its own way.

    cargo mac plugin

builds `out/plugin/innards-test.component`. Copy it into
`~/Library/Audio/Plug-Ins/Components` and have Apple's checker look at it:

    auval -v aumu tst1 Inrd
    auval -oop -v aumu tst1 Inrd     # in a process of its own

A plugin that was only just copied may take macOS some seconds to notice.

## How it is made

| | |
|---|---|
| `player.rs` | The instrument: knobs, notes, presets, and what a song keeps of it. Knows nothing about plugins, so any other kind can use it. |
| `au.rs` | The same as an Audio Unit. The shapes and numbers come from Apple's headers. |
| `tests/host.rs` | Opens and plays it with the calls that other programs use. |

* The thread that makes sound never waits and never asks for memory. If somebody
  resets the plugin at that very moment, one buffer is silent.
* A knob is known by a number made from its name. Renaming a knob in innards
  breaks its automation in other programs' songs.
* All knobs are saved, also those at their default, so that a later innards with
  other defaults leaves old songs as they were.
* The trial has its own code, `tst1`. The real one needs another.

## What is missing

* A window, and with it the wiring.
* Knobs that can be chosen, for patches that somebody has rewired.
* Other instruments, samples and effects.
* VST3, which Windows needs. innards has never been built for Windows.
