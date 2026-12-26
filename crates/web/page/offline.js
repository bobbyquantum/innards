// So that innards starts without a network: a service worker, which stands
// between the page and the server. It only hands out what the page has put
// aside before (versions.js); see “Without a network” in docs/WEB.md.
//
// A mistake in here could keep people at an old version for good. So it does
// little, it always asks the server for the page first, and it goes away
//   - when the server has no such file any more,
//   - when this is published with OFF = true,
//   - for whoever opens the page with `?fresh`.

const OFF = false;

const HOME = new URL('./', self.location);
const PAGE = [HOME.pathname, `${HOME.pathname}index.html`];
// ms until a page from before is better than none. Whoever waited in vain gets
// the new version put aside meanwhile, and has it at the next start.
const PATIENCE = 4000;
// ms after which a page that is just loading has read all it needs.
const LOADED = 15000;

const pause = (ms) => new Promise((ok) => setTimeout(ok, ms));

addEventListener('install', () => skipWaiting());
addEventListener('activate', (e) => e.waitUntil(OFF ? leave() : claim()));

addEventListener('fetch', (e) => {
  const at = new URL(e.request.url);
  if (OFF || e.request.method !== 'GET' || at.origin !== HOME.origin) return;
  if (e.request.mode === 'navigate') {
    if (!PAGE.includes(at.pathname)) return;
    if (at.searchParams.has('fresh')) return e.respondWith(anew(at));
    e.respondWith(page(at));
    e.waitUntil(stillWanted());
    return;
  }
  const version = at.pathname.startsWith(HOME.pathname) && /^([0-9a-f]{16})\//.exec(at.pathname.slice(HOME.pathname.length))?.[1];
  if (version) e.respondWith(file(e.request, version));
});

// Firefox asks every thread of a page whether it has heard, and those that make
// sound never answer. Until this is over, all that the page wants has to wait.
const claim = () => Promise.race([clients.claim(), pause(500)]);

// The page as the server has it now, or else the last one that is whole.
async function page(at) {
  const asked = fetch(at, { cache: 'no-cache', redirect: 'manual' });
  asked.catch(() => {});
  // A good answer doesn't wait for the cache, which may take its time, too.
  const kept = keptPage().catch(() => undefined);
  const answer = await Promise.race([asked, pause(PATIENCE)]).catch(() => undefined);
  if (answer && (answer.ok || answer.type === 'opaqueredirect' || isQuestion(answer))) return answer;
  return (await kept) ?? asked;
}

// Cloudflare wants to know whether somebody is human. Only they can answer
// that, and until then they would stay with the old version.
const isQuestion = (answer) => answer.headers.get('cf-mitigated') === 'challenge';

async function keptPage() {
  const now = await caches.match(new URL('now', HOME), { cacheName: 'innards' });
  if (!now) return;
  const version = await now.text();
  const text = await caches.match(new URL(`${version}/page.txt`, HOME), { cacheName: `innards-${version}` });
  if (!text) return;
  // With the headers it came with: without them there would be no threads.
  const headers = new Headers(text.headers);
  headers.set('content-type', 'text/html; charset=utf-8');
  return new Response(text.body, { headers });
}

// Files in the folder of a version never change.
async function file(request, version) {
  const about = { cacheName: `innards-${version}`, ignoreVary: true };
  const kept = caches.match(request.url, about).catch(() => undefined);
  const first = await Promise.race([kept, pause(PATIENCE)]);
  return first ?? fetch(request).catch(async (e) => (await kept) ?? Promise.reject(e));
}

// Without a network there is no answer, which means nothing.
async function stillWanted() {
  const answer = await fetch(self.location, { cache: 'no-store' }).catch(() => undefined);
  const gone = answer && ([404, 410].includes(answer.status) || (answer.ok && !/javascript/.test(answer.headers.get('content-type'))));
  if (gone) await leave();
}

// For `?fresh`: as if nobody had ever been here.
async function anew(at) {
  await Promise.race([Promise.all([registration.unregister(), clear()]), pause(PATIENCE)]).catch(() => {});
  return fetch(at, { cache: 'no-cache', redirect: 'manual' });
}

// The next page does without this. The one that is loading may still read from
// the caches, and would get half a file if they went at once.
async function leave() {
  await registration.unregister();
  await pause(LOADED);
  await clear();
}

async function clear() {
  const ours = (await caches.keys()).filter((name) => /^innards(-|$)/.test(name));
  await Promise.all(ours.map((name) => caches.delete(name)));
}
