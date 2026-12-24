# Files, and the promise that they keep opening

What somebody saves with innards today opens in every later innards and sounds
the same. This page says how that is kept, and what to do when a format has to
change.

## The files

| ending | what | main text | code |
|---|---|---|---|
| `.innards` | a song with everything in it | `project.ron` | `innards_song::file` |
| `.organ` | one instrument or effect, with its sounds | `pack.ron` | `innards_song::pack` |
| `.transplant` | several of them, and sounds | `pack.ron` | `innards_song::pack` |
| `.device` | the wiring of one device, without sounds | itself | `innards_engine::file` |

The first three are zip files: one readable text (RON) and `samples/*.wav` in
32-bit float. Anybody can look into them and take their sounds out without
innards. No file holds program code, only wiring, settings and sounds.

The text of a song or pack begins with

* `version`: how this text is laid out,
* `made_with`: the innards that wrote it, only for people and for the note that
  a newer innards saved a song,
* `wiring`: how the devices in it are laid out (the version of `.device`).

## What may change without a new version

* A new field with a default. Older innards pass over it and lose it when they
  save; that is why the app says so when a newer innards saved a song.
* A new kernel, scale, factory sound or stock device.
* A new input or output **at the end** of a kernel's list, and a new knob whose
  default sounds like it did before.
* The sound of a stock device: songs carry the wiring they were made with.

## What may never change

* Names: of kernels, scales, factory sounds, enum variants. Rename what people
  see, not what is written.
* The place of an input or output of a kernel. Cables are saved by number.
* What a factory sound's name stands for. Better make a new one.
* What a kernel does with the settings it was saved with. A better algorithm
  is a new kernel or a new choice in `Config`, with the old one as the default.

`crates/content/tests/old.rs` watches over all of this. It opens what version
0.2 wrote (`tests/old/0.2`: every demo song, every stock device, one device
with every part there is), compares names and places, and measures loudness and
spectrum at three places of every song.

## Changing a format all the same

1. Write a step: a `fn(&mut Tree)` that turns the text of one version into the
   next one. `innards_engine::tree` has what is needed: look things up, rename,
   remove and walk, without the types that the old text no longer fits.
2. Put it at the end of `STEPS` in `song/src/file.rs`, `song/src/pack.rs` or
   `engine/src/file.rs`. The version is counted from that list, and old files
   go through all the steps they lack. Never change or remove a step.
3. Keep what the version *before* your change writes, from a checkout without it:
   `cargo run --release -p innards-content --example keep crates/content/tests/old/VERSION`.
   It refuses to overwrite. Those folders are never made again: they stand for
   files on other people's disks.
4. Add the folder to `tests/old.rs`.

Files that are too new are refused with a sentence that says so.

## Files from strangers

Songs and packs come from the internet. Reading one must never crash, hang,
fill the memory or write anywhere else than where it was told to:

* a text that claims to unfold into more than 256 MB is refused,
* wiring nested deeper than 64 levels, or of more than 200,000 parts, is refused,
* names from a zip file are never used as places to write to (the page unpacks
  songs, and only below their own folder),
* texts of a pack are cut to a sensible length and lose control characters.

## Packs

A pack has a card: name, maker, words, colour, and what others may do with it.
**"I'm an organ donor."** gives it to everybody under
[CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/). "Free, if they
name me and share alike" is
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), which open
hardware often uses; the card then also says what it is based on. Otherwise the
maker says it in their own words. A donation covers what the maker made. The
stock wiring and factory sounds of innards that may be part of it come under
the licence of innards.

innards remembers whose something is. What comes out of a pack that isn't a
donation has that in its wiring (`Meta::from`: the work, its maker, and what has
to be said with it), wherever it goes: also when a piece of it is copied or kept
as a part. For sounds the song has a list, `whose`: the names of the sounds that
came from others, each with the same three things about it. Versions made by
editing a sound are in it, too. It is only written if there is something in it, and
files without it are as good as before. An instrument that somebody saves with its
sounds has their origins on its card (`credits`). For songs from before there was
such a list, sounds are also recognised by what is in them, as long as the pack
they came from is in the library. A pack with such things in it names them all on its card (`credits`). If all of
them are shared alike, so is the pack; if anybody wants to be asked, it can still
be made, but not given away in either of the two ways. This is a reminder between
friends, not a lock: parts copied from one circuit to another on the bench
don't carry it.

Circuits modelled on real hardware belong into packs and not into innards itself:
there they can keep the licence of their design.

Packs in the library (`packs/`) are only a shelf. A song has copies of all it
uses, so removing a pack harms no song.
