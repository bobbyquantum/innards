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

Needed: the Rust target `wasm32-unknown-unknown`. Everything else comes through
cargo; the `wasm-bindgen` tool is a library inside `crates/pack`. The page is
compiled in `target/web`, or in `INNARDS_WASM_TARGET`.

`dist/` is a static folder. Any server will do that sends `.wasm` as
`application/wasm` and packs what it sends (gzip or brotli); browsers want
https unless it is this computer.

`?silent` in the address does everything but give sound to the speakers. All
automatic checks use it. `?slow=2` takes twice the time for everything, sound,
pictures and work, by waiting: like a phone, whose cores are about half as fast
as those of an Apple M1.

## What it needs

WebGPU, AudioWorklet, IndexedDB, WebAssembly with SIMD: Chrome and Edge 113,
Safari 26, Firefox 141 (on a Mac 145) or newer. Others get a sentence that says so.

There is no WebGL2 version. All three shaders read their shapes, colours and
clips from storage buffers, which WebGL2 doesn't have; they would have to come
from textures instead, packed and unpacked by hand, and every change to a
shader would have to be made and looked at twice.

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
offer (see [Several threads](#several-threads)). `page/main.js` shares out its time: first
sound, then pictures, then the work that would have threads on a computer
(`innards_host::work`). That work waits in a queue, and between two frames the
page does some of it, less when there is little sound ready. A piece of work
can't be interrupted. Whatever takes longer than some ten milliseconds has to
come in pieces (`work::repeat`), or the sound stops.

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
all that is missing is above 16 kHz; a test compares all songs at both rates.
The page times a little arithmetic when it starts (`exercise`), and whatever takes
1.7 times as long as an Apple M1 is weak. A device that seemed strong enough and
wasn't goes over to 32 kHz while it plays, and the page remembers that. The
settings have the last word (“Quality”). Exported files have 48 kHz anyway.

**Factory sounds** are most of the work of opening a song. Up to four helpers
make them (`page/helper.js`): workers with a copy of the module of their own,
which is why they need no shared memory. What a demo needs is found out when
the page is built, together with its picture for the start screen
(`demos.txt`).

**Files.** The program works on a disk in memory (`crates/host/src/disk.rs`).
Once a second and when the page is left, `page/store.js` copies what has changed
to IndexedDB. Sound files over 256 KB are only read from there when somebody
wants them (`fs::want`), and leave the memory again.

| on that disk | |
|---|---|
| `/library` | settings, devices, recent songs, recovery: as in the user's library on a Mac |
| `/songs` | songs, in the usual project folders |
| `/in`, `/out` | on their way from and to the user's computer; not stored |

Only one tab runs innards at a time (Web Locks): two would write over each
other's files.

**Text** is drawn by the browser with the fonts that are installed. Apple's
fonts can't be passed on, so other systems show their own.

## Online

`crates/web/online/cloudflare.config.ts` says where the page lives:
innards.quantum.observer, as plain files without any code on the server.

    cargo web
    cd crates/web/online && cf deploy ../../../dist

This needs `cf` 1.0 or later and `cf auth login`. Without them the same can
be done over Cloudflare's API (“Direct uploads” in the docs of Workers static
assets), which is how it went online on 23 December 2026. Then the lines of
`_headers` go into `assets.config._headers`. `page/_headers` holds the
headers. Paths on the building computer are replaced in the program, and the
build stops if the home folder is named anywhere in `dist/`.

## What is different from the Mac

* “Save” keeps a song in the browser. “Download song” makes a zip file of its
  project folder, which innards on a Mac opens once it is unpacked. “Open song” takes such a
  zip, and so does dropping it, or the folder, on the page.
* Exported audio is a download, with stems in one zip.
* No microphone and no MIDI keyboards.
* Finding the melody in a recording can't be done in pieces: the sound stops
  meanwhile.
* After a mistake of the program the page starts again, with a copy of the work;
  WebAssembly can't get up after a panic.
* Some shortcuts belong to the browser and never reach a page in a tab: ⌘N, ⌘T,
  ⌘W, ⌘Q. What they do is also in the palette, ⌘K. Installed as an app (Chrome:
  “Install innards”, Safari: “Add to Dock”) the page has a window of its own, and
  ⌘N and ⌘T work.
* Somebody who clears the browser's data clears their songs. Browsers may also do
  that by themselves when the disk is full; the page asks them not to.

## Numbers

Measured on 23 December 2026 on an Apple silicon Mac with 8 GB that was busy
compiling other things, in Chromium 156, from a local server.

| | |
|---|---|
| program | 12.5 MB, 4.2 MB with gzip; everything else 0.35 MB with gzip |
| until the start screen shows | 0.2–0.5 s when little else is going on |
| from pressing a demo to its sound | 1.3–2.2 s |
| memory with a song open | up to about 340 MB |
| a frame while a song plays | 2 ms at the median, 3 ms at the 95th percentile |
| longest pause while a song opens | 70–230 ms |

Playing in real time, after the song was open: “Shoes in Hand” for two and a
half minutes and “Ceiling Rain” to its end, both without a late buffer. While a
song opens, or a device is added, one or two come late.

What the engine alone needs of the time there is, in the busiest bars and on
the busy machine: 30 to 50 % for most songs, 65 % for “Ceiling Rain”, 80 % for
“Someone Left the Light On”. “Miles of Humming Wire” needs 140 to 200 %: its
guitar amplifiers are circuits, solved many times per sample. Its loud parts have
gaps in a browser. The page says so once, and the interface stays usable.

## Several threads

Where the browser shares memory between threads, the engine works as on a
Mac: one thread makes the sound (`page/crew.js`) and up to three help it. The page
keeps the pictures, the edits and the work beside them. A slow picture can't
stop the sound any more, and heavy songs get more than one core.

* `cargo web` compiles the program twice. `dist/innards_bg.wasm` is for one
  thread, `dist/threads/` for several; a visitor loads one of them. The second
  has atomic operations and shared memory, for which Rust's own library has to be
  built from source: `-Z build-std` with `RUSTC_BOOTSTRAP=1`, for this one build,
  and the component `rust-src`. Without that component `cargo web` says so and
  builds the first only, and the page does without threads.
* Browsers share memory only on pages that come with the headers
  `Cross-Origin-Opener-Policy: same-origin` and
  `Cross-Origin-Embedder-Policy: require-corp`, for the page and for every script
  of it. They are in `page/_headers`. Without them, or without a thread
  that starts, one thread does everything, as described above. `?alone` in the
  address asks for that.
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
