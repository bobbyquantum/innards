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
  if (!memory) return { helpers: 0 };
  const helpers = Math.min(HELPERS, Math.max(0, (navigator.hardwareConcurrency || 4) - 3));
  const start = (lead) => {
    const w = new Worker(new URL('crew.js', import.meta.url), { type: 'module' });
    w.postMessage({ module, memory, lead });
    return w;
  };
  const lead = start(true);
  const ready = await new Promise((ok) => {
    lead.onmessage = () => ok(true);
    lead.onerror = () => ok(false);
    setTimeout(() => ok(false), PATIENCE);
  });
  if (!ready) {
    // The page can do it all, too.
    lead.terminate();
    return { helpers: 0 };
  }
  for (let i = 0; i < helpers; i++) start(false);
  return { lead, helpers };
}
