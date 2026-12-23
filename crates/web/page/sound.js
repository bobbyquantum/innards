// Plays the pieces of sound that the page has made ahead, and tells it how
// far it has come. Runs on the browser's audio thread.

const TELL_EVERY = 4; // blocks of 128 frames
const FADE = 256; // frames from what was made before an edit to the new
const AGAIN = 0.1; // seconds that have to be there after a gap

class Player extends AudioWorkletProcessor {
  constructor({ processorOptions: { silent } }) {
    super();
    this.silent = silent;
    this.pieces = [];
    this.at = 0; // in the first of them
    this.got = 0;
    this.played = 0;
    this.late = 0;
    this.missing = 0; // frames that weren't there in time
    this.dry = true;
    this.level = 0; // comes back slowly after a gap
    this.last = [0, 0];
    this.calls = 0;
    this.port.onmessage = ({ data: maker }) => {
      this.maker = maker;
      maker.onmessage = ({ data }) => (Array.isArray(data) ? this.take(data) : this.drop(data));
    };
  }

  take(piece) {
    if (this.old) {
      const n = Math.min(FADE, piece[0].length);
      piece.forEach((x, c) => {
        for (let i = 0; i < n; i++) x[i] = this.old[c][i] + (x[i] - this.old[c][i]) * (i / n);
      });
      this.old = undefined;
    }
    this.pieces.push(piece);
    this.got += piece[0].length;
  }

  // Everything from this frame on will be made anew.
  drop(from) {
    while (this.got > from && this.pieces.length > (this.at ? 1 : 0)) {
      this.old = this.pieces.pop();
      this.got -= this.old[0].length;
    }
  }

  process(_, [out]) {
    const n = out[0].length;
    // Rather one gap than many: that would be a buzz.
    if (this.dry && this.got - this.played >= AGAIN * sampleRate) this.dry = false;
    let done = 0;
    while (!this.dry && done < n && this.pieces.length) {
      const piece = this.pieces[0];
      const k = Math.min(n - done, piece[0].length - this.at);
      this.play(out, piece, done, k);
      done += k;
      this.at += k;
      if (this.at === piece[0].length) {
        this.pieces.shift();
        this.at = 0;
      }
    }
    this.played += done;
    if (done < n) {
      this.sink(out, done);
      if (!this.dry) this.late++;
      if (this.played) this.missing += n - done;
      this.dry = true;
      this.level = 0;
    }
    if (++this.calls % TELL_EVERY === 0) this.maker?.postMessage([this.played, this.late, this.missing, currentTime]);
    return true;
  }

  play(out, piece, to, n) {
    if (this.silent) return;
    const from = this.level;
    for (let c = 0; c < out.length; c++) {
      const x = piece[c].subarray(this.at, this.at + n);
      if (from === 1) out[c].set(x, to);
      else for (let i = 0; i < n; i++) out[c][to + i] = x[i] * Math.min(1, from + i / FADE);
      this.last[c] = out[c][to + n - 1];
    }
    this.level = Math.min(1, from + n / FADE);
  }

  // Into a gap without a click.
  sink(out, from) {
    for (let c = 0; c < out.length; c++) {
      let x = this.silent ? 0 : this.last[c];
      for (let i = from; i < out[c].length; i++) out[c][i] = x *= 0.97;
      this.last[c] = Math.abs(x) < 1e-5 ? 0 : x;
    }
  }
}

registerProcessor('player', Player);
