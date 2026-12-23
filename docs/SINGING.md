# Writing songs for the singers

Five devices sing the words written on notes:

* `singer`: one voice, finished like a record. `singer.live` is the same
  without look-ahead, for playing by hand.
* `popvox`: hard-tuned pop lead with harmonies in key, a double and echo throws.
* `choral` (shown as "Choir"): sings chords, with words or on a vowel.
* `talkbox`: a synth that speaks.
* `anatomy`: a singer taken apart. The same voice as `singer`, with every wire
  between words, cords and throat open; see [below](#a-singer-in-pieces).

Percentages in this guide are the share of words a speech recogniser wrote down
correctly from sung test lines of 5–9 words, one syllable every 0.42 s. It is
stricter than a listener, and it counts "1000" for "thousand" as wrong. One
figure is good to about ±4 points, so read them as a ranking.

## Voice and range

Write around the middle of the range. In the top third words get lost in
most voices: keep it for long open vowels.

| `voice` | who | character | range | understood low / middle / high (keys) |
|---|---|---|---|---|
| 0 | Ada | soft alto | 53–74 | 79 / 81 / 55 % (56, 62, 69) |
| 1 | Milo | clear tenor, the safest choice | 48–69 | 81 / 84 / 71 % (51, 58, 65) |
| 2 | Wren | airy pop soprano | 55–77 | 77 / 77 / 50 % (58, 65, 72) |
| 3 | Bram | deep bass | 36–60 | 80 / 81 / 78 % (40, 47, 55) |
| 4 | Sprite | small, like a child | 60–84 | 72 / 43 / 11 % (63, 70, 78) |
| 5 | Rook | rough rock voice | 45–67 | 86 / 78 / 69 % (48, 55, 62) |
| 6 | Juno | belting alto | 53–76 | 81 / 83 / 49 % (56, 63, 71) |

Sprite is a colour, not a narrator: stay below key 65 if the words matter.

## Speed and phrases

* One syllable every 0.3–0.6 s is best: eighth notes at 60–100 BPM, quarter
  notes at 100–200 BPM.

  | seconds per syllable | 0.2 | 0.28 | 0.42 | 0.6 | 0.9 |
  |---|---|---|---|---|---|
  | Milo | 64 % | 82 % | 84 % | 77 % | 67 % |
  | Ada | 62 % | 77 % | 79 % | 71 % | 57 % |

* The singers never need to breathe, but listeners expect it. End a phrase after
  5–9 words and leave a rest of at least half a beat.
* Notes that touch are sung in one breath, even if the pitch jumps. For a new
  attack on a vowel, leave a small gap before the note.
* Whole sentences are understood better than loose words, because the ear
  guesses from context.

## Lyrics on notes

| lyric | sings |
|---|---|
| `love` | one word on one note |
| `hel-`, `lo` | one word over two notes; pronounced as the whole word |
| `-` or empty | carries on the vowel of the note before (melisma) |
| `[HH AH L OW]` | exactly these sounds (ARPAbet) |

* Give every syllable its own note. `singer::split_line("hello darling")` cuts a
  line into one string per note for you.
* In a melisma the final consonant moves to the last note by itself: `night`,
  `-`, `-` sings the T at the end.
* Vowels land on the beat and consonants come before it. Do not shift notes
  early to make up for them. After a rest there must be room before the note: do
  not start a vocal at the very first tick of a song.
* In a chord, put the same lyric on all its notes, or on one and leave the
  others empty. A note with different words sings its own.
* Only a clip without any lyrics is sung on a vowel (`vowel` in `choral`
  and `talkbox`, "ah" in `singer`). In a clip with lyrics an empty note is a
  melisma.
* Spelling out sounds with brackets is for names and invented words; it did not
  improve words the dictionary already knows.

## Words

* Weakest are B at the start of a word ("build" is heard as "put", "bells" as
  "man") and unstressed little words before them ("could build"). Say it
  another way: "we **can make** a house of broken glass" was understood in full
  by two of three voices, "we could build" by none; "picture" by all three where
  "photograph" became "folder dress".
* Also often misheard: silver, feather, honey, barefoot, eagles, bags, steered.
* Always understood: river, water, goodbye, shadows, morning, heart, home, snow,
  fire, night, love, dream, ocean, garden, smile, window, midnight, tomorrow.
* Not measured, but true of any singer: lines full of L, R, W and M blur
  together, so mix in T, K, S and SH; on long and high notes put "ah", "oh",
  "ay" or "eye".

## Layers

Milo alone: 83 %. Adding to him:

| what | understood |
|---|---|
| effect `tune`, "Radio pop" / "Robot heart" | 81 / 80 % |
| effect `choir`, "Third and fifth" | 80 % |
| second `singer` track, "many of me", −9 dB | 79 % |
| effect `vocal`, "Modern pop lead" | 77 % |
| knob `double` at 50 / 100 % | 75 / 78 % |
| `choral` with the same words, chord of three, −12 / −6 / 0 dB | 74 / 75 / 70 % |
| `choral` on "ooh behind the band" without words, −6 dB | 73 % |
| `room` 40 %, `room size` 90 % | 63 % |

* A choir costs a few words however quiet it is. Let the lead sing the verse
  alone and bring the choir in for the chorus, where the words repeat.
* Same words or a plain "ooh" in the choir makes no measurable difference.
* Big rooms cost the most. For space, automate `throw` in `popvox` or use an
  echo in the gaps rather than turning up the room.
* `singer`, `popvox` and `choral` already have EQ, de-esser and compression.
  Do not put `vocal` on top unless you want its sound.
* `tune` and the harmonies in `popvox` need `key` and `scale` of the song.

The other devices on their own:

* `popvox`: 71 % with Wren, 81 % with Milo. The presets with harmonies drop to
  39–53 %: use them for hooks.
* `choral`: 75 % in the middle (key 55), 56 % around key 65. For words take
  the default, "clap along" (75 %) or "four round a microphone" (79 %). Hall is
  what costs words: "evensong" reaches 48 %, "winter boys" and "monks at five"
  about 20 %, and the swelling ones ("dawn opens", "breath of glass") under
  10 %. Those are for vowels.
* `talkbox`: 61 % at key 52, 70 % at key 45. Clearest presets: "talking
  strings" (77 %) and "robot parade" (71 %). "melting choir" and "wah without
  words" do not carry words.

## Choir

* 2–5 notes, about 40–77. By default each note goes to the section it suits.
* Let chords touch: the new note next to the one that ends keeps its singers, so
  words flow. With gaps every chord starts afresh.
* Two real singers per note; `crowd` multiplies them cheaply.
* `swell` lets every new chord grow; keep it at 0 when there are words.

## Levels

* One held note at velocity 0.8 comes out near −16 dBFS RMS (−14 to −20 over
  the presets), even across the range. A choir part is near −23, a chord of
  four near −16.
* Starting points, to be judged in the song: lead at 0 dB, the band 3–6 dB
  lower, a choir behind a lead at −6 to −9 dB.
* Peaks can pass 0 dBFS on very low notes: keep a limiter on the master.
* Presence (2–5 kHz) is already lifted. If words sink into the band, first cut
  guitars and synths there by 2–4 dB.

## From a recording

"Sing this with a voice" (menu of an audio clip, sample editor, ⌘K) listens to
someone singing or humming and makes a `singer` track right below:

* the notes, in tune with the song however flat the person was; no lyrics yet,
  so it sings on `vowel` until words are typed on them,
* a lane **Pitch bend**: slides, vibrato and everything else between the notes,
* a lane **dynamics**: how loud the voice was, less what the velocities do,
* `own expression` at 0, so that the singer adds no vibrato and no slides of
  its own. Turn it up and clear the bend lane for a trained voice instead.

One voice alone works best. In a hall one note in four or five is wrong, and
two syllables on the same pitch joined by an l, n or r often become one note.
"Make notes from this" makes the notes alone, for any instrument.

The singer reads the bend about 20 ms before it is heard; `sung.rs` draws the
lane that much later. For louder and softer automate `dynamics`: it comes
after the compressors, which would undo it.

## A singer in pieces

`anatomy` is built from three parts instead of the one called `singer`. Look
inside, and every signal between them is a wire you can bend, cut or replace:

| part | makes | from |
|---|---|---|
| `words` | where jaw, tongue, lips and palate go, how hard the cords press, breath, and the hiss of the consonants | notes and lyrics |
| `cords` | the buzz of the vocal cords | note, loudness, press, breath |
| `throat` | the voice | any sound, shaped by jaw, tongue, lips and nose |

* All mouth signals run from 0 to 1: jaw closed to open, tongue back to front,
  lips pursed to spread, nose closed to open.
* `throat` takes any sound: a saw, a guitar, a drum loop. It talks if the mouth
  is wired to `words`, and moves on its own with an LFO on `jaw` and `tongue`.
* `focus` on the throat joins two resonances to one that whistles. Together
  with a tongue that snaps to overtones (the group "find an overtone") that is
  overtone singing: hold a low note and move `tongue` or the mod wheel.
* Drag in the picture of the head to move tongue and jaw.
* As clear as `singer` with the knobs in the middle (82 % and 83 %). `movement`
  is clearest at 100 %: at 120 % it is 73 %, at 140 % 60 %. Speaking through the
  synth instead of the cords (`reed`) is understood at 62 %.
