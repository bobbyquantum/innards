// Versions of the program that the browser has put aside, to start without a
// network, and news of later ones. Each version lies in a folder named after
// what is in it, here as on the server, so there is never half of each.
//
// The browser's caches are named `innards-` and the version. The one that
// starts without a network is written down in the cache `innards`, only once
// all of it is there. offline.js reads all this.

const SETTLED = 3000; // ms after the start, when there is time for this
const FIRST = 20000; // ms until the server is asked for another version
const OFTEN = 3600000; // and how often after that
const RARELY = 900000; // at most, when somebody comes back to the page

const folder = new URL('.', import.meta.url);
const home = new URL('..', folder);
const own = folder.pathname.split('/').at(-2);
const place = (version) => `innards-${version}`;
const now = new URL('now', home);

const worker = new URL('offline.js', home).href;

// Does the server still want pages to be kept? Without a network nobody has
// said otherwise. See the head of offline.js.
async function wanted() {
  const answer = await fetch(worker, { cache: 'no-store' }).catch(() => undefined);
  if (!answer?.ok) return ![404, 410].includes(answer?.status);
  return /javascript/.test(answer.headers.get('content-type')) && !/^const OFF = true/m.test(await answer.text());
}

const made = (text) => Number(/<meta name="made" content="(\d+)">/.exec(text)?.[1]) || 0;

export class Versions {
  // `threads`: which of the two programs is used here. `say` tells the user.
  constructor(threads, say) {
    Object.assign(this, { threads, say });
    // The files of this version stay as long as the page is open, even if
    // another page puts the next one aside.
    navigator.locks?.request(place(own), { mode: 'shared' }, () => new Promise(() => {})).catch(() => {});
  }

  // Call when the program runs.
  start(fresh) {
    // Somebody wants to be rid of what was put aside.
    this.off = fresh;
    if (fresh) this.leave();
    setTimeout(() => this.settle(), SETTLED);
    setTimeout(() => this.look(), FIRST);
    setInterval(() => this.look(), OFTEN);
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'visible' && performance.now() - this.looked > RARELY) this.look();
    });
  }

  // Private windows and some settings don't allow it: then it needs a network,
  // as any page does.
  async settle() {
    if (this.off) return;
    try {
      if (!(await wanted())) {
        this.off = true;
        return await this.leave();
      }
      await navigator.serviceWorker.register(worker, { scope: home.href, updateViaCache: 'none' });
      await this.keep(own);
      this.settled = true;
    } catch (e) {
      console.info('innards needs a network here:', e);
    }
  }

  // The worker does the same by itself. But a page that is open and asks for
  // one would bring it back to life.
  async leave() {
    try {
      for (const r of await navigator.serviceWorker.getRegistrations()) if (r.scope === home.href) await r.unregister();
      for (const name of await caches.keys()) if (/^innards(-|$)/.test(name)) await caches.delete(name);
    } catch {
      // Then there was nothing to be rid of.
    }
  }

  // Put a version aside, or what is still missing of it.
  async keep(version) {
    const at = (path) => new URL(`${version}/${path}`, home).href;
    try {
      const cache = await caches.open(place(version));
      const fetched = async (path, size) => {
        const there = await cache.match(at(path));
        if (there) return there;
        const answer = await fetch(at(path));
        if (!answer.ok) throw new Error(`${path}: ${answer.status}`);
        // Not as a blob: with little room on the disk, Chrome makes none of
        // this size.
        const data = await answer.arrayBuffer();
        if (size !== undefined && data.byteLength !== size) throw new Error(`${path}: ${data.byteLength} bytes instead of ${size}`);
        const headers = new Headers(answer.headers);
        // It isn't packed any more.
        ['content-encoding', 'content-length'].forEach((h) => headers.delete(h));
        await cache.put(at(path), new Response(data, { headers }));
        return cache.match(at(path));
      };
      const list = await (await fetched('files.txt')).text();
      const other = this.threads ? 'one' : 'many';
      for (const line of list.split('\n').filter(Boolean)) {
        const [who, size, path] = line.split('\t');
        if (who !== other) await fetched(path, Number(size));
      }
    } catch (e) {
      if (e.name === 'QuotaExceededError') await caches.delete(place(version));
      throw e;
    }
    await (await caches.open('innards')).put(now, new Response(version));
    await this.sweep(version);
  }

  // Versions that no page uses any more.
  async sweep(newest) {
    if (!navigator.locks) return;
    const { held } = await navigator.locks.query();
    const used = [place(newest), ...held.map((l) => l.name)];
    const old = (await caches.keys()).filter((name) => name.startsWith(place('')) && !used.includes(name));
    await Promise.all(old.map((name) => caches.delete(name)));
  }

  // Is there a later version? While one goes online, some servers still have
  // the one before it, so what is different isn't always new.
  async look() {
    this.looked = performance.now();
    if (this.told) return;
    try {
      const answer = await fetch(home, { cache: 'no-store' });
      const text = answer.ok ? await answer.text() : '';
      // The network may have failed the last time.
      if (!this.settled) await this.settle();
      const version = /src="([0-9a-f]{16})\/main\.js"/.exec(text)?.[1];
      if (!version || version === own || made(text) < made(document.head.innerHTML)) return;
      if (this.settled) await this.keep(version);
      if (this.told) return;
      this.told = true;
      this.say('A new version is ready. It comes when you open innards the next time.');
    } catch {
      // No network, or not all of it has arrived: then the next time.
    }
  }
}
