# An instrument inside other music programs

`crates/plugin` takes the instruments of innards to other programs as a plugin: as
a VST3, the kind that Windows programs use and many on a Mac. It is one library, and
each instrument in it has an entry of its own on the list of the other program. All
devices that play from keys alone are there by themselves, see `offers` in `vst3.rs`:
nothing has to be done for a new one, except `keep` in `tests/promise.rs`. Each has a
window with the front panel, drawn by innards itself, and behind it the wiring.
There is also a trial with prism as an Audio Unit, the kind that macOS brings. It
has no window yet, so nobody gets it.

## How people get it

innards brings it along. *Plugin* in the settings puts it where other programs look
for one, says if it is from another version than innards itself, and removes it.

| | where innards has it | where it goes |
|---|---|---|
| Mac | `innards.app/Contents/PlugIns/innards.vst3` | `~/Library/Audio/Plug-Ins/VST3` |
| Windows | behind the end of `innards.exe`, as a zip file | `C:\Program Files\Common Files\VST3` |

* On Windows that folder belongs to an administrator, so innards starts itself once
  more, as `innards plugin install`, and Windows asks the user for permission. That
  copy takes no other words, so nobody can have it write anything else. There is a
  folder for one user alone, too, but not all programs look into it.
* The new one is complete before the old one goes, and if anything fails the old one
  stays. A music program that has it open goes on with the old one until it is started
  again. On Windows the old one then stays behind as `innards.old`, until the next time.
* `Contents/Resources/version.txt` in it is what innards compares.
* For those who only want the plugin there is a zip file with the folder in it.
* The code for all of this is `crates/app/src/plugin.rs`.

## Building it

    cargo mac              # the app, with the plugin in it
    cargo mac plugin       # only the plugin: a folder and a zip file in out/plugin/
    cargo web windows      # on Windows: innards.exe with the plugin in it
    cargo web plugin       # on Windows: only the plugin

GitHub does the latter two for the branch `windows` and has Steinberg's `validator`
check the result: see `.github/workflows/windows.yml`.

`cargo mac plugin` also builds the Audio Unit, `out/plugin/innards-test.component`.
Copy it into `~/Library/Audio/Plug-Ins/Components` and have Apple's checker look at it:

    auval -v aumu tst1 Inrd
    auval -oop -v aumu tst1 Inrd     # in a process of its own

A plugin that was only just copied may take macOS some seconds to notice.

## What must stay as it is

Songs in other programs rely on it, so `tests/promise.rs` holds on to it with files
from the versions that are out there.

* **The ids** in `vst3.rs`. That of prism was drawn by lot; all others are made from
  what the device is called in innards (`"kit.eight"`), so that must stay as well.
* **The names of the knobs**: their numbers are made from them. And what the way from
  0 to 1 is on each.
* **What a song keeps** has to be read for ever.
* **The wiring of the instruments.** Songs that didn't change it don't have it in them,
  only the version they are from. If one ever changes, `Desk::restore` has to bring
  back the old wiring for songs from before.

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
* All knobs are saved, also those at their default, so that a later innards with
  other defaults leaves old songs as they were.
* The Audio Unit has the code of a trial, `tst1`. The real one needs another.

## Under Wine

There a window inside of another one can stay empty: with the driver of a real
graphics card nothing arrives in it, and nobody is told. So under Wine the picture is
drawn in memory, and `paint` in `shell/canvas.rs` puts it into the window. The same
happens on Windows if no graphics card can draw to the window, also to that of innards
itself, or if the variable `INNARDS_PAINT` is set.

## What is missing

* Words for the voices, which sing vowels without them.
* A window for the Audio Unit. It plays a wiring that was saved, but there is no
  way to change it.
* The tempo of the song in the pictures: they run at 120.
* Effects, and those voices that need another track to listen to.
* A try in Sonar and Reason. So far REAPER 7.86 has played the VST3. On a Mac:
  the window, a changed wiring, a spare knob that is automated, and all of that
  saved and opened again. On Linux with
  Wine: the window and its wiring, with an NVIDIA card, too; notes, pedal, automation,
  presets.
