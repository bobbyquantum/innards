// The files of the program in the browser's storage (IndexedDB). It works on
// a disk in memory; this copies what changes there, and brings back big files
// when somebody wants to read them.
//
// `about` has size and time of each file, `data` its contents.

const SMALL = 1 << 18; // as in crates/host/src/disk.rs
const PAUSE = 2000; // ms until the next try after a failure, longer each time
const LONGEST = 30000;

// Requests and transactions don't always say themselves what went wrong.
const done = (r) => new Promise((ok, no) => {
  r.onsuccess = () => ok(r.result);
  r.oncomplete = () => ok();
  r.onerror = r.onabort = (e) => no(e.target.error ?? r.error ?? new Error('the storage doesn’t say why'));
});

export class Store {
  failed = 0; // tries to save in a row
  again = 0; // when to try next, in ms
  // Why nothing is kept here: there is no storage ('missing', as in private
  // windows of some browsers), or what is in it can't be read ('locked'). Then
  // nothing is written either, or it would take the place of what is there.
  shut = undefined;
  unread = 0; // files that are there and couldn't be read

  static async open(api) {
    const store = new Store();
    store.api = api;
    try {
      await store.connect();
    } catch (e) {
      console.warn('no storage:', e);
      store.shut = 'missing';
      return store;
    }
    try {
      await store.restore();
    } catch (e) {
      console.warn('can’t read the storage:', e);
      store.shut = 'locked';
    }
    return store;
  }

  // One at a time, however many ask for it.
  connect() {
    this.opening ??= this.dial().finally(() => (this.opening = undefined));
    return this.opening;
  }

  async dial() {
    const ask = indexedDB.open('innards', 1);
    ask.onupgradeneeded = () => {
      ask.result.createObjectStore('about');
      ask.result.createObjectStore('data');
    };
    const db = await done(ask);
    // Browsers close it after trouble with the disk, and in phones that sleep.
    db.onclose = () => this.lose(db);
    this.db = db;
    return db;
  }

  lose(db) {
    db.close();
    if (this.db === db) this.db = undefined;
  }

  // Read something, a second time with a new connection if that fails.
  async read(what) {
    let db;
    const get = async () => what((db = this.db ?? (await this.connect())));
    try {
      return await get();
    } catch {
      if (db) this.lose(db);
      return get();
    }
  }

  contents(path) {
    return this.read((db) => done(db.transaction('data').objectStore('data').get(path)));
  }

  async restore() {
    const [paths, all] = await this.read((db) => {
      const about = db.transaction('about').objectStore('about');
      return Promise.all([done(about.getAllKeys()), done(about.getAll())]);
    });
    await Promise.all(paths.map(async (path, i) => {
      const { size, modified } = all[i];
      let data;
      if (size <= SMALL || !/\.(wav|sound)$/.test(path)) {
        data = await this.contents(path).catch((e) => {
          // It stays in the list, so that nothing takes its place.
          console.warn(`can’t read ${path}:`, e);
          this.unread++;
        });
      }
      this.api.restore(path, size, modified, data);
    }));
  }

  // Copy what has changed. Tells what went wrong, if anything did: then all of
  // it is still to be done.
  async save() {
    if (this.shut) return;
    const changes = this.api.changes().map((c) => {
      const { path, data, modified } = c;
      c.free();
      return { path, data, modified };
    });
    if (!changes.length) return;
    this.busy = (this.busy ?? 0) + 1;
    // Whoever deletes songs to make room must get it: browsers give no credit
    // for what goes in the same transaction. Rescue copies are no such thing,
    // they go together with the song that takes their place.
    const makesRoom = (c) => this.failed > 0 && !c.data && c.path.startsWith('/songs/');
    try {
      await this.write(changes.filter(makesRoom));
      await this.write(changes.filter((c) => !makesRoom(c)));
      this.failed = 0;
      if (changes.some((c) => c.data && c.path.startsWith('/songs/'))) this.stay();
    } catch (e) {
      changes.forEach((c) => this.api.unstored(c.path));
      this.again = performance.now() + Math.min(LONGEST, PAUSE * 2 ** this.failed++);
      return e;
    } finally {
      this.busy--;
    }
  }

  async write(changes) {
    if (!changes.length) return;
    const begin = (db) => db.transaction(['about', 'data'], 'readwrite', { durability: 'strict' });
    // Without a pause if it can be: the page may be about to go away.
    let db = this.db ?? (await this.connect());
    let t;
    try {
      t = begin(db);
    } catch {
      // It was closed, and nobody has told.
      this.lose(db);
      t = begin((db = await this.connect()));
    }
    try {
      const [about, data] = [t.objectStore('about'), t.objectStore('data')];
      for (const c of changes) {
        if (c.data) {
          about.put({ size: c.data.length, modified: c.modified }, c.path);
          data.put(c.data, c.path);
        } else {
          about.delete(c.path);
          data.delete(c.path);
        }
      }
      t.commit?.();
      await done(t);
    } catch (e) {
      // All of it or nothing, also if it went wrong before the end.
      try {
        t.abort();
      } catch {
        // It has gone back already.
      }
      if (e.name !== 'QuotaExceededError') this.lose(db);
      throw e;
    }
    changes.forEach((c) => this.api.stored(c.path, c.modified));
  }

  // Something of the user's would be lost if the page went away now. Settings
  // are stored a moment later, too, but nobody has to wait for them.
  get waits() {
    return this.api.is_unsafe('/songs') || (this.failed > 0 && this.api.is_unsafe('/library'));
  }

  // Browsers clear up when the disk is full; songs should stay then.
  stay() {
    if (this.asked) return;
    this.asked = true;
    navigator.storage?.persist?.().then((yes) => this.onstay?.(yes), () => {});
  }

  // Bring back what the program wants to read. True if there was anything.
  async fetch() {
    const asked = this.api.asked();
    await Promise.all(asked.map(async (path) => {
      try {
        if (this.shut) throw new Error(this.shut);
        this.api.arrived(path, await this.contents(path));
      } catch (e) {
        console.warn(`can’t read ${path}:`, e);
        this.api.is_stuck(path);
      }
    }));
    return asked.length > 0;
  }
}
