// The threads beside the page, in browsers that share memory between them.
// Each runs the same program on the same memory: the first makes the sound,
// the others help it. See docs/WEB.md.

import init, * as innards from './threads/innards.js';
import { Maker } from './maker.js';

const TURN = 10; // ms at the longest until something is looked after
const TELL = 50; // ms between words to the page

onmessage = async ({ data: { module, memory, lead } }) => {
  try {
    await init({ module_or_path: module, memory });
    onmessage = ({ data }) => sound(data);
    postMessage('ready');
    // Never comes back: it waits for work until the page is closed.
    if (!lead) innards.help();
  } catch (e) {
    // The page only hears of what nobody could have caught.
    setTimeout(() => { throw e; });
  }
};

// Make the sound from now on, for this player.
let stop = () => {};
function sound({ rate, slow, port, running, delay }) {
  stop();
  const maker = new Maker(innards, rate, slow, true);
  maker.tell(running, delay);
  const next = new MessageChannel();
  let queued = false;
  const turn = () => {
    if (!maker.pump() || queued) return;
    queued = true;
    next.port2.postMessage(0);
  };
  next.port1.onmessage = () => {
    queued = false;
    turn();
  };
  maker.connect(port, turn);
  const clocks = [setInterval(turn, TURN), setInterval(() => postMessage(maker.news()), TELL)];
  onmessage = ({ data }) => (data.port ? sound(data) : maker.tell(data.running, data.delay));
  stop = () => clocks.forEach(clearInterval);
}
