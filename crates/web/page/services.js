// What the program asks of the page; see crates/web/src/services.rs.

const DRAWN = 4; // characters are drawn that much larger, and then averaged
const LONG = 20000; // ms after which helpers without work leave

// Android adds an ending to files that it takes for text: "Song.innards.txt",
// and "Song.innards (1).txt" for the next one.
const own_name = (name) => name.replace(/\.(innards|organ|transplant)( ?\(\d+\))?\.(txt|zip|bin)$/i, '$2.$1');

export class Services {
  constructor(api, program, ondone) {
    this.api = api;
    this.program = program; // for helpers
    this.ondone = ondone; // something is there for the program to go on with
    this.canvas = new OffscreenCanvas(256, 256);
    this.pen = this.canvas.getContext('2d', { willReadFrequently: true });
    this.half = new OffscreenCanvas(128, 128);
    this.sealed = this.is_sealed();
    this.helpers = [];
    this.wanted = [];
    this.incoming = 0;
    this.parts = []; // of a file for the user
  }

  // ---- files ----

  // Each part leaves the memory of the page: browsers keep large blobs on
  // their disk.
  part(data) {
    this.parts.push(new Blob([data]));
  }

  hand_over(name) {
    const parts = this.parts.splice(0);
    if (name === undefined) return;
    // With this type, Android leaves the ending of the name alone. Without one it
    // adds ".txt" to songs, and with their own type ".rtx" to MIDI files.
    const url = URL.createObjectURL(new Blob(parts, { type: 'application/octet-stream' }));
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
  }

  choose(song) {
    const input = document.createElement('input');
    input.type = 'file';
    // Phones don't know the endings of songs and MIDI files, and would let nobody choose one.
    if (!song) input.accept = '.wav,audio/wav';
    const tell = async () => {
      const file = input.files[0];
      this.api.chosen(file && (await this.bring(file)));
      this.ondone();
    };
    input.onchange = tell;
    input.oncancel = tell;
    input.click();
  }

  // Copy a file, or a folder that was dropped, to the disk of the program.
  async bring(file) {
    const top = `/in/${++this.incoming}`;
    const copy = async (entry, dir) => {
      const path = `${dir}/${own_name(entry.name)}`;
      if (entry.isDirectory) {
        const reader = entry.createReader();
        for (;;) {
          const some = await new Promise((ok, no) => reader.readEntries(ok, no));
          if (!some.length) break;
          for (const e of some) await copy(e, path);
        }
        return path;
      }
      const f = entry instanceof File ? entry : await new Promise((ok, no) => entry.file(ok, no));
      return this.api.bring(path, new Uint8Array(await f.arrayBuffer())) ? path : undefined;
    };
    return copy(file, top).catch(() => undefined);
  }

  // ---- helpers ----

  make(names) {
    this.wanted.push(...names);
    const most = Math.max(1, Math.min(4, (navigator.hardwareConcurrency || 2) - 1));
    while (this.helpers.length < Math.min(most, this.helpers.filter((h) => h.name).length + this.wanted.length)) this.hire();
    this.helpers.forEach((h) => this.next(h));
  }

  hire() {
    const worker = new Worker(new URL('helper.js', import.meta.url), { type: 'module' });
    const h = { worker, name: null };
    worker.postMessage(this.program);
    worker.onmessage = ({ data }) => {
      h.name = null;
      this.api.sound_made(data.name, data.sound);
      this.next(h);
      this.ondone();
    };
    // The program makes it by itself then.
    worker.onerror = () => {
      this.helpers.splice(this.helpers.indexOf(h), 1);
      worker.terminate();
      if (h.name) this.api.sound_made(h.name);
      if (!this.helpers.length) this.wanted.splice(0).forEach((n) => this.api.sound_made(n));
      this.ondone();
    };
    this.helpers.push(h);
  }

  next(h) {
    clearTimeout(h.leaves);
    if (h.name) return;
    h.name = this.wanted.shift() ?? null;
    if (h.name) return h.worker.postMessage({ name: h.name });
    h.leaves = setTimeout(() => {
      h.worker.terminate();
      this.helpers.splice(this.helpers.indexOf(h), 1);
    }, LONG);
  }

  // ---- other pages ----

  visit(url) {
    const a = document.createElement('a');
    [a.href, a.target, a.rel] = [url, '_blank', 'noopener'];
    a.click();
  }

  // ---- text ----

  // LibreWolf and others give noise to whoever reads what was drawn, since
  // that tells computers apart.
  is_sealed() {
    this.pen.fillStyle = '#fff';
    this.pen.clearRect(0, 0, 16, 16);
    this.pen.fillRect(0, 0, 8, 16);
    const seen = this.pen.getImageData(0, 0, 16, 16).data;
    for (let i = 0; i < 256; i++) {
      if (Math.abs(seen[i * 4 + 3] - (i % 16 < 8 ? 255 : 0)) > 8) return true;
    }
    return false;
  }

  copy(text) {
    navigator.clipboard?.writeText(text).catch(() => {});
  }

  font(weight, families, px) {
    this.pen.font = `${weight} ${px}px ${families}`;
  }

  // In em.
  width(weight, families, text) {
    this.font(weight, families, 200);
    return this.pen.measureText(text).width / 200;
  }

  capitals(weight, families) {
    this.font(weight, families, 200);
    return this.pen.measureText('H').actualBoundingBoxAscent / 200;
  }

  // Coverage of pixels by some text, with the pen `shift` pixels to the
  // right of a pixel's edge. It is a picture if it can't be read.
  draw(weight, families, text, px, shift) {
    const k = DRAWN;
    this.font(weight, families, px * k);
    const m = this.pen.measureText(text);
    const left = Math.floor(shift - m.actualBoundingBoxLeft / k) - 1;
    const right = Math.ceil(shift + m.actualBoundingBoxRight / k) + 1;
    const top = Math.ceil(m.actualBoundingBoxAscent / k) + 1;
    const bottom = Math.floor(-m.actualBoundingBoxDescent / k) - 1;
    const [w, h] = [Math.max(0, right - left), Math.max(0, top - bottom)];
    if (w * h === 0 || !(m.actualBoundingBoxRight + m.actualBoundingBoxLeft > 0)) {
      return { w: 0, h: 0, left: 0, top: 0, data: new Uint8Array(0) };
    }
    if (this.canvas.width < w * k || this.canvas.height < h * k) {
      this.canvas.width = Math.max(this.canvas.width, w * k);
      this.canvas.height = Math.max(this.canvas.height, h * k);
      this.font(weight, families, px * k);
    }
    this.pen.clearRect(0, 0, w * k, h * k);
    this.pen.fillStyle = '#fff';
    if (this.sealed) {
      this.pen.fillStyle = '#000';
      this.pen.fillRect(0, 0, w * k, h * k);
      this.pen.fillStyle = '#fff';
    }
    this.pen.fillText(text, (shift - left) * k, top * k);
    if (this.sealed) {
      return { w, h, left, top, data: new Uint8Array(0), picture: this.shrunk(w, h) };
    }
    const big = this.pen.getImageData(0, 0, w * k, h * k).data;
    const data = new Uint8Array(w * h);
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        let sum = 0;
        for (let v = 0; v < k; v++) {
          const row = ((y * k + v) * w * k + x * k) * 4 + 3;
          for (let u = 0; u < k; u++) sum += big[row + u * 4];
        }
        data[y * w + x] = sum / (k * k) + 0.5;
      }
    }
    return { w, h, left, top, data };
  }

  // What was drawn, DRAWN times smaller. Halving is an exact average.
  shrunk(w, h) {
    const half = this.half;
    if (half.width < w * 2 || half.height < h * 2) {
      half.width = Math.max(half.width, w * 2);
      half.height = Math.max(half.height, h * 2);
    }
    const small = new OffscreenCanvas(w, h);
    half.getContext('2d').drawImage(this.canvas, 0, 0, w * 4, h * 4, 0, 0, w * 2, h * 2);
    small.getContext('2d').drawImage(half, 0, 0, w * 2, h * 2, 0, 0, w, h);
    return small.transferToImageBitmap();
  }
}
