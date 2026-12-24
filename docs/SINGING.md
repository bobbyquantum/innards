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
figure is good to about ±4 points, so read them as a ranking. The tables use
lines the voices were tuned on, which flatters them: those give 86 % over six
voices, 55 lines never used for tuning give 80 %. Expect the lower one of your
own words.

## Voice and range

Write around the middle of the range. In the top third words get lost in
most voices: keep it for long open vowels.

| `voice` | who | character | range | understood low / middle / high (keys) |
|---|---|---|---|---|
| 0 | Ada | soft alto | 53–74 | 89 / 88 / 77 % (56, 62, 69) |
| 1 | Milo | clear tenor, the safest choice | 48–69 | 89 / 87 / 82 % (51, 58, 65) |
| 2 | Wren | airy pop soprano | 55–77 | 83 / 82 / 74 % (58, 65, 72) |
| 3 | Bram | deep bass | 36–60 | 87 / 84 / 89 % (40, 47, 55) |
| 4 | Sprite | small, like a child | 60–84 | 84 / 70 / 34 % (63, 70, 78) |
| 5 | Rook | rough rock voice | 45–67 | 89 / 89 / 88 % (48, 55, 62) |
| 6 | Juno | belting alto | 53–76 | 88 / 88 / 76 % (56, 63, 71) |

Sprite is a colour, not a narrator: stay below key 67 if the words matter.

## Speed and phrases

* One syllable every 0.3–0.6 s is best: eighth notes at 60–100 BPM, quarter
  notes at 100–200 BPM.

  | seconds per syllable | 0.2 | 0.28 | 0.42 | 0.6 | 0.9 |
  |---|---|---|---|---|---|
  | Milo | 79 % | 88 % | 87 % | 87 % | 85 % |
  | Ada | 71 % | 88 % | 88 % | 85 % | 78 % |

* End a phrase after 5–9 words and leave a rest of at least half a beat: the
  singers draw breath in it (see [below](#what-they-do-unasked)), and listeners
  need it as much.
* Notes that touch are sung in one breath, even if the pitch jumps. A word that
  begins with a vowel is set off from the one before by itself (`word starts`).
* Whole sentences are understood better than loose words, because the ear
  guesses from context.

## What they do unasked

A line is written as notes and words. The rest is habit, and every singer has
their own. `singer`, `popvox` and `choral` have a knob for each; all the way
down, the voice sings exactly what is written.

| knob | what it does |
|---|---|
| `phrasing` | in a song, everything [planned](#how-a-line-is-planned) for a line; by hand, a line that starts gently, comes into its own and tires, with louder high notes. Always: "the" and "of" pass by quickly, held notes open up over a second and let go before they end; slides take 40–80 ms instead of 25; vibrato grows and is never twice the same; a soft last note may creak and sink |
| `word starts` | the cords close for a moment before "**o**pen" or "**a**ll" when a sounding word comes right before |
| `breaths` | a breath in before a line, if there are at least 0.12 s of silence |
| `head voice` | where the voice lightens on its way up: down belts, up turns soft early. The bridge lies near key 63 for men and 68 for women, higher when pushed |
| `strangers` (`choral`) | how different the people of a section are: size, mouth, vibrato, tuning |

* `word starts` also makes words clearer, by about two in a hundred. Turn it
  down for a line that should melt.
* `own expression` at 0 % turns `phrasing` and `word starts` off with the rest.
* For hard-tuned machines set `phrasing` and `breaths` to 0, as "ruler
  straight" does. Drums and basses made of a mouth want no breath either.
* `phrasing` works from what it knows a quarter of a second ahead. A crescendo
  over eight bars is still yours: automate `effort`.
* To hear it, start with "one take, no edits" and turn `phrasing`, then
  `breaths`, to 0 and back.

## Lyrics on notes

| lyric | sings |
|---|---|
| `love` | one word on one note |
| `hel-`, `lo` | one word over two notes; pronounced as the whole word |
| `-` or empty | carries on the vowel of the note before (melisma) |
| `no-no-no`, `merry-go-round` | words of their own, one after the other |
| `Y-M-C-A`, `U.S.A.`, `b-b-baby` | the names of the letters; a stutter |
| `99`, `1999`, `24/7`, `80s`, `1st`, `&` | the words they are said with; `split_line` writes out what needs more than one note |
| `sooo`, `nothin'` | `so` and `nothing`, as they are written |
| `[HH AH L OW]` | exactly these sounds (ARPAbet) |
| `wait[W EH Y T]` | the same, for a word that should still be read as `wait` |

* Give every syllable its own note. `singer::split_line("hello darling")` cuts a
  line into one string per note for you.
* What the singer cannot read, like other alphabets or a heart, goes on with the
  vowel before it. `singer::is_read` tells. `split_line` gives pictures no note.
* In a melisma the final consonant moves to the last note by itself: `night`,
  `-`, `-` sings the T at the end.
* Vowels land on the beat and consonants come before it. Do not shift notes
  early to make up for them. After a rest there must be room before the note: do
  not start a vocal at the very first tick of a song.
* In a chord, put the same lyric on all its notes, or on one and leave the
  others empty. A note with different words sings its own.
* The line of words under the note editor reads each chord once, and what is
  typed there goes onto all its voices, except for those with words of their own.
* Only a clip without any lyrics is sung on a vowel (`vowel` in `choral`
  and `talkbox`, "ah" in `singer`). In a clip with lyrics an empty note is a
  melisma.
* Spelling out sounds with brackets is for names and invented words; it did not
  improve words the dictionary already knows.

## How a line is planned

In a song the singers read ahead. Before a line begins they know all of its
words and notes, and decide how to get through it:

* **What it is about.** One word gets the weight: a word that means something, on
  a note that is higher, longer or louder than the others. The line swells
  towards it and sinks after it. It comes a hair late, a touch bright, and its
  vibrato opens early.
* **Small words** in front of it hurry past, a hair early.
* **Breath** is as deep as the line is long, or a quick catch if there is no time.
* **The end** of a long line is a little tired in pitch, and its last note blooms.
* **Said again**, the same line is meant a little more.

The note editor shows it: a wave under the ruler for every line, with a dot and a
thread to the word it is about, and a `’` where a breath is taken.

To steer it, mark a word with `>`, or pick it and choose **The line is about
this** from **Sing it**. Louder notes and `!` draw the weight as well. A rest of
an eighth of a second ends a line and begins a new one. How much of all this is
done is the knob `phrasing`, which can be automated; at 0 there is no plan.

Played by hand nobody knows what comes next. Then only the habits below are left.

## Ways to sing a word

Signs on a word say how it is meant, like the marks a singer pencils on a lyric
sheet. They work in every device that sings words, on any voice.

| written | called | what you hear |
|---|---|---|
| `love!` | Belt it | loud and pressed, from the chest |
| `(love)` | Whisper | air alone, no pitch |
| `"love"` | Half spoken | the pitch only hints at the note, then sinks |
| `*love*` | Growl | rough, from deep in the throat |
| `^love` | Flip up | the voice breaks into a light head voice |
| `/love` | Scoop | slides up into the note |
| `love\` | Fall off | drops away at the end of the note |
| `love~` | Shake | wide vibrato from the start |
| `>love` | The line is about this | the line leads up to this word, see above |

* The three pairs reach over as many words as you like: `(come a little closer)`.
  A pair that is never closed counts for its one word.
* Signs add up: `/love!~` scoops, belts and shakes.
* On a word of several notes, `!` counts for the whole word, `^` and `/` from the
  syllable they stand before, `~` and `\` for the syllable or held note they
  stand after: `hel- lo - -\` falls off at the very end.
* In the note editor, pick notes and choose from **Sing it** next to the words, or
  right-click them. It writes the same signs.
* A line has room for one or two. A song in which every word is special has none.

## Words

* Weakest are G and B at the start of a word: "ghost" is heard as "most",
  "bells are ringing" as "man, we are ringing", "by the bay the boys" as "bye
  baby boy". One of them in a line is fine ("we could build a house of broken
  glass" is understood in full by four voices of six), a chain of them is not.
* Also often misheard: barefoot, eagles, steered, kettle, streetlights, first.
* Always understood: river, water, goodbye, morning, heart, home, snow,
  fire, night, love, dream, ocean, garden, smile, midnight, tomorrow.
* Not measured, but true of any singer: lines full of L, R, W and M blur
  together, so mix in T, K, S and SH; on long and high notes put "ah", "oh",
  "ay" or "eye".

## Layers

Milo alone: 93 %. Adding to him:

| what | understood |
|---|---|
| effect `tune`, "Radio pop" | 93 % |
| effect `choir`, "Third and fifth" | 91 % |
| second `singer` track, "many of me", −9 dB | 90 % |
| effect `vocal`, "Modern pop lead" | 88 % |
| knob `double` at 50 / 100 % | 93 / 91 % |
| `choral` with the same words, chord of three, −6 dB | 89 % |
| `choral` on "ooh behind the band" without words, −6 dB | 86 % |
| `room` 40 %, `room size` 90 % | 71 % |

* A choir costs a few words however quiet it is. Let the lead sing the verse
  alone and bring the choir in for the chorus, where the words repeat.
* Same words or a plain "ooh" in the choir makes no measurable difference.
* Big rooms cost the most. For space, automate `throw` in `popvox` or use an
  echo in the gaps rather than turning up the room.
* `singer`, `popvox` and `choral` already have EQ, de-esser and compression.
  Do not put `vocal` on top unless you want its sound.
* `tune` and the harmonies in `popvox` need `key` and `scale` of the song.

The other devices on their own:

* `popvox`: 82 % with Wren, 93 % with Milo. The presets with harmonies cost more
  words (39–53 % before the voices got clearer): use them for hooks.
* `choral`: 82 % in the middle (key 55), 67 % around key 65. For words take
  the default, "clap along" (78 %) or "four round a microphone". Hall is
  what costs words: "evensong" reaches 61 %, "winter boys" and "monks at five"
  20–26 %, and the swelling ones ("dawn opens", "breath of glass") under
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

## Measured like a person

`cargo run --release -p innards-dsp --example voice_lab -- Milo [port=value …]`
measures a singer the way a phonetics lab would. What the voices do now,
against what the literature reports for trained singers:

| | the singers | people |
|---|---|---|
| jitter, cycle to cycle | 0.1–0.5 % (Rook 0.8 %) | 0.1–1 % |
| shimmer | 0.1–0.35 dB (Rook 2.2) | 0.1–0.4 dB |
| harmonics over breath | 17–29 dB (Rook 13) | 15–25 dB |
| first against second harmonic, soft to loud | falls by 6–8 dB | falls by 3–8 dB |
| slide from note to note, 10–90 % | 40–80 ms (Wren 25: tuned tight) | 60–100 ms |
| vibrato | 4.7–5.7 Hz, ±0.15–0.7 semitones, after 0.45–0.7 s | 5–6.5 Hz, ±0.3–1 |
| voice after the burst, b d g / p t k (Milo) | 0–17 / 50–70 ms | 0–25 / 40–90 ms |

### Next to real singers

`cargo run --release -p innards-dsp --example voice_people -- ours` takes the
same figures from the voices as it does from recordings of people, whose files
are given instead of `ours`. The voices were tuned by those of the 20
professionals in [VocalSet](https://doi.org/10.5281/zenodo.1193957) (see
[CREDITS](CREDITS.md)); scales, vowel by vowel, the middle one of the singers:

| | men | Milo | women | Ada, Juno |
|---|---|---|---|---|
| 2.3–3.8 kHz against all below 1 kHz, loud | −8 dB | −10 | −15 dB | −19, −15 |
| first against second harmonic, soft | 0 dB | 3 | 10 dB | 11, 11 |
| the same, loud | −6 dB | −5 | 8 dB | 3, 1 |
| jitter, straight tone | 0.17 % | 0.12 | 0.12 % | 0.24, 0.16 |
| slow drift, straight tone | 0.06 semitones | 0.04 | 0.06 | 0.04, 0.03 |
| vibrato depth | ±0.5 semitones | 0.5 | ±0.8 | 0.5, 0.6 |
| level swaying with the vibrato | 1.1 dB | 1.3 | 1.4 dB | 1.2, 1.7 |

What was learned: real voices are smooth from cycle to cycle and wander slowly,
not the other way round; "oh" and "oo" keep their ring; women get louder without
pressing, men get softer without going airy; vibrato is heard in the level as
much as in the pitch. Where the voices still differ on purpose: those people are
trained for the stage and start their vibrato at once, ours sing pop.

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
* `creak` is the wire for slow, uneven swings of the cords: the start of an
  "ah!", the end of a tired line. Feed it by hand for a voice that has just got
  up.
* Drag in the picture of the head to move tongue and jaw.
* Nearly as clear as `singer` with the knobs in the middle (89 % and 93 %).
  `movement` is safe up to 120 % (87 %); at 140 % it is 71 %. Speaking through
  the synth instead of the cords (`reed`) is understood at 72 %.
