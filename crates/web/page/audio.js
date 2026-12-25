// The browser's side of the sound: maker.js makes it, sound.js plays it.

import { FarMaker, Maker } from './maker.js';

const LIGHT = 32000;
const FULL = 48000; // more is only more work

// What an Apple M1 needs for `exercise`, in ms. Devices that are much slower
// begin with the light quality.
const REFERENCE = 0.75;
const WEAK = 1.7;

export class Sound {
  // `lead` is the thread that makes the sound; without one the page does.
  constructor(api, { silent, slow, lead }) {
    Object.assign(this, { api, silent, slow, lead });
    this.onneed = () => {};
  }

  // `quality`: 0 = as the device can, 1 = full, 2 = light.
  choose(quality) {
    this.quality = quality;
    this.weak ??= sessionStorage.getItem('weak') === 'yes' || speed(this.api, this.slow) > WEAK;
    const light = quality === 2 || (quality === 0 && this.weak);
    const sampleRate = light ? LIGHT : undefined;
    this.context = new AudioContext({ latencyHint: this.weak ? 'balanced' : 'interactive', sampleRate });
    if (this.context.sampleRate > FULL) {
      this.context.close();
      this.context = new AudioContext({ latencyHint: 'interactive', sampleRate: FULL });
    }
    this.maker = this.lead ? new FarMaker(this.lead, this.rate, this.slow) : new Maker(this.api, this.rate, this.slow);
  }

  get light() {
    return this.rate <= LIGHT;
  }

  get rate() {
    return this.context.sampleRate;
  }

  async open() {
    const { context, maker } = this;
    await context.audioWorklet.addModule(new URL('sound.js', import.meta.url));
    this.node = new AudioWorkletNode(context, 'player', {
      numberOfInputs: 0,
      outputChannelCount: [2],
      processorOptions: { silent: this.silent },
    });
    context.onstatechange = () => this.tell();
    this.tell();
    const { port1, port2 } = new MessageChannel();
    this.node.port.postMessage(port1, [port1]);
    maker.connect(port2, () => this.onneed());
    this.node.connect(context.destination);
  }

  // Whether it plays, and how long the sound takes from here to the ear. That
  // is only known once it plays, and changes with the headphones.
  tell() {
    const { context, maker } = this;
    const delay = Math.min(1, (context.baseLatency || 0) + (context.outputLatency || 0));
    const running = context.state === 'running';
    if (running !== maker.running || Math.abs(delay - (maker.delay ?? -1)) > 0.004) maker.tell(running, delay);
  }

  // This device can't do more than the light quality for now.
  admit() {
    this.weak = true;
    sessionStorage.setItem('weak', 'yes');
  }

  async close() {
    // It says that it closed only later, when there may be the next one, which
    // would take that for its own start and make sound with nowhere to go.
    this.context.onstatechange = null;
    this.node?.disconnect();
    await this.context.close();
  }

  // Browsers allow sound only after a click or a key.
  start() {
    if (this.context.state !== 'running') this.context.resume().catch(() => {});
  }
}

// How many times slower than the reference this device is. The browser makes
// the arithmetic faster while it runs, and other programs only ever make it look
// slower: so what seems weak gets more tries.
function speed(api, slow) {
  let best = Infinity;
  const end = performance.now() + 150;
  while (best > WEAK && performance.now() < end) {
    const start = performance.now();
    for (let k = 0; k < 4; k++) api.exercise();
    best = Math.min(best, ((performance.now() - start) / 4 / REFERENCE) * slow);
  }
  return best;
}
