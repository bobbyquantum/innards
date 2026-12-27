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

A sound that can't be read, since the disk was away or the file is damaged, is
silent and stays mentioned in the text (`Project::missing`). Saving looks for it
once more, and otherwise copies its file as it is. If even that can't be done
the old song isn't replaced.

The text of a song or pack begins with

* `version`: how this text is laid out,
* `made_with`: the innards that wrote it, only for people and for the note that
  a newer innards saved a song,
* `wiring`: how the devices in it are laid out (the version of `.device`).

## What saving never destroys

* A song in one file is replaced as a whole. Sounds in it that couldn't be read go
  into the new file as they are, damaged or not: they may be rescued, or were only
  out of reach. If one can't be taken along, the file isn't replaced.
* Only a folder or a file called `.innards` is a song's own place. A song that came
  in another zip file has none until it is saved: there may be more in that file.
* Such a zip file has the text and `samples/` in it, or one whole `.innards`,
  `.organ` or `.transplant`: some places, GitHub's comments among them, take zip
  files and nothing else. A song renamed to `.zip` opens as well.
* What is written is on the disk before it takes the place of the old file, as far
  as the disk can tell. Some, such as servers, can't: there it has at least been
  handed over without an error.

## What may change without a new version

* A new field with a default. Older innards pass over it and lose it when they
  save; that is why the app says so when a newer innards saved a song.
* A new kernel, scale, factory sound or stock device.
* A new input or output **at the end** of a kernel's list, and a new knob whose
  default sounds like it did before.
* The sound of a stock device: songs carry the wiring they were made with.

## What may never change

* Names: of fields, kernels, scales, factory sounds, enum variants. Rename what
  people see, not what is written. A field by another name would be read as its
  default, without a word.
* The place of an input or output of a kernel. Cables are saved by number.
* What a factory sound's name stands for. Better make a new one.
* What a kernel does with the settings it was saved with. A better algorithm
  is a new kernel or a new choice in `Config`, with the old one as the default.

`crates/content/tests/old.rs` watches over all of this. It opens what version
0.2 wrote (`tests/old/0.2`: every demo song, every stock device, one device
with every part there is), compares names and places, and measures loudness and
spectrum at three places of every song. Version 0.9.0 kept a song and two packs in
which every field has a value that isn't its default, and they are compared value
by value.

## What needs a new version

* Anything that an older innards would read wrongly or not at all.
* **A new variant of an enum** that is written to files (`View`, `Unit`, `Prim`,
  `Target`, `Sends`, a part of a circuit …), with a step that does nothing. Older
  versions then say that the file is newer, and not that it is damaged. From 0.9.0
  on they also say so if `made_with` is newer than they are, but that is only the
  safety net.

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
   files on other people's disks. The tests find them by themselves.

If a version only writes something *more*, such as a new field, add it to a new song
or pack beside those in `content/src/promise.rs`, and keep that from the released
commit: with `small` behind the folder, `keep` leaves out the demo songs.

Files that are too new are refused with a sentence that says so.

## Files from strangers

Songs and packs come from the internet. Reading one must never crash, hang,
fill the memory or write anywhere else than where it was told to:

* a text that claims to unfold into more than 256 MB is refused,
* no more sound is read than 1 GB (256 MB on a page) and four times the size of the
  file, however often it names one: a pack with more is refused, and in a song the
  rest counts as missing,
* a pack with more than 20,000 sounds is refused, and what it calls `factory/…` is
  left out: only innards itself makes those,
* wiring nested deeper than 64 levels, or of more than 200,000 parts, is refused,
* names from a zip file are never used as places to write to (the page unpacks
  songs, and only below their own folder),
* texts of a pack that are shown are cut to a sensible length and lose control
  characters. Names of sounds stay as they are, since the wiring goes by them.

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
they came from is in the library.

A pack with such things in it names them all on its card (`credits`). If all of
them are shared alike, so is the pack; if anybody wants to be asked, it can still
be made, but not given away in either of the two ways. This is a reminder between
friends, not a lock: parts copied from one circuit to another on the bench
don't carry it.

Circuits modelled on real hardware belong into packs and not into innards itself:
there they can keep the licence of their design.

Packs in the library (`packs/`) are only a shelf. A song has copies of all it
uses, so removing a pack harms no song.
