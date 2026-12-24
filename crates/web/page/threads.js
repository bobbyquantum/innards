// Threads that share memory, where the browser allows it. See crew.js.

// Pages of 64 KB. Some browsers refuse to promise the most.
const FIRST = 1024;
const MOST = [32768, 16384, 8192];

const HELPERS = 3; // at most, beside the thread that makes the sound
const PATIENCE = 15000; // ms until the page goes on without them

// Memory for all of them, or nothing.
export function share() {
  if (!globalThis.crossOriginIsolated || !globalThis.SharedArrayBuffer) return;
  for (const maximum of MOST) {
    try {
      return new WebAssembly.Memory({ initial: FIRST, maximum, shared: true });
    } catch {
      // Then with less.
    }
  }
}

// A thread that makes the sound, and helpers for it. The page and the
// browser's own threads want a core each, too.
export async function hire(module, memory) {
  const crew = new Crew();
  if (!memory) return crew;
  const lead = crew.start(module, memory, true);
  const ready = await new Promise((ok) => {
    lead.onmessage = () => ok(true);
    lead.addEventListener('error', () => ok(false));
    setTimeout(() => ok(false), PATIENCE);
  });
  if (!ready) {
    // The page can do it all, too.
    crew.leave();
    return new Crew();
  }
  crew.lead = lead;
  crew.helpers = Math.min(HELPERS, Math.max(0, (navigator.hardwareConcurrency || 4) - 3));
  for (let i = 0; i < crew.helpers; i++) crew.start(module, memory, false);
  return crew;
}

class Crew {
  lead = undefined;
  helpers = 0;
  all = [];
  broken = false; // one of them has stopped in the middle of its work
  onbroken = () => {};

  start(module, memory, lead) {
    const w = new Worker(new URL('crew.js', import.meta.url), { type: 'module' });
    // Whoever never began is no loss: the others do its work. But who stops
    // later leaves something undone that they wait for.
    let began = false;
    w.addEventListener('message', () => (began = true), { once: true });
    const failed = (e) => {
      console.error(e.message ?? e);
      if (!began) return w.terminate();
      this.broken = true;
      this.onbroken();
    };
    w.addEventListener('error', failed);
    w.addEventListener('messageerror', failed);
    w.postMessage({ module, memory, lead });
    this.all.push(w);
    return w;
  }

  leave() {
    this.all.forEach((w) => w.terminate());
  }
}
