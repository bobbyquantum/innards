// The way of the sound: made here in pieces, a little ahead of time, and
// played by sound.js. The page is busy with other things, too, so the more
// often a piece comes late, the further ahead it works.

const PIECE = 512; // frames
const LEAST = 0.1; // seconds ahead
const MOST = 0.3;

export class Sound {
  constructor(silent) {
    this.silent = silent;
    this.context = new AudioContext({ latencyHint: 'interactive' });
    this.ahead = LEAST;
    this.sent = 0;
    this.played = 0;
    this.heardAt = 0;
    this.late = 0;
    this.missing = 0;
    this.making = 0; // seconds spent, for tests
    this.rest = 0; // when to go on, for songs that are too much
    this.behind = 0; // how often that happened in a row
    this.onneed = () => {};
  }

  get rate() {
    return this.context.sampleRate;
  }

  get running() {
    return this.context.state === 'running';
  }

  async open(fill) {
    this.fill = fill;
    await this.context.audioWorklet.addModule('sound.js');
    this.node = new AudioWorkletNode(this.context, 'player', {
      numberOfInputs: 0,
      outputChannelCount: [2],
      processorOptions: { silent: this.silent },
    });
    this.node.port.onmessage = ({ data: [played, late, missing, at] }) => {
      if (late > this.late) this.ahead = Math.min(this.ahead * 1.25, MOST);
      [this.played, this.late, this.missing, this.heardAt] = [played, late, missing, at];
      this.onneed();
    };
    this.node.connect(this.context.destination);
  }

  // Browsers allow sound only after a click or a key.
  start() {
    if (this.context.state !== 'running') this.context.resume().catch(() => {});
  }

  // Seconds that are ready and not played yet.
  ready() {
    const since = this.running ? Math.max(0, this.context.currentTime - this.heardAt) : 0;
    return Math.max(0, (this.sent - this.played) / this.rate - since);
  }

  // How well there is sound for what is to come, 0 to 1.
  get full() {
    return this.running ? Math.min(1, this.ready() / this.ahead) : 1;
  }

  // Make what is missing.
  pump() {
    if (!this.running) {
      // Nobody hears it, but what the interface orders has to be done.
      const [l, r] = [new Float32Array(1), new Float32Array(1)];
      this.fill(this.context.currentTime, this.context.currentTime, l, r);
      return;
    }
    const start = performance.now();
    if (start < this.rest) return;
    this.behind = this.ready() > this.ahead / 2 ? 0 : this.behind;
    while (this.ready() < this.ahead) {
      const piece = [new Float32Array(PIECE), new Float32Array(PIECE)];
      const now = this.context.currentTime;
      this.fill(now, now + this.ready() + (this.context.outputLatency || 0), ...piece);
      this.sent += PIECE;
      this.node.port.postMessage(piece, piece.map((p) => p.buffer));
      // Too slow for this song: the interface has to live, too.
      if (performance.now() - start > 60) {
        this.rest = performance.now() + 25;
        this.behind++;
        break;
      }
    }
    this.making += (performance.now() - start) / 1000;
  }
}
