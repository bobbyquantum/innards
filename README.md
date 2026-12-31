# innards

Music studio with guts. You can open it all the way down.

[![Somewhere Magic, played by the innards visualiser](https://img.youtube.com/vi/o30yrTLavuo/maxresdefault.jpg)](https://www.youtube.com/watch?v=o30yrTLavuo)

*Somewhere Magic*, a song made in innards. Click the picture to
[watch it on YouTube](https://www.youtube.com/watch?v=o30yrTLavuo).

![The start screen](docs/pictures/home.jpg)

A song is made of tracks, a track of devices, a device of wired parts, and a
part of more wired parts, until you reach a single multiplication or a single
transistor. Every level is a place you can go, look at while it plays, and
change. Double-click anything to go in, `esc` or **Back** to come out.

Something is wrong, or missing? [Report an issue](https://github.com/BobbyQuantum/innards/issues/new);
the settings in innards have a button for it that fills in your version.

## Getting it

**In a browser**: [innards.quantum.observer](https://innards.quantum.observer).
Nothing to install, and after the first visit it also starts without a network.
What it can't do there is in [docs/WEB.md](docs/WEB.md#what-is-different-from-the-mac).

**On a Mac** with Apple silicon (M1 or later) and macOS 11 or later. On an Intel
Mac, use the page in a browser.

1. Download `innards-0.9.5.dmg` from the
   [latest release](https://github.com/BobbyQuantum/innards/releases/latest), open it and drag innards into Applications.
2. Open innards. If the image wasn't signed with a paid Apple account, macOS says
   that it can't check it, and only offers to throw it away. Press *Done*.
3. Go to *System Settings → Privacy & Security*, scroll down to where innards is
   named, and press *Open Anyway*. That is needed once for each version. The image
   has these steps in it, too.

After that a double-click on a song or a transplant opens it, and so does dropping
it on the icon in the Dock. If innards ever fails to start, `Library/Logs/innards.log` says why.

**On Windows** 10 or later, on a processor from about 2013 or later (one with AVX2).

1. Download `innards.exe` from the
   [latest release](https://github.com/BobbyQuantum/innards/releases/latest) and put
   it where you like. There is nothing to install.
2. Open it. It isn't signed with a paid certificate, so Windows may say that it
   protected your PC. Press *More info*, then *Run anyway*.
3. If you like, press *Open here* in the settings. Then a double-click on a song or
   a transplant opens it.

If it ever fails to start, `%APPDATA%\innards\innards.log` says why.

**In other music programs**: *Plugin* in the settings of innards puts its
instruments where programs that take VST3 look for them: “innards prism”, “innards
grand” and 59 more, with their wiring inside as here. The voices sing vowels there, as
notes in other programs have no words. Whoever wants only that finds a zip
file with the latest release: put the folder in it into
`C:\Program Files\Common Files\VST3`, or into `~/Library/Audio/Plug-Ins/VST3` on a Mac.

*Check for updates* in the settings asks GitHub whether there is a newer version, and
leads to it. innards never asks by itself.

**From the source**, with [Rust](https://rustup.rs):

```bash
cargo run --release      # innards itself
cargo mac                # the app and its disk image, into out/mac/
cargo web serve          # the page, at a local address
cargo web windows        # on Windows: innards.exe, into out/windows/
```

The first build takes a few minutes. Written in Rust for macOS on Apple
silicon and for Windows; Linux only runs the Windows version, with Wine. How a version
goes out into the world is in [docs/RELEASE.md](docs/RELEASE.md).

## Start here

1. Open a demo from the start screen and press `space`.
2. Double-click a track's device, then **the wiring** of that device, then a box
   in the wiring. Sound runs through the cables as you listen.
3. Pull a cable off and put it somewhere else. The sound changes at once, only
   in this one device of this one song, and `⌘Z` brings it back.

| | |
|---|---|
| ![The wiring of a bass](docs/pictures/wiring.jpg) | ![A filter as a circuit](docs/pictures/circuit.jpg) |
| The inside of a drum and bass sound | An acid line's filter, transistor by transistor |

## Make your own

* **From nothing**: `⌘K`, "New empty instrument". Drop a cable and what it needs
  comes along: a mixer for a second sound, a sweep for an envelope. `P` over an
  input puts a knob on the front. Save it under a name and it is yours.
* **An effect inside the voice**: in the menu of an effect that follows a synth,
  "Move into the voice". Now every key has its own, opened by its own envelope.
* **Loops may run away**: a sound far louder than music is held down, and the
  device says why and offers a remedy.

## The demo songs

Every one is an ordinary project: open it, take it apart, keep the pieces. All
sounds come from this program, including the samples and the singers.

| Song | Style | Open this |
|---|---|---|
| Every Light Turns Green | synthwave | the lead: a hidden bell plays its filter |
| Shoes in Hand | disco funk | the clavi: every key has its own wah pedal |
| Someone Left the Light On | electronic pop | the machine's voice: somebody else lives in there |
| Umbrella on the Radiator | lo-fi hip hop | the chopped record |
| Nobody Winds the Tide Clock | ambient | the Short Hand: one held key, and it writes a melody |
| Ceiling Rain | acid techno | Line, then its filter: a hand-modified diode ladder |
| What the Ice Kept | film score | the score: five notes return in many disguises |
| The Tide Took the Drummer | dub | the automation: the mixing desk is the instrument |
| Understorey | jungle | Undertow: a bass with a river in it |
| The Last Train Can Wait | anthem drum & bass | Rails: every joint in the track shakes the bass twice |
| The Centipede Works Nights | dark neurofunk | Centipede: six notches take the same step one after another |
| Something Under the Stairs | dubstep | Sleeper, then its breathing: the wobble is somebody asleep |
| Moths at the Transformer | slow electronics | Filament, its filter, then the ladder: a synth soldered out of transistors |
| Miles of Humming Wire | desert rock | Guitar left, then its preamp: starve the valves |
| Four Pixels of Moon | chiptune | Pulse two: a counter and three little tables |
| The Other Nickel | americana | Flat-top, then its soundbox: turn the wood up and down |
| Goat on the Church Roof | porch picking | any player: one string model in five different boxes |
| Missed the Last Bus | ska | Last bus: a diesel engine with a throttle and an air brake |
| Look, No Instruments | a cappella | a singer: pull the tongue around while it plays |

## What is in it

![A song in the studio](docs/pictures/song.jpg)

* **Arranging**: note, audio and bus tracks, clips, loops, markers, tempo
  changes, recording with a count-in, 500 steps of undo.
* **Automation** of any fader or knob: drawn under the track or under the notes,
  or recorded by turning the knob while the song runs.
* **Your own knobs**: right-click any knob, fader or send, "Move it with a
  controller…", and turn something on your MIDI controller.
* **MIDI files**: drop one on the window and it is a song with instruments that
  fit; "Export MIDI file…" writes one for other programs.
* **Notes**: piano roll, drum grid, step input, scales and chords, humanise,
  swing, bends and slides per note, and lyrics written on the notes.
* **126 devices** (listed by `innards devices`): synths, electric pianos,
  modelled strings, winds, brass and mallets, samplers, drum kits, singers, and
  effects from equaliser to spectral freeze. Each one is a patch you can open.
* **Voices**: singers and a choir that sing the words on their notes. They plan
  a line before they sing it, `love!` belts a word and `(love)` whispers it
  ([Singing](docs/SINGING.md)). Pitch
  correction from invisible to full robot, harmonies, vocoder, talkbox. A
  recording can be turned into notes and words for a singer, and `puppet` lets
  another singer follow your voice as you sing.
* **A visualiser**: the song as a stage. Every track is a ring of light in its
  colour, singers are heads that sing to the audience, and the words light up
  as they are sung.
* **Circuits**: amplifiers, pedals, filters and drums simulated from schematics.
  Swap a capacitor or a transistor while the song plays and probe any wire.
* **Samples**: record, trim, slice, stretch, loop, or turn into an instrument.
* **Mixing**: inserts in any order, sends, buses, side chains, loudness metering,
  export of the mix or of every track.

| | |
|---|---|
| ![Devices of a track](docs/pictures/rack.jpg) | ![The mixer](docs/pictures/mixer.jpg) |
| The front of a device, with its wiring behind glass | The mixer |

![The visualiser: a song on stage](docs/pictures/show.jpg)

## Keys

| | | | |
|---|---|---|---|
| play / stop | `space` | command palette | `⌘K` |
| record | `r` | browser | `⌘B` |
| to the start | `enter` | devices, clip, mixer | `⌘1` `⌘2` `⌘3` |
| loop | `l` | up one level | `esc` |
| metronome | `k` | play with the letter keys | `⇧⌘K` |
| undo / redo | `⌘Z` / `⇧⌘Z` | visualiser | `⇧⌘F` |
| hear yourself through a track | `⇧H` | all keys | `?` |

`⌘K` finds every command, device, sound and song by name. On Windows it is `Ctrl`
instead of `⌘`.

## Where things are kept

A song is one file in `Music/innards` with everything in it: the notes, the wiring
of every device and your own sounds. It is a zip file with one readable text file
plus WAV files, so it can be looked into without innards, too.
Your own devices and unsaved work live in `Library/Application Support/innards`, on
Windows in `%APPDATA%\innards`.
Unsaved work is copied every 15 seconds and offered again after a crash.

A song you save today opens in every later version and sounds the same. How that
is kept: [docs/FORMAT.md](docs/FORMAT.md).

What each version brought is in [CHANGES.md](CHANGES.md), and in the program under
“What's new”.

## Transplants

Instruments, effects and sounds can be given to others. *Share it as a file…* in
the menu of a device makes an `.organ`: one instrument with its effects and
sounds. *Make a pack…* (`⌘K`) puts several into a `.transplant`.

Each has a card with a name, a maker and what others may do with it. Tick **"I'm
an organ donor."** to give it to everybody for good
([CC0](https://creativecommons.org/publicdomain/zero/1.0/)), or say in your own
words what you would like. In between is "share alike"
([CC BY-SA](https://creativecommons.org/licenses/by-sa/4.0/)): free for everybody who
names you and passes it on in the same way. Drop somebody else's on the window to see their card;
what you keep is in the browser under *Packs*. A song has copies of all it uses,
so it never needs the pack again.

## Your own voice, live

*Hear me*, before the devices of an audio track, puts the microphone through
them while you sing: tuning, an amp, or `puppet`, which makes another singer do
what you do. Wear headphones. If the speakers feed the microphone and it howls,
innards switches it off. Recording keeps your voice as it was, and the devices
stay changeable. The red button beside play records: your voice on an audio
track, the notes you play on an instrument. In a browser you hear yourself
without the devices, since they would take too long there; the settings have the
choice.

In a browser a card tells how late you hear yourself and whether your computer keeps
up. Let innards *Measure* your microphone once, there or in the settings. Browsers
don't tell how late it is, and takes land beside the beat without that.

## MIDI

Keyboards work as soon as they are plugged in, with pedal, mod wheel, pitch bend
and pressure. A knob that is linked with a controller doesn't jump: it waits until
the hardware comes past it, and a small arrow says which way to turn. What you
turn while recording becomes automation. Links are saved with the song and do no
harm while the controller is away. Motor faders, pitch bend as a fader and NRPN
aren't understood.

A MIDI file has notes, tempo, volume, pan, wheels and words, but no sounds. Coming
in, its 128 standard instruments become the nearest devices here. Going out, a
song loses its sounds, audio clips and the automation of devices.

## Limits

* A recording is held in memory: an hour at 48 kHz takes 0.7 GB in mono and
  1.4 GB in stereo. It ends by itself after three hours, when no WAV file could
  hold more. In a browser that is ten minutes.
* A microphone and an output that are different devices have clocks of their
  own, which drift apart by some milliseconds per minute at worst. A long take
  is lined up at its start and not corrected after that. One device for both,
  or an aggregate device made in Audio MIDI Setup, avoids it.

## Without the window

```bash
./target/release/innards render synthwave out.wav --report
./target/release/innards midi synthwave out.mid
./target/release/innards devices prism
./target/release/innards shot song out.png --demo funk --at 30
./target/release/innards film mouths out.mp4
```

`film` makes a video of the visualiser with the song's sound, and needs
[ffmpeg](https://ffmpeg.org) for it.

`innards help` explains the rest.

## Making your own devices

In the app: start from nothing as above, or open a device's wiring, change it,
and save it under a new name. In code: [docs/DEVICES.md](docs/DEVICES.md).

## How it is built

| Crate | |
|---|---|
| `circuit` | solves electrical circuits sample by sample |
| `dsp` | the primitive parts: oscillators, filters, voices, spectra |
| `engine` | compiles a wired patch into one flat program and runs it on several cores; edits swap in without a click |
| `devices` | the stock devices, all written as patches |
| `song` | projects, tempo, scheduling, mixing, files |
| `content` | samples and demo songs, all made by code |
| `ui` | the interface toolkit, drawn on the GPU |
| `app` | the studio itself |
| `plugin` | the instruments for other music programs |

Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) first, then
[docs/DESIGN.md](docs/DESIGN.md) for how it should look and feel.
`cargo test` runs all checks; `docs/WORKING.md` has the house rules.

## Licence

[MIT](LICENSE). What comes from published science is in
[docs/CREDITS.md](docs/CREDITS.md).
