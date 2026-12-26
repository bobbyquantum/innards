// Takes what the microphone hears, in pieces and with the time of each. Runs
// on the browser's audio thread. It can also let whoever sings hear
// themselves at once, and play the chirps that tell how late all of it is.

const PIECE = 512; // frames
// As in crates/song/src/ear.rs: loud as only a howl is, for so many seconds.
const HOWL = 0.45;
const HOWL_CREST = 1.8;
const HOWL_FOR = 0.6;

class Ear extends AudioWorkletProcessor {
  constructor() {
    super();
    this.at = 0;
    this.plain = false;
    this.level = 0;
    this.power = 0;
    this.peak = 0;
    this.loud = 0;
    this.port.onmessage = ({ data }) => {
      if (data.chirps) this.test = { chirps: data.chirps, heard: new Float32Array(data.frames), at: 0 };
      else this.plain = data.plain;
    };
  }

  process([input], [out]) {
    const left = input[0];
    const right = input[1] ?? left;
    const n = out[0].length;
    if (this.test) this.measure(left, right, out, n);
    else this.pass(left, right, out, n);
    if (left) this.take(left, right);
    else this.send(); // what comes later has another time
    return true;
  }

  take(left, right) {
    if (!this.at) {
      this.when = currentTime;
      this.piece = [new Float32Array(PIECE), new Float32Array(PIECE)];
    }
    this.piece[0].set(left, this.at);
    this.piece[1].set(right, this.at);
    this.at += left.length;
    if (this.at >= PIECE) this.send();
  }

  send() {
    if (!this.at) return;
    const piece = this.at === PIECE ? this.piece : this.piece.map((x) => x.slice(0, this.at));
    this.port.postMessage({ when: this.when, piece }, piece.map((x) => x.buffer));
    this.at = 0;
  }

  // Straight to the ears, with nothing in between.
  pass(left, right, out, n) {
    const goal = this.plain && left ? 1 : 0;
    if (!goal && !this.level) return;
    for (let i = 0; i < n; i++) {
      this.level += Math.max(-0.003, Math.min(0.003, goal - this.level));
      out[0][i] = this.level * (left?.[i] ?? 0);
      if (out[1]) out[1][i] = this.level * (right?.[i] ?? 0);
    }
    if (goal) this.guard(out[0], n);
  }

  // The speakers feed the microphone: that is one loud tone, and no voice.
  guard(x, n) {
    const goes = Math.exp(-n / (0.05 * sampleRate));
    let [sum, top] = [0, 0];
    for (let i = 0; i < n; i++) {
      sum += x[i] * x[i];
      top = Math.max(top, Math.abs(x[i]));
    }
    this.power += (sum / n - this.power) * (1 - goes);
    this.peak = Math.max(this.peak * goes, top);
    const level = Math.sqrt(this.power);
    const loud = level > HOWL && this.peak < HOWL_CREST * level;
    this.loud = Math.max(0, this.loud + (loud ? n : -n) / sampleRate);
    if (this.loud > HOWL_FOR) {
      this.loud = 0;
      this.plain = false;
      this.port.postMessage({ howls: true });
    }
  }

  measure(left, right, out, n) {
    const t = this.test;
    for (let i = 0; i < n && t.at < t.heard.length; i++, t.at++) {
      const x = t.chirps[t.at] ?? 0;
      for (const o of out) o[i] = x;
      t.heard[t.at] = left ? (left[i] + right[i]) / 2 : 0;
    }
    if (t.at < t.heard.length) return;
    this.test = undefined;
    this.port.postMessage({ heard: t.heard }, [t.heard.buffer]);
  }
}

registerProcessor('ear', Ear);
