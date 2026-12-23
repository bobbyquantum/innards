// Makes the sound in pieces, ahead of time, and sends them to sound.js. The
// more often a piece comes late, the further ahead it works. While nobody
// plays along and the song needs most of the time there is, it works ahead
// much further, so that short heavy passages survive; after an edit that
// part is made anew.

export const PIECE = 512; // frames
const LEAST = 0.1; // seconds ahead
const MOST = 0.3;
const FAR = 1.5;
const KEEP = 0.7; // of the usual distance: that a change can't reach any more
const CALM = 3; // seconds after the last change
const TIGHT = 0.5; // share of the time from which on it is worth the trouble
const MINUTE = 60; // heavy passages come back
const PATIENCE = 60; // ms at a time
const BREATH = 25; // ms for others after that

export class Maker {
  // `api` is the program; `slow` makes it that many times slower, for tests.
  // `alone`: the thread has nothing else to do.
  constructor(api, rate, slow, alone) {
    Object.assign(this, { api, rate, slow, alone });
    this.running = false;
    this.ahead = LEAST;
    this.sent = 0; // frames
    this.played = 0;
    this.late = 0;
    this.missing = 0;
    this.clock = [0, 0]; // that of the sound, and ours at that time
    this.rest = 0; // when to go on, for songs that are too much
    this.behind = 0; // how often that happened in a row
    this.share = 0; // of the time there is
    this.tight = 0; // until then it may be too little
    this.spent = [0, 0]; // seconds taken, seconds made
  }

  // Sound goes this way, and word of it comes back.
  connect(port, onneed) {
    this.port = port;
    port.onmessage = ({ data: [played, late, missing, at] }) => {
      if (late > this.late) this.ahead = Math.min(this.ahead * 1.25, MOST);
      [this.played, this.late, this.missing] = [played, late, missing];
      this.clock = [at, performance.now() / 1000];
      onneed();
    };
  }

  tell(running, delay) {
    Object.assign(this, { running, delay });
  }

  // The time of what is played now, on the clock of the sound.
  now() {
    const [at, then] = this.clock;
    return this.running ? at + Math.min(0.1, performance.now() / 1000 - then) : at;
  }

  // Seconds that are ready and not played yet.
  ready() {
    return Math.max(0, (this.sent - this.played) / this.rate - (this.now() - this.clock[0]));
  }

  // How well there is sound for what is to come, 0 to 1.
  get full() {
    return this.running ? Math.min(1, this.ready() / this.ahead) : 1;
  }

  // How far to work ahead.
  goal() {
    const now = performance.now() / 1000;
    if (this.share > TIGHT) this.tight = now + MINUTE;
    return now < this.tight && this.api.calm() > CALM ? FAR : this.ahead;
  }

  // Nobody hears it, but what the interface orders has to be done.
  idle() {
    this.api.revise(0);
    const now = this.now();
    this.api.fill(now, now, new Float32Array(1), new Float32Array(1));
  }

  // Throw away what was made before the latest change.
  revise() {
    const spare = this.ready() - KEEP * this.ahead;
    const dropped = this.api.revise(spare > MOST ? Math.floor(spare * this.rate) : 0);
    if (dropped) {
      this.sent -= dropped;
      this.port.postMessage(this.sent);
    }
  }

  piece() {
    const start = performance.now();
    const piece = [new Float32Array(PIECE), new Float32Array(PIECE)];
    const now = this.now();
    this.api.fill(now, now + this.ready() + (this.delay || 0), ...piece);
    burn(start, this.slow);
    this.sent += PIECE;
    this.port.postMessage(piece, piece.map((p) => p.buffer));
    this.count((performance.now() - start) / 1000);
  }

  // The share of the last half second, with more weight on heavy pieces.
  count(took) {
    const [all, made] = this.spent;
    this.spent = [all + took, made + PIECE / this.rate];
    if (this.spent[1] > 0.5) {
      this.share = this.spent[0] / this.spent[1];
      this.spent = [0, 0];
    }
  }

  // Make what is missing. True if it wants to go on soon.
  pump() {
    if (!this.running) {
      this.idle();
      return false;
    }
    const start = performance.now();
    if (start < this.rest) return false;
    this.behind = this.ready() > this.ahead / 2 ? 0 : this.behind;
    this.revise();
    const goal = this.goal();
    while (this.ready() < goal) {
      this.piece();
      // The rest is no hurry: others may have their turn in between.
      if (this.ready() >= this.ahead) break;
      // Too slow for this song: the interface has to live, too.
      if (performance.now() - start > PATIENCE) {
        this.behind++;
        if (!this.alone) this.rest = performance.now() + BREATH;
        return this.alone;
      }
    }
    return this.ready() < goal;
  }

  // What the page knows about a maker on another thread.
  news() {
    const { played, sent, late, missing, behind, share, ahead } = this;
    const [at, then] = this.clock;
    return { played, sent, late, missing, behind, busy: share, ahead, clock: [at, then + performance.timeOrigin / 1000] };
  }
}

// A maker on another thread, as the page sees it. It never needs the page's
// time.
export class FarMaker extends Maker {
  constructor(thread, rate, slow) {
    super(undefined, rate, slow);
    this.thread = thread;
    this.busy = 0;
  }

  connect(port) {
    this.port = port;
    const { thread, rate, slow, running, delay } = this;
    thread.onmessage = ({ data }) => {
      data.clock[1] -= performance.timeOrigin / 1000;
      Object.assign(this, data);
    };
    thread.postMessage({ rate, slow, port, running, delay }, [port]);
  }

  tell(running, delay) {
    super.tell(running, delay);
    if (this.port) this.thread.postMessage({ running, delay });
  }

  get full() {
    return 1;
  }

  pump() {
    return false;
  }
}

// Take `slow` times as long as it took since `start`.
export function burn(start, slow) {
  if (slow > 1) {
    const end = start + (performance.now() - start) * slow;
    while (performance.now() < end);
  }
}
