# innards in a browser

The same program, compiled to WebAssembly, on a page that asks nothing of
anybody: no server behind it, no external requests, no analytics. The user's
songs stay in their browser.

## Building and opening it

```
cargo web                      # builds dist/
cargo web serve                # builds it and serves it at http://localhost:8123
cargo web serve only [port]    # serves what was built before
```

Needed: the Rust target `wasm32-unknown-unknown`, and the component `rust-src`
for the version with [several threads](#several-threads). Everything else comes through
cargo; the `wasm-bindgen` tool is a library inside `crates/pack`. The page is
compiled in `target/web`, or in `INNARDS_WASM_TARGET`.

`dist/` is a static folder. Any server will do that sends `.wasm` as
`application/wasm`, packs what it sends (gzip or brotli) and sends the headers in
`dist/_headers`; browsers want https unless it is this computer.

Every build lies in a folder of its own inside `dist/`, named after its contents;
only `index.html` and a few files beside it keep their names. While a new version
goes online, a network of servers hands out both for a minute. A visitor then gets
the whole of one of them, or a message, but never a mixture.

`?silent` in the address does everything but give sound to the speakers. All
automatic checks use it. `?slow=2` takes twice the time for everything, sound,
pictures and work, by waiting: like a phone, whose cores are about half as fast
as those of an Apple M1. `?alone` does without threads.

## What it needs

AudioWorklet, IndexedDB, WebAssembly with SIMD, and WebGPU or WebGL2 to draw
with. Others get a sentence that says so. `?webgl` does without WebGPU.

WebGL2 has no storage buffers, so the lists of shapes, clips and values come
from textures there. That is the only difference: `shapes.wgsl` asks for them
through three functions, which are in `from_buffers.wgsl` and
`from_textures.wgsl`, and a test compares the two pictures. Whoever changes
`Inst` or `ClipGpu` changes both.

**LibreWolf** and others that hide what tells computers apart need some care:

- WebGPU is off, and WebGL has to be allowed for each site. The browser asks,
  with a small sign in the address bar, as soon as a page wants to have it. So
  the page does ask, says what to do, and goes on when it may.
- Whoever reads the pixels of a canvas gets noise. The page finds that out
  (`Services.is_sealed`), and the letters then go to the graphics as pictures
  that nobody has read.
- Pictures can't be larger than 2048 pixels a side. In a large window they are
  coarser than the screen.
- Clocks go in steps of 17 ms, and `devicePixelContentBoxSize` doesn't know the
  ratio of the screen.

## How it is made

| | |
|---|---|
| `crates/host` | what a computer gives a program and a browser doesn't: files, clocks, threads. On a computer these are those of `std`. |
| `crates/web` | the module: passes on what happens on the page |
| `crates/web/page` | the page: the loop, events, sound, storage |
| `crates/pack` | `cargo web` |

Beside that, single files have a second version for the web, named `…_web.rs`:
the typeface, the clipboard, the audio output, the file panels.

**One thread can do everything**, and does where the browser has no others to
offer (see [Several threads](#several-threads)). `page/main.js` shares out its
time: first sound, then pictures, then the work that would have threads on a
computer (`innards_host::work`). That work waits in a queue, and between two frames the
page does some of it, less when there is little sound ready. A piece of work
can't be interrupted. Whatever takes longer than some ten milliseconds has to
come in pieces (`work::repeat`), or everything stops.

**Sound** is made about 100 ms ahead in pieces of 512 frames (`page/maker.js`)
and handed to `page/sound.js` on the audio thread. That counts what comes late
(`innards.sound.maker.late`). Whenever something did, the page works further
ahead, 300 ms at most. So a key is heard about a tenth of a second after it was
pressed: enough for editing, not for playing in time.

A song that needs more than half of the time gets a head start: 1.5 seconds,
while it plays by itself. Short heavy passages then have no gaps. When somebody
plays along, turns a knob, mutes a track or moves the playhead, most of what was
made ahead is thrown away and made anew from there (`AudioSide::revise`), so the
answer still comes within a fifth of a second. Devices can't go back in time:
notes that are held begin again at that moment, as when a loop starts over, and
echoes stay as they are. Playhead, meters and scopes show what is heard and not
what was made last (`crates/song/src/trail.rs`); signals on the cables of a patch
are early by the head start.

If there is too little sound all the same, there is one gap now and then, with
soft edges, rather than a crackle: playing goes on when a tenth of a second is ready.

**Pictures** get what the sound leaves (`page/pace.js`): 60 a second at most
while a song plays, fewer the more time the sound takes, four when it takes all.
Not more than two pixels per point are drawn, and fewer if the graphics need
longer than 14 ms for a picture.

**Weak devices** play at 32 kHz instead of 48. That is a third less work, and
all that is missing is above 16 kHz; in a test that compares all songs at both
rates they differ by 1.3 dB at most in the bands below 10 kHz.
The page times a little arithmetic when it starts (`exercise`), and whatever takes
1.7 times as long as an Apple M1 is weak. A device that seemed strong enough and
wasn't goes over to 32 kHz while it plays, until the tab is closed. The
settings have the last word (“Quality”). Exported files have 48 kHz anyway.

**Factory sounds** are most of the work of opening a song. Up to four helpers
make them (`page/helper.js`): workers with a copy of the module of their own,
which is why they need no shared memory. What a demo needs is found out when
the page is built, together with its picture for the start screen
(`demos.txt`).

**Files.** The program works on a disk in memory (`crates/host/src/disk.rs`).
Once a second and when the page is left, `page/store.js` copies what has changed
to IndexedDB. Sound files over 256 KB are only read from there when somebody
wants them (`fs::want`), and leave the memory again. That goes for `.wav` files
only: packs (`docs/FORMAT.md`) stay in memory as they are, so a shelf full of
large ones costs a phone what it weighs.

What can go wrong there, and what the page does:

* **A change can't be written**, as when there is no room. Then all of it stays to be
  done and is tried again, after two seconds at first and half a minute at most, and
  one line says so. Until it has worked, the browser asks before the page is closed.
  Songs that are deleted go first, so that they make room.
* **There is no room.** Then innards gives up what it has [put
  aside](#without-a-network) of itself, older versions first, and puts nothing aside
  for a week. The program can be fetched again, a song can't.
* **There is no storage**, as in some private windows, or what is in it can't be read
  now. Then nothing is written either, the page says which of the two it is, and
  the dialog for saving offers the song as a download.
* **The browser may clear it.** A page that nobody has kept asks for storage that
  stays, once the first song is saved. Safari removes what a page has stored after
  seven days of use without a visit to it, unless it was added to the Dock or the
  Home Screen. The dialog for saving says what applies.

Downloads are handed over in parts of a few megabytes (`Download` in
`crates/host/src/web.rs`), and copied out of the memory that threads share,
from which browsers make no files.

| on that disk | |
|---|---|
| `/library` | settings, devices, recent songs, recovery: as in the user's library on a Mac |
| `/songs` | songs, as folders: saving again stores only what is new |
| `/in`, `/out` | on their way from and to the user's computer; not stored |

Only one tab runs innards at a time (Web Locks): two would write over each
other's files.

**Text** is drawn by the browser with the fonts that are installed. Apple's
fonts can't be passed on, so other systems show their own.

**Installing.** Chrome and Edge can make a program of the page, with a window
and an icon of its own. When they offer that, the start page shows an
**Install** card; the browser asks the rest. Where it is installed already, and
in Safari and Firefox, which never offer it, there is no card (in Safari:
*Share → Add to Dock* or *Add to Home Screen*).

**Without a network** innards starts as it did the last time, see
[below](#without-a-network).

**Fingers** (`page/touch.js`) are passed on as they are; what they mean is
decided in `crates/ui`, see [APP.md](APP.md#fingers). A screen counts as made for
fingers if its main pointer is coarse. What the page does itself:

* The keyboard on the screen only comes up while the browser still knows that a
  finger asked for it. So after a tap a picture is drawn within the event.
* The keyboard covers the page instead of making it smaller; the picture moves
  up until what is typed can be seen.
* Keyboards on glass send whole words, late, and change them. `words()` types
  them at once and takes back what changes.
* The canvas keeps clear of notches and round corners (`env(safe-area-inset-…)`).
  There is no browser zoom and no pull-to-refresh. Swipes from the edge belong
  to the system.

## The microphone

Nobody is asked before they record or press *Hear me* for the first time. Then
`page/mic.js` asks the browser, and the recording begins by itself once there is a
microphone, if that takes less than half a minute. It stays open for half a minute
after the last use, since some browsers ask every time. All the processing that
browsers have for telephone calls is switched off.

`page/ear.js` runs on the audio thread, in the same context as the player, and sends
pieces of 512 frames to the page with the time of the first one on the clock of the
sound. From there on it is as on a Mac (`tape.rs`, `take.rs`): `fill` knows when each
frame of the song will be heard, on the same clock, however far ahead it was made. Firefox
can't join a microphone to a context with another sample rate, as with the light
quality; then the microphone gets a context of its own, and the two clocks are compared.

**The delay.** A browser says how long its sound takes to the ear, but hardly how long
the microphone takes, and some say neither. The page assumes what `getSettings()`
says, or 20 ms. *Measure* in the settings plays six chirps, listens for them, and finds
the one delay that fits them all (`crates/app/src/chirps.rs`). What is more than the
browser says itself is taken off every take from then on. It is kept for each
microphone by name (`/library/microphones.txt`); other headphones may need another go,
as the browser doesn't tell which ones they are.

**The card.** Nobody can know beforehand how late it all is, so a card tells
(`delay.rs`, `shell/check.rs`): how late whoever sings hears themselves, whether takes are
moved, and how the computer keeps up, by the load of the engine and the gaps of the last
minute. It comes by itself when the microphone is used and nobody has measured yet, and once
more if there is trouble. *Details* in the settings brings it back.

**Hearing yourself.** Through the devices of the track it takes as long as everything
else here, a tenth of a second and more, too long to sing to. So the page passes the
microphone straight to the speakers, plain, unless the settings say “With devices”.
A howl is noticed in both cases.

**Files.** The storage writes whole files, so a take is kept in parts of two seconds
that never change once they are there. After a crash the last two or three seconds are
missing.

To try it without one, replace `navigator.mediaDevices.getUserMedia` before the page
starts, by a stream that carries what the player puts out, some time later. With `?silent`
the last gain before the speakers is 0, and everything before it is as always.

## Without a network

Three seconds after the program runs, the page puts it aside in the browser's
caches (`page/versions.js`): all files of its version, of the two programs only the
one that is used here. The browser has just loaded most of them, and servers with
ETags don't send them twice. From then on a service worker (`page/offline.js`) can hand them
out.

* **The page itself** is always asked of the server first. The one that was put
  aside only comes if there is no answer, a bad one, or none within four seconds.
  A question by Cloudflare whether somebody is human (`cf-mitigated: challenge`) is
  no bad answer: only they can answer it.
  So a new version is found at the next start, whatever lies in the caches.
* **Files of a version** never change, as their folder is named after what is in
  them. They come from the cache if they are there, or else from the server.
* **Never a mixture.** Each version has a cache of its own, `innards-` and its
  name. The cache `innards` says which one starts without a network, and that is
  written last, when all of it is there and every file has the size it should
  have (`files.txt`, which `cargo web` makes). Half a download changes nothing and
  goes on the next time. Files of a server that has moved on fail to load, and
  the page says so, as without all this.
* **Versions that nobody uses** are removed when another one is complete, or
  before, if there is no room for two. If there is none for one either, innards needs
  a network until there is. A page
  that is open holds a lock with the name of its version, so nothing is taken from
  under it.
* **News**: twenty seconds after the start, then once an hour and when somebody
  comes back to the page, it looks whether the server has a later version, by the
  time of its commit. That is put aside at once, and one line says so.

The headers are kept with the page, or there would be no
[threads](#several-threads) without a network.

A mistake in a service worker could keep visitors at an old version for good. That
is why this one does so little, never answers for the page while the server does,
and goes away with all its caches, at a moment when nobody reads from them,

* if the server has no `offline.js` any more: 404, 410, or something that isn't
  a script. It looks at every start;
* if `offline.js` is published with `OFF = true`: browsers look for a new one at
  every start, past their own cache;
* for anybody who opens the page with `?fresh`.

Songs and settings lie elsewhere (IndexedDB) and are never touched by any of this.
Where there are no service workers, as in some private windows, innards needs the
network, as any page does.

**Changing it**: versions that are already out there read the next one's
`index.html` (the script's address, `<meta name="made">`) and its `files.txt`.
Their form has to stay as it is. To try it, serve `dist/`, open the page
twice, stop the server and load the page again. The Browser pane in Claude's app has
no service workers; a headless Chromium does.

## Online

`crates/web/online/cloudflare.config.ts` says where the page lives:
innards.quantum.observer, as plain files without any code on the server.

`dist/licences.txt` holds the notices of all libraries in the page, collected anew
at every build. It has to go along.

    cargo web
    cd crates/web/online && cf deploy ../../../dist

This needs `cf` 1.0 or later and `cf auth login`. Without them the same can
be done over Cloudflare's API (“Direct uploads” in the docs of Workers static
assets), which is how it went online on 23 December 2026. Then the lines of
`dist/_headers`, all of them, go into `assets.config._headers`. `page/_headers` holds the
headers. Paths on the building computer are replaced in the program, and the
build stops if the home folder is named anywhere in `dist/`.

## What is different from the Mac

* “Save” keeps a song in the browser. “Download this one” makes the one file
  that innards on a Mac saves, too. “Open song” takes such a file, also in a
  zip file, and so does dropping it, or a folder with a song, on the page.
* Exported audio is a download, with stems in one zip. Everything is handed over
  as `application/octet-stream`: Android gives files of another type, or of none,
  an ending of its own (“Song.innards.txt”). Files that got one are opened, too.
* The microphone has to be allowed first, comes with a delay that nobody knows, and a
  recording ends after ten minutes: see [The microphone](#the-microphone).
* MIDI keyboards and controllers have to be allowed once: “Use MIDI keyboards” in
  the settings, or the same question when a knob is linked with a controller. The
  browser asks only then, and never for system exclusive messages. After that
  they are found at every start (`page/midi.js`), if the browser says that it
  won't ask again. Chrome, Edge and Firefox have them, Safari doesn't. What they
  play is heard as late as everything else, about a tenth of a second. The
  messages go to the program on the page's own thread, with one thread and with
  several, and take the same way as on a Mac (`crates/app/src/midi.rs`).
* Finding the melody in a recording can't be done in pieces: the picture stops
  meanwhile, and without threads the sound does, too.
* After a mistake of the program the page starts again, with a copy of the work;
  WebAssembly can't get up after a panic. That goes for its other threads, too.
* Some shortcuts belong to the browser and never reach a page in a tab: ⌘N, ⌘T,
  ⌘W, ⌘Q, ⇧⌘T. What they do is also in the palette, ⌘K. Installed as an app (Chrome:
  “Install innards”, Safari: “Add to Dock”) the page has a window of its own, and
  ⌘N and ⌘T work.
* Somebody who clears the browser's data clears their songs. Browsers may also do
  that by themselves when the disk is full; the page asks them not to.

## Numbers

Measured on 23 December 2026 on an Apple M1 with 8 GB that was busy compiling
other things all the time, in Chromium 156, from a local server. On a quiet
computer they are lower. No phone was at hand: `?slow=2` stands for one.

| | |
|---|---|
| program | 19.7 MB for one thread, 21.4 MB for several; 6.4 MB with gzip, and only one of them is loaded |
| until the start screen shows | 0.3–1 s |
| from pressing a demo to its sound | 0.4–4 s; with `?slow=2` the same |
| memory with a song open | 80 to 330 MB for the engine |
| a frame while a song plays | 2–3 ms at the median |
| from an edit to its sound, with a head start | 60–290 ms |

What the engine needs of one core's time, in percent, on average and in the
busiest of five places (`before` is the first version that was online):

| | before, 48 kHz | | now, 32 kHz | |
|---|---|---|---|---|
| Every Light Turns Green | 63 | 73 | 45 | 51 |
| Shoes in Hand | 93 | 114 | 63 | 79 |
| Someone Left the Light On | 122 | 147 | 86 | 106 |
| Umbrella on the Radiator | 55 | 59 | 34 | 36 |
| Nobody Winds the Tide Clock | 80 | 94 | 64 | 70 |
| Ceiling Rain | 85 | 100 | 59 | 67 |
| What the Ice Kept | 76 | 129 | 50 | 80 |
| The Tide Took the Drummer | 66 | 78 | 42 | 46 |
| Understorey | 77 | 96 | 46 | 55 |
| The Last Train Can Wait | 75 | 95 | 45 | 54 |
| The Centipede Works Nights | 79 | 83 | 41 | 42 |
| Miles of Humming Wire | 198 | 238 | 132 | 165 |
| Four Pixels of Moon | 70 | 117 | 44 | 67 |
| The Other Nickel | 61 | 74 | 41 | 48 |
| Goat on the Church Roof | 70 | 92 | 48 | 65 |
| Look, No Instruments | 58 | 68 | 53 | 59 |

At 48 kHz only “Miles of Humming Wire” gains much: its guitar amplifiers are
circuits, solved many times per sample, and a third of that was logarithms and
powers (`OWN` in `crates/circuit/src/device.rs`). It is still the heaviest.

On the page with `?slow=2` at 32 kHz, about eight seconds from the start of each
song: the share of the time that the sound took, and the seconds without sound.

| | one thread | | several | |
|---|---|---|---|---|
| Every Light Turns Green | 69 % | 0.12 | 61 % | 0 |
| Shoes in Hand | 60 % | 0.45 | 44 % | 0 |
| Someone Left the Light On | 101 % | 2.31 | 66 % | 0 |
| Understorey | 54 % | 0.12 | 44 % | 0 |
| Miles of Humming Wire | 75 % | 1.01 | 81 % | 0 |
| the other eleven | 22–78 % | 0 | 27–65 % | 0 |

With threads there were 40 to 47 pictures a second in all of them; without, the
sound leaves fewer, down to four.

## Several threads

Where the browser shares memory between threads, the engine works as on a
Mac: one thread makes the sound (`page/crew.js`) and up to three help it. The page
keeps the pictures, the edits and the work beside them. A slow picture can't
stop the sound any more, and heavy songs get more than one core.

* `cargo web` compiles the program twice. `innards_bg.wasm` is for one
  thread, `threads/` for several; a visitor loads one of them. The second
  has atomic operations and shared memory, for which Rust's own library has to be
  built from source: `-Z build-std` with `RUSTC_BOOTSTRAP=1`, for this one build,
  and the component `rust-src`. Without that component `cargo web` says so and
  builds the first only, and the page does without threads.
* Browsers share memory only on pages that come with the headers
  `Cross-Origin-Opener-Policy: same-origin` and
  `Cross-Origin-Embedder-Policy: require-corp`, for the page and for every script
  of it. They are in `page/_headers`. Without them, or without a thread
  that starts, one thread does everything, as described above.
* All threads run the same module on the same memory, each with its own stack and
  thread-local storage (`wasm-bindgen` sees to that). `page/maker.js` is the
  same on either side; `FarMaker` is what the page sees of the other thread.
* `Studio` stays with the page. A new `AudioSide` goes through a queue to the
  thread that makes the sound (`audio_web.rs`), and pools hire their helpers
  through another one (`pool/crew_web.rs`), since only a page can start
  threads. Commands, meters and scopes go through the atomics and queues that
  both sides have always shared.
* A page's own thread may not wait: a lock that another thread holds would end the
  program. So whatever the page and the engine share must be free of locks. The
  memory allocator spins instead.
* Exports and the work of `innards_host::work` stay on the page's thread, and
  factory sounds are made in memory of their own, as with one thread.
