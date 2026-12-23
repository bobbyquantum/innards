// Plays the pieces of sound that the page has made ahead, and tells it how
// far it has come. Runs on the browser's audio thread.

const TELL_EVERY = 4; // blocks of 128 frames

class Player extends AudioWorkletProcessor {
  constructor({ processorOptions: { silent } }) {
    super();
    this.silent = silent;
    this.pieces = [];
    this.at = 0; // in the first of them
    this.played = 0;
    this.late = 0;
    this.missing = 0; // frames that weren't there in time
    this.dry = true; // before the first one nothing is late
    this.calls = 0;
    this.port.onmessage = (e) => this.pieces.push(e.data);
  }

  process(_, [out]) {
    const n = out[0].length;
    let done = 0;
    while (done < n && this.pieces.length) {
      const [l, r] = this.pieces[0];
      const k = Math.min(n - done, l.length - this.at);
      if (!this.silent) {
        out[0].set(l.subarray(this.at, this.at + k), done);
        out[1]?.set(r.subarray(this.at, this.at + k), done);
      }
      done += k;
      this.at += k;
      if (this.at === l.length) {
        this.pieces.shift();
        this.at = 0;
      }
    }
    this.played += done;
    if (done < n) {
      if (!this.dry) this.late++;
      if (this.played) this.missing += n - done;
    }
    this.dry = done < n;
    if (++this.calls % TELL_EVERY === 0 || this.dry) {
      this.port.postMessage([this.played, this.late, this.missing, currentTime]);
    }
    return true;
  }
}

registerProcessor('player', Player);
