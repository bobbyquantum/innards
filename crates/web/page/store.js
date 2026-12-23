// The files of the program in the browser's storage (IndexedDB). It works on
// a disk in memory; this copies what changes there, and brings back big files
// when somebody wants to read them.
//
// `about` has size and time of each file, `data` its contents.

const SMALL = 1 << 18; // as in crates/host/src/disk.rs

const done = (r) => new Promise((ok, no) => {
  r.onsuccess = () => ok(r.result);
  r.oncomplete = () => ok();
  r.onerror = r.onabort = () => no(r.error);
});

export class Store {
  // Without a storage (private windows of some browsers) nothing is kept.
  static async open(api) {
    const store = new Store();
    store.api = api;
    try {
      const ask = indexedDB.open('innards', 1);
      ask.onupgradeneeded = () => {
        ask.result.createObjectStore('about');
        ask.result.createObjectStore('data');
      };
      store.db = await done(ask);
      await store.restore();
    } catch (e) {
      console.warn('no storage:', e);
      store.db = null;
    }
    return store;
  }

  async restore() {
    const t = this.db.transaction(['about', 'data']);
    const about = t.objectStore('about');
    const [paths, all] = await Promise.all([done(about.getAllKeys()), done(about.getAll())]);
    await Promise.all(paths.map(async (path, i) => {
      const { size, modified } = all[i];
      const away = size > SMALL && path.endsWith('.wav');
      const data = away ? undefined : await done(t.objectStore('data').get(path));
      this.api.restore(path, size, modified, data);
    }));
  }

  // Copy what has changed. Tells what went wrong, if anything did.
  async save() {
    const changes = this.api.changes();
    if (!changes.length || !this.db) return;
    this.busy = (this.busy ?? 0) + 1;
    try {
      const t = this.db.transaction(['about', 'data'], 'readwrite', { durability: 'strict' });
      const [about, data] = [t.objectStore('about'), t.objectStore('data')];
      const put = [];
      for (const c of changes) {
        if (c.data) {
          about.put({ size: c.data.length, modified: c.modified }, c.path);
          data.put(c.data, c.path);
          put.push([c.path, c.modified]);
        } else {
          about.delete(c.path);
          data.delete(c.path);
        }
        c.free();
      }
      t.commit?.();
      await done(t);
      put.forEach(([path, modified]) => this.api.stored(path, modified));
      if (put.some(([path]) => path.startsWith('/songs/'))) this.stay();
    } catch (e) {
      return e;
    } finally {
      this.busy--;
    }
  }

  // Browsers clear up when the disk is full; songs should stay then.
  stay() {
    if (!this.asked) navigator.storage?.persist?.().catch(() => {});
    this.asked = true;
  }

  // Bring back what the program wants to read. True if there was anything.
  async fetch() {
    const asked = this.api.asked();
    await Promise.all(asked.map(async (path) => {
      const get = () => done(this.db.transaction('data').objectStore('data').get(path));
      this.api.arrived(path, await get().catch(() => undefined));
    }));
    return asked.length > 0;
  }
}
