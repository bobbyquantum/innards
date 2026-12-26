// The microphone, or whatever else the browser gives as one. Nobody is asked
// before the program wants it for the first time. See ear.js.

// As `Way` in crates/app/src/audio_web.rs.
const [MISSING, OFF, ASKING, ON, REFUSED, NONE, BUSY, GONE] = [0, 1, 2, 3, 4, 5, 6, 7];
const LINGER = 30000; // ms that it stays open for the next take: some browsers ask every time
const MORE = 0.8; // seconds to listen after the last chirp
const GUESS = 0.02; // seconds that it is late, where the browser doesn't tell

// Browsers take microphones for telephones and make voices out of all they
// hear. This is for music.
const WANTED = { echoCancellation: false, noiseSuppression: false, autoGainControl: false, channelCount: { ideal: 2 } };

export class Microphone {
  constructor(page) {
    this.page = page;
    this.turn = 0; // which opening is the latest
    this.say(navigator.mediaDevices?.getUserMedia ? OFF : MISSING);
  }

  say(what, name = '', guess = 0) {
    this.is = what;
    this.page.guard(() => this.page.studio.mic_is(what, name, guess));
    this.page.soon();
  }

  // After every frame: does the program want it?
  wish() {
    // Not into a context that is about to close.
    if (this.is === MISSING || this.page.reopening) return;
    if (this.is === ON) {
      const { maker } = this.page.sound;
      this.page.studio.mic_sound(late(this.context), maker.ahead, maker.late);
    }
    const wish = this.page.studio.mic_wish(); // 1: hear, 2: and pass it on
    const plain = wish === 2;
    if (wish) {
      clearTimeout(this.leaves);
      this.leaves = undefined;
      if (this.is === ON) this.serve(plain);
      else if (this.is !== ASKING) this.open();
    } else if (this.is === ON) {
      this.serve(false);
      this.leaves ??= setTimeout(() => this.close(), LINGER);
    }
  }

  serve(plain) {
    if (plain !== this.plain) this.node.port.postMessage({ plain });
    this.plain = plain;
    let chirps;
    this.page.guard(() => (chirps = this.page.studio.mic_chirps()));
    if (chirps) this.node.port.postMessage({ chirps, frames: Math.round(chirps.length + MORE * this.context.sampleRate) });
  }

  async open() {
    const turn = ++this.turn;
    this.say(ASKING);
    // The program says so if it takes long.
    setTimeout(() => this.page.soon(), 1000);
    let stream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: WANTED });
      if (turn !== this.turn) return stream.getTracks().forEach((t) => t.stop());
      const track = stream.getAudioTracks()[0];
      track.onended = () => turn === this.turn && this.close(GONE);
      this.stream = stream;
      await this.connect(stream, turn);
      if (turn !== this.turn) return;
      const { latency } = track.getSettings?.() ?? {};
      this.say(ON, track.label, latency || GUESS);
    } catch (e) {
      if (turn !== this.turn) return;
      console.warn('no microphone:', e);
      this.close({ NotAllowedError: REFUSED, SecurityError: REFUSED, NotFoundError: NONE }[e.name] ?? BUSY);
    }
  }

  // Done when something has come from it.
  async connect(stream, turn) {
    const { sound } = this.page;
    try {
      this.node = await this.tie(sound.context, stream, sound.out);
      this.context = sound.context;
      this.shift = 0;
    } catch (e) {
      // Firefox ties nothing together that has another rate. Then it gets a
      // clock of its own, and that is compared with the other one.
      if (e.name !== 'NotSupportedError') throw e;
      this.own = new AudioContext({ latencyHint: 'interactive' });
      const out = this.own.createGain();
      out.gain.value = sound.silent ? 0 : 1;
      out.connect(this.own.destination);
      this.node = await this.tie(this.own, stream, out);
      this.context = this.own;
      this.shift = await compare(sound.context, this.own);
    }
    this.plain = false;
    await new Promise((ok, no) => {
      const clock = setTimeout(() => no(new Error('nothing comes from it')), 5000);
      this.node.port.onmessage = ({ data }) => {
        if (turn !== this.turn) return;
        clearTimeout(clock);
        ok();
        this.hear(data);
      };
    });
  }

  async tie(context, stream, out) {
    await context.audioWorklet.addModule(new URL('ear.js', import.meta.url));
    const node = new AudioWorkletNode(context, 'ear', {
      numberOfInputs: 1,
      outputChannelCount: [2],
      channelCount: 2,
      channelCountMode: 'clamped-max',
    });
    this.source = context.createMediaStreamSource(stream);
    this.source.connect(node);
    node.connect(out);
    return node;
  }

  hear({ when, piece, heard, howls }) {
    const rate = this.context.sampleRate;
    this.page.guard(() => {
      const { studio } = this.page;
      if (piece) return studio.mic_heard(when + this.shift, rate, ...piece);
      if (heard) studio.mic_measured(heard, rate, late(this.context));
      if (howls) studio.mic_howls();
      this.page.soon();
    });
  }

  // Before the sound gets another context, too.
  close(why = OFF) {
    if (this.is === MISSING) return;
    this.turn++;
    clearTimeout(this.leaves);
    this.leaves = undefined;
    this.stream?.getTracks().forEach((t) => t.stop());
    this.source?.disconnect();
    this.node?.disconnect();
    this.own?.close();
    this.stream = this.source = this.node = this.own = undefined;
    this.say(why);
  }
}

// Seconds from a context to the ear, as the browser has it.
export const late = (context) => Math.min(1, (context.baseLatency || 0) + (context.outputLatency || 0));

// How much later it is on the first clock than on the second. Both move in
// steps, so one look isn't enough.
async function compare(a, b) {
  const looks = [];
  for (let i = 0; i < 15; i++) {
    await new Promise((ok) => setTimeout(ok, 13));
    looks.push(a.currentTime - b.currentTime);
  }
  return looks.sort((x, y) => x - y)[7];
}
