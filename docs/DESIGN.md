# innards: visual and interaction design

## The idea: radiography

Everybody else's studio software shows you the outside of a machine. This one
is an x-ray. Surfaces are thin, dark and translucent, like exposed film on a
light box; structure is drawn in bone white; the only strong colour is
**signal** and it glows, because it is alive. A device on the rack is a
translucent faceplate with its actual wiring visible, faintly, underneath: the
real patch, with real signal running through it. Open it and the faceplate
dissolves; you are inside.

**One gesture: go deeper.** Song → track → device → patch → sub-patch →
circuit. Double-click or pinch/⌘-scroll on anything to dive into it; Esc or
pinch out to surface. The dive is one continuous zoom from the thing's
rectangle to the full stage (~320 ms, ease-out-expo). A **depth rail** down the
left edge of the window always shows where you are, as a stack of thumbnails you
can click to surface. Users never "switch window"; they change depth. Places they
come back to all the time can be pinned to the bottom of the rail: the top is
the way in, the bottom goes straight there.

## Colour

| token | value | use |
|---|---|---|
| `film` | #070A0F | the stage |
| `plate` | #0E131B | panels and faceplates (often translucent) |
| `plate_hi` | #161D28 | raised / hovered |
| `edge` | #263142 | hairlines |
| `bone` | #E3ECF2 | primary text, structure |
| `bone_dim` | #8FA0B2 | secondary text |
| `bone_faint` | #4C5A6B | tertiary, ticks, disabled |
| `dye` | #FF5A3C | the contrast dye: selection, record, focus, *the one accent* |
| `ok` / `warn` / `hot` | #57D9A3 / #FFC24B / #FF3B5C | meters, status |

Tracks and devices carry a **hue** (0..1, OKLCH, L 0.80 C 0.13) so all twelve
default hues have equal weight on film. Everything belonging to a track (clips,
cables, meters, knob arcs) is in its hue. Never put two different hues on one
element. Signal is additive light: draw it with glow.

Signal kinds are told apart by form, not hue:

| Signal | Form |
|---|---|
| sound | thick and bright, bent by its own waveform; louder is brighter |
| control | thin and calm, its level is its brightness |
| gate, trigger | dashes; they join into one bright line while the gate is open |
| constant | thin, dotted |
| polyphonic | a rope with a strand for each sounding voice: five at most for sound, three for control |
| leads nowhere | a dim plain line |

Sound is the brightest thing on the wiring screen. Parts that do nothing recede,
but their names stay readable.

## Wiring

* An automatic layout is made for the shape of the view (16:10). A long chain
  folds into rows that all read from left to right. Knobs, notes and constants
  stand next to where they are used.
* Cables keep out from behind parts. One that has to go back or around takes a
  street between the rows. Positions set by hand are never changed.
* Seen from afar a part shows its name, one picture and one value; a sub-patch
  shows its output across its miniature wiring. Sockets and values come closer up.

## Type

Avenir Next for UI (Regular 400, Medium, Demi). DIN Alternate Bold for numbers,
knob labels and section titles in small tracked capitals (engineering plate
feel). SF Mono/Menlo for code-like values. Sizes: 10, 11.5, 13, 16, 22, 34.
Minimum on-screen text size 10. Contrast of anything that must be read ≥ 4.5:1.

## Form

* 4-px grid. Radii: 3 for controls, 8 for plates, 14 for the big ones.
* No drop shadows. Depth comes from translucency, hairline edges and glow.
* A faint fixed noise grain and a slow light-box vignette on `film` keep big
  areas alive. Never decorative gradients on controls.
* Knobs: a hairline 270° track, a luminous arc from the default/zero to the
  value, a short bone pointer; no fake 3D. Live modulation shows as a ghost arc.
* Waveforms are drawn as filled light with a brighter core.

## Motion

Motion means signal or causality, nothing else. Values spring (critically
damped, ~120 ms). Playhead leaves a short afterglow on clips. Notes ignite when
struck and decay with their velocity. Cables carry the *actual* waveform of the
signal as displacement and brightness; a struck note runs along them as a bead of
light. Going into a sub-patch, its miniature grows into the real wiring, which
then lights up from the inputs on. When idle and stopped, nothing moves and
nothing is redrawn.

## Ease

* Everything draggable shows it by cursor and hover light. Every control has a
  tooltip with name, value, unit, what it does.
* Knobs: vertical drag, shift = fine, double-click = default, scroll = nudge,
  type a number to set.
* ⌘K opens a palette that can do everything by name.
* Undo covers everything. Nothing asks "are you sure" if undo can fix it.
* Space = play/stop anywhere except in a text field.
* Empty states teach: one sentence and one button.
* Labels name what people control ("Brightness" with "cutoff 1.2 kHz" as value),
  not the implementation. Sentence case. No jargon without a tooltip.
