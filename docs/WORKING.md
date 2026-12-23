# Working on innards (for agents)

* Read `docs/ARCHITECTURE.md` first (and `docs/DESIGN.md` for anything visible).
* You work in your own git worktree on your own branch. Stay inside the files
  you were given; if a shared contract is wrong or missing something, make the
  smallest additive change and say so in your report. Never touch other
  worktrees, `git stash`, push, or rewrite history. Commit your work on your
  branch in sensible steps with plain messages (no attribution or co-author
  lines).
* The machine has 8 GB of RAM and little free disk. Build only the crates you
  need (`cargo test -p innards-dsp`), one cargo at a time, never a second target
  dir. Never play audio through the speakers and never open windows: everything
  is checked offline or headless.
* No new dependencies without a strong reason (say so in the report). No
  downloads. No copied proprietary material, brand names or existing melodies.
* Nobody can listen, so prove sound by measurement (`innards_dsp::testkit`):
  pitch, level, spectrum, aliasing, decay, stability. Think like an audio
  engineer about whether it would sound *good*, not only correct: gain staging,
  parameter ranges where every position is useful, no zipper noise, no clicks.
* Quality bar: this should be something people don't believe. Prefer the
  state-of-the-art algorithm to the textbook toy. But finished and robust beats
  ambitious and flaky.
* Code: idiomatic Rust 2024, small functions, comments that explain why, no dead
  code, no `unwrap` on the audio path. `cargo clippy` clean for your files.
* Report back briefly: what exists (names, ports, ranges), what you measured,
  what is weak or missing. Report failures honestly.
