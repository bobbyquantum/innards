# Writing demo songs

A demo song has three jobs: be a piece of music somebody would leave playing;
show what the studio can do; and be a project that is a pleasure to open and take
apart. Songs live in `crates/content/src/songs/<id>.rs`, each with a `SONG`, built in
code with `compose::Composer`. Listing a song: `mod` line and entry in `songs/mod.rs`.

## Music

* 2:00–3:30 long, with a real form: an opening that makes you curious, themes that
  come back changed, a contrast section, a peak, an ending that is an ending (not a
  stop). Something new or changed every 4 bars, something surprising every 16.
* Original material only. No quotes, no imitation of a known song.
* Write like a good arranger. One idea at a time in front; a memorable hook with a
  rhythm you can tap; call and answer; counter-lines in the gaps; bass and kick that
  agree; voice leading (`voice_lead`), extensions and borrowed chords where the style
  has them; a key change or modal shift if it earns its place.
* Nothing mechanical unless the style is: velocity shapes, ghost notes, swing in the
  right amount, slightly late snares or rushed hats, strummed chords, note lengths
  that phrase. Vary repeats: fills, dropped beats, a different last bar.
* Transitions: fills, risers, reverse cymbals, filter sweeps, tape stops, a bar of
  near silence before the drop.
* 10–24 tracks with proper names, sensible hues (related parts get neighbouring
  hues), named clips, markers for the sections.

## Sound

* Choose presets, then adapt them to the song (`tweak`, `set`). At least one device
  in every song should be *rewired* or otherwise worth opening.
* Inserts in the classic order; reverbs and delays on return buses; drums on a bus with
  glue; side-chain where the style wants it; automation everywhere it breathes:
  filters, sends, throws on single words or hits, width, drive.
* Mix: kick and bass centred and separated in frequency, 200–400 Hz kept clear,
  leads audible at low volume, width from doubles and reverb, no harshness at 2–5 kHz.
  Master chain: `master` (or eq, glue, limiter).
* Measure with `cargo run --release -p innards-content --example song -- ID OUT_DIR`
  and look at the spectrogram; it reports loudness, balance and every track's level per
  section. Targets: −14 ± 2 LUFS integrated for quiet styles, −9 … −11 for club and
  rock; true peak ≤ −1 dBTP; correlation > 0; no DC; no section where a lead is
  buried (its RMS at least level with the pads in its band); silence at the end within
  the tail. Compare the band balance with what the style normally has.
* `innards_dsp::measure` has loudness, true peak, onsets, spectrograms, band balance;
  stems are in `Rendered::stems`. Since nobody can listen while you work, analyse like a
  mastering engineer *and* re-read the notes like a composer: sing the hook, check
  every simultaneous pair of parts for clashes (minor ninths, unprepared semitones),
  range (leads 60–84, pads 48–72, bass 28–48) and density.
* CPU: a whole song must play in real time with room to spare on a 4-core laptop:
  below about 45 % of real time when rendered with two helper threads. Heavy pads with
  long releases and unison add up.

## Guitars and steel

`fretboard.rs` writes parts the way a hand plays them: `Take::pick` takes strings
and frets, `Take::strum` strokes down, up, dead or chopped. A note ends when its
string is used again or the chord changes, strokes cross the strings one by one, and a
chord that no hand could hold panics.

* The presets of `strum` from "porch dreadnought" to "dust and chrome" keep strings
  apart: a note that begins at the very tick another one ends is played on the same
  string, and if it is marked as a slide it is hammered on, pulled off, slid from fret
  to fret or bent (knob `slides`) instead of picked.
* `steel` does the same for whole chords. Mark the notes of the next chord as slides
  and every string glides to its nearest note; hold what stays. A string sings for
  about six seconds, then pick again. Moving notes by hand ("humanise") must not
  open gaps before a slide: end the note before exactly where the slide starts.
* `brushes`: key 39 draws circles for as long as it is held, 38 taps, 40 slaps.

## Tools

`innards devices`, `innards devices ID` list everything with knobs and presets.
`crates/content/src/compose.rs` has `mel`, `grid`, `voicing`, `arp`, `chord` and the
`Shape` edits. Factory samples: `innards_content::factory` names. Singing:
`docs/SINGING.md`. Unknown device, preset, knob or sample names panic at once.
Looking at it: `innards shot song OUT.png --demo ID --at BAR`.
