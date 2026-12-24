# What isn't ours

No sample, recording, font, icon set, picture, preset or song of anybody else is
in this repository. Sounds are computed when they are first needed
(`crates/content/src/factory`), icons are drawn in `crates/ui/src/gfx/icons.rs`,
text is set in fonts of the system it runs on. The demo songs were written for
innards; see the rules in [SONGS.md](SONGS.md).

What does come from elsewhere is published science:

* **Spelling to sound** (`crates/dsp/src/singer/rules.txt`): follows the rules of
  H. S. Elovitz, R. W. Johnson, A. McHugh and J. E. Shore, *Automatic Translation
  of English Text to Phonetics by Means of Letter-to-Sound Rules*, NRL Report
  7948, United States Naval Research Laboratory, 1976, with changes.
* **Vowels**: averages by G. E. Peterson and H. L. Barney (1952) and by
  J. Hillenbrand and others (1995). Consonants after D. H. Klatt (1980),
  K. N. Stevens (1998) and H. M. Sussman's locus equations. The voice source is
  the model of J. Liljencrants and G. Fant, with Fant's Rd (1995).
* **How real singers sound**: ring, jitter, drift, vibrato and how hard the cords
  close were measured in VocalSet by J. Wilkins, P. Seetharaman, A. Wahl and
  B. Pardo (2018), https://doi.org/10.5281/zenodo.1193957, licensed CC BY 4.0
  (https://creativecommons.org/licenses/by/4.0/). Only figures were taken; none
  of its recordings is in innards, nor were they used to train anything.
* **Valves** (`crates/circuit/src/device.rs`): the plate follows N. Koren's model
  with his published values, the grid the model and values of K. Dempwolf and
  U. Zölzer (2011).
* **Halving and doubling the sample rate** (`crates/circuit/src/oversample.rs`):
  R. A. Valenzuela and A. G. Constantinides (1983).
* **Finding the pitch** (`crates/dsp/src/pitch/tracker.rs`): P. McLeod's
  normalised square difference.

The libraries innards is built with are listed in `Cargo.lock`. All of them can be
used under a permissive licence (MIT, Apache 2.0, BSD, Zlib, ISC, Unicode or
Unlicense); none requires the GPL or anything like it.
