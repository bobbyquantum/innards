// The page around the program. It loads it, passes on what happens, and
// shares out the time of the one thread there is: first sound, then
// pictures, then everything else. See docs/WEB.md.
//
// For tests: `?silent` does everything but give sound to the speakers, and
// `?slow=2` takes twice the time for everything, like a device half as fast,
// and `?alone` does without threads, `?webgl` without WebGPU. `?fresh` is a way out if what the browser
// has put aside of innards ever does harm: it is thrown away.

import { Services } from './services.js';
import { Sound } from './audio.js';
import { burn } from './maker.js';
import { hire, share } from './threads.js';
import { Pace } from './pace.js';
import { Store } from './store.js';
import { Fingers } from './touch.js';
import { Keyboards } from './midi.js';
import { Microphone } from './mic.js';
import { Versions, isFull } from './versions.js';

const $ = (id) => document.getElementById(id);
const [film, typed, cover] = [$('film'), $('typed'), $('cover')];
const mac = /Mac|iPhone|iPad/.test(navigator.platform);
const seconds = () => performance.now() / 1000;
const options = new URLSearchParams(location.search);
const slow = Number(options.get('slow')) || 1;
const [MAY_GO, STAYS, NOTHING] = [0, 1, 2]; // `Storage` in crates/host/src/lib.rs

let innards; // the program, for one thread or for several

// Browsers that can make a program of this page say so, early and once. The
// start page asks at a better moment.
let offer;
addEventListener('beforeinstallprompt', (e) => {
  e.preventDefault();
  offer = e;
});
addEventListener('appinstalled', () => (offer = undefined));

// ---- the cover ----

function say(title, more, button, press) {
  const strong = document.createElement('strong');
  strong.textContent = title;
  $('words').replaceChildren(strong, more ?? '');
  if (button) {
    const b = document.createElement('button');
    b.textContent = button;
    b.onclick = press;
    cover.append(b);
    b.focus();
  }
}

function stop(title, more, button, press) {
  cover.classList.remove('gone');
  cover.classList.add('stuck');
  say(title, more, button, press);
}

// Offers to tell others about it. They see all of it before they send it.
function report(e) {
  const a = document.createElement('a');
  const version = import.meta.url.split('/').at(-2);
  const about = `What I did just before:\n\n\n---\n${e?.stack || e || document.getElementById('words').textContent}\ninnards in a browser (which one?), version ${version}\n`;
  a.href = `https://github.com/BobbyQuantum/innards/issues/new?body=${encodeURIComponent(about.slice(0, 3000))}`;
  [a.target, a.rel, a.textContent] = ['_blank', 'noopener', 'Report an issue'];
  cover.append(a);
}

const progress = (x) => ($('signal').style.strokeDashoffset = 1 - x);

// ---- what a browser has to have ----

function lacks() {
  if (!isSecureContext) return 'Browsers allow what innards needs only on pages from https:// or from this computer.';
  if (!window.AudioWorkletNode || !window.OffscreenCanvas || !window.indexedDB) {
    return 'This browser is too old for innards. The newest Chrome, Edge, Safari or Firefox will do.';
  }
}

// Asks for WebGL, for pictures of up to so many pixels a side. Where that is up
// to whoever sits there, as in LibreWolf, this makes the browser ask them.
function askWebGL() {
  const gl = document.createElement('canvas').getContext('webgl2');
  const most = gl?.getExtension('EXT_color_buffer_float') && gl.getParameter(gl.MAX_TEXTURE_SIZE);
  gl?.getExtension('WEBGL_lose_context')?.loseContext();
  return most && { webgl: true, most };
}

// What to draw with. Waits for a permission for as long as it takes.
async function drawing() {
  const gpu = !options.has('webgl') && (await navigator.gpu?.requestAdapter().catch(() => null));
  if (gpu) return { webgl: false, most: 8192 }; // what WebGPU has everywhere
  const found = askWebGL();
  if (found) return found;
  return new Promise((ok) => {
    const look = () => {
      const found = askWebGL();
      if (!found) return;
      clearInterval(clock);
      cover.classList.remove('stuck');
      cover.querySelector('button')?.remove();
      ok(found);
    };
    // LibreWolf loads the page anew after a yes; others may not.
    const clock = setInterval(look, 2000);
    stop(
      'May innards draw?',
      'It needs WebGL or WebGPU for its pictures, and this browser holds both back. If there is a small sign in the address bar, click it and allow WebGL for this page; innards then starts by itself. If there is none, “hardware acceleration” may be switched off in the settings.',
      'Try again',
      look,
    );
  });
}

// Two of them would write over each other's files. The lock lasts as long as
// the page.
function alone() {
  if (!navigator.locks) return true;
  return new Promise((ok) => {
    navigator.locks.request('innards', { ifAvailable: true }, (lock) => {
      ok(!!lock);
      return lock && new Promise(() => {});
    });
  });
}

// The program, compiled while it comes in.
async function load(folder) {
  const answer = await fetch(new URL(`${folder}/innards_bg.wasm`, import.meta.url));
  if (!answer.ok) throw new Error(`innards_bg.wasm: ${answer.status}`);
  const all = Number(document.querySelector('meta[name=size]')?.content) || 1e7;
  let have = 0;
  const count = new TransformStream({
    transform(piece, out) {
      have += piece.length;
      progress(0.85 * Math.min(1, have / all));
      out.enqueue(piece);
    },
  });
  const type = { headers: { 'content-type': 'application/wasm' } };
  return WebAssembly.compileStreaming(new Response(answer.body.pipeThrough(count), type));
}

// ---- the running program ----

class Program {
  // For tests: how long things took, in ms.
  times = { frames: [], slowest: 0, drawing: 0, working: 0 };
  pace = new Pace();
  worked = 0; // when work was last done

  async open(program, crew, demos, { webgl, most }) {
    this.most = most;
    this.sound = new Sound(innards, { silent: options.has('silent'), slow, lead: crew.lead });
    this.services = new Services(innards, program, () => this.soon());
    this.crew = crew;
    this.store = await Store.open(innards);
    this.store.onstay = (yes) => innards.storage_is(yes ? STAYS : MAY_GO);
    const stays = await navigator.storage?.persisted?.().catch(() => false);
    innards.storage_is(this.store.shut ? NOTHING : stays ? STAYS : MAY_GO);
    progress(0.95);
    this.sound.choose(innards.quality());
    this.studio = await innards.Studio.open(
      film, this.services, ...this.size(), this.sound.rate, crew.helpers, mac, demos, webgl,
    );
    crew.onbroken = () => this.collapse();
    if (crew.broken) throw new Error('A thread has stopped.');
    await this.sound.open();
    this.sound.onneed = () => this.turn();
    setInterval(() => this.turn(), 50);
    this.held = new Map();
    this.next = 0; // when to draw again
    this.shown = 0;
    this.channel = new MessageChannel();
    this.channel.port1.onmessage = () => {
      this.queued = false;
      this.turn();
    };
    this.keyboards = new Keyboards(this);
    this.microphone = new Microphone(this);
    this.listen();
    setInterval(() => this.keep(), 1000);
    setInterval(() => this.sound.tell(), 250);
    this.warn();
    this.soon();
  }

  // The storage isn't as it should be.
  warn() {
    const { shut, unread } = this.store;
    if (shut === 'missing') {
      this.studio.complain('This browser keeps nothing here. Download your song before you leave');
    } else if (shut === 'locked') {
      this.studio.complain('The browser can’t read your songs now. They are still there: load the page again. Until then nothing is kept');
    } else if (unread) {
      this.studio.complain('The browser can’t read some of your files now. They are still there: load the page again');
    }
  }

  size() {
    const ratio = devicePixelRatio || 1;
    let all = [film.clientWidth, film.clientHeight].map((n) => Math.round(n * ratio));
    // Off by a pixel at most, but in LibreWolf by the whole ratio.
    if (this.exact?.every((n, i) => Math.abs(n - all[i]) < 3)) all = this.exact;
    // LibreWolf allows 2048 pixels a side, whatever the computer can do.
    const scale = Math.min(this.pace.scale(ratio), (this.most * ratio) / Math.max(...all));
    const [w, h] = all.map((n) => Math.round((n * scale) / ratio));
    if (film.width !== w || film.height !== h) [film.width, film.height] = [w, h];
    return [w, h, scale];
  }

  // Draw soon: something has happened.
  soon() {
    this.next = 0;
    this.ask();
    this.go();
  }

  ask() {
    this.asked ??= requestAnimationFrame(() => {
      this.asked = undefined;
      this.guard(() => this.frame());
    });
  }

  // Have another turn at the work that waits.
  go() {
    if (!this.queued) {
      this.queued = true;
      this.channel.port2.postMessage(0);
    }
  }

  // Sound comes first, then the work beside the interface: more of it the
  // more sound is ready. Also goes on in tabs that nobody sees.
  turn() {
    this.guard(() => {
      const { maker } = this.sound;
      const more = maker.pump();
      const { full } = maker;
      // A little work goes on in any case: it may be what opens a lighter song.
      const later = full < 0.5 && performance.now() - this.worked < 100;
      const busy = later || this.work(full > 0.9 ? 8 : 3, full > 0.9);
      this.store.fetch().then((some) => some && this.go());
      // A song that was just saved is only safe in the storage.
      if (innards.is_unsafe('/songs')) this.keep();
      if (this.studio.is_woken()) this.soon();
      if (more || (busy && full >= 0.5)) this.go();
    });
  }

  work(ms, all) {
    const start = performance.now();
    const busy = innards.work_on(ms, all);
    burn(start, slow);
    this.worked = performance.now();
    this.times.working += this.worked - start;
    return busy;
  }

  // Too much for this device: first try with less, then say it once.
  strain() {
    // Another quality would end a take: the gaps are not on it.
    if (this.sound.maker.behind < 40 || this.strained || this.studio.is_taping()) return;
    if (this.sound.quality === 0 && !this.sound.light) {
      this.sound.admit();
      this.studio.notice('Light sound from now on, to keep up. The settings have the choice');
      return this.reopen();
    }
    this.strained = true;
    this.studio.complain('This song is too much for the browser here. Mute some tracks to hear the rest without gaps');
  }

  // Sound of another quality.
  async reopen() {
    if (this.reopening) return;
    this.reopening = true;
    this.microphone.close();
    await this.sound.close();
    this.sound.choose(innards.quality());
    this.guard(() => this.studio.change_rate(this.sound.rate));
    await this.sound.open();
    this.sound.start();
    this.reopening = false;
    // Safari starts each new one only when somebody touches the page.
    setTimeout(() => {
      if (this.sound.context.state === 'running') return;
      this.studio.notice('Click or tap to go on with the sound');
      this.soon();
    }, 700);
    this.soon();
  }

  frame() {
    if (this.studio.is_dark()) return this.dark();
    const { maker } = this.sound;
    maker.pump();
    this.strain();
    if (innards.quality() !== this.sound.quality) this.reopen();
    const now = seconds();
    // Pictures take what the sound leaves.
    const gap = this.pace.gap(this.studio.is_playing(), maker.share, maker.full);
    if (now + 0.004 < Math.max(this.next, this.shown + gap)) return this.later(gap);
    const start = performance.now();
    this.studio.resize(...this.size());
    if (document.fullscreenEnabled) this.studio.is_full_screen(!!document.fullscreenElement);
    this.studio.can_install(!!offer);
    const wait = this.studio.frame(now, maker.now());
    burn(start, slow);
    this.shown = now;
    this.dress();
    this.note(performance.now() - start);
    this.next = wait === undefined ? Infinity : now + wait;
    this.later(gap);
    this.go();
  }

  later(gap) {
    clearTimeout(this.alarm);
    const wait = Math.max(this.next, this.shown + gap) - seconds();
    if (wait < 0.02) this.ask();
    else if (wait < 1e6) this.alarm = setTimeout(() => this.ask(), wait * 1000 - 8);
  }

  dress() {
    film.style.cursor = this.studio.cursor();
    const full = this.studio.full_screen();
    // Refused when no click or key was just before it; then all stays as it is.
    if (full) document.documentElement.requestFullscreen({ navigationUI: 'hide' }).catch(() => {});
    else if (full === false && document.fullscreenElement) document.exitFullscreen().catch(() => {});
    if (this.studio.install() && offer) {
      // Each offer is good for one question; the browser makes a new one.
      offer.prompt().catch(() => {});
      offer = undefined;
      this.soon();
    }
    this.light(this.studio.stay_awake());
    this.keyboards.wish();
    this.microphone.wish();
    const title = this.studio.title();
    if (title !== undefined) document.title = title === 'innards' ? title : `${title} – innards`;
    const at = this.studio.typing();
    if (at) {
      [typed.style.left, typed.style.top] = [`${at[0]}px`, `${at[1]}px`];
      if (document.activeElement !== typed) typed.focus({ preventScroll: true });
    } else if (document.activeElement === typed && !this.pasting) film.focus({ preventScroll: true });
  }

  // Keep the screen on while somebody watches. The browser lets go of it when
  // the page is hidden, and may refuse, as to save the battery.
  async light(on) {
    if (on === !!this.lamp || !navigator.wakeLock) return;
    if (!on) {
      const lamp = this.lamp;
      this.lamp = undefined;
      return (await lamp)?.release();
    }
    if (document.visibilityState !== 'visible') return;
    this.lamp = navigator.wakeLock.request('screen').catch(() => null);
    const lamp = await this.lamp;
    lamp?.addEventListener('release', () => (this.lamp = undefined));
  }

  note(ms) {
    this.pace.drew(ms / 1000, this.studio.painting());
    const t = this.times;
    t.drawing += ms;
    if (t.frames.push(ms) > 600) t.frames.shift();
    t.slowest = Math.max(t.slowest, ms);
  }

  // Copy what has changed to the storage. What fails is tried again, with
  // pauses, and told once.
  async keep() {
    const { store } = this;
    if (store.busy || performance.now() < store.again) return;
    const before = store.failed;
    let trouble = await store.save();
    for (const all of [false, true]) {
      if (!trouble || !isFull(trouble) || !(await this.versions?.giveWay(all))) continue;
      trouble = await store.save();
      if (all && !trouble) this.studio.notice('Your files took the room that innards needs to start without a network');
    }
    if (trouble && !before) {
      const why = isFull(trouble) ? 'This browser has no more room for your files. Delete songs you don’t need' : `The browser can’t keep your files (${trouble.message})`;
      this.studio.complain(`${why}, and download this one before you leave`);
    } else if (!trouble && before) this.studio.notice('Your files are safe in the browser again');
    if (trouble || before) this.soon();
  }

  // The browser has taken the graphics away, as after trouble with a driver.
  dark() {
    this.studio.keep();
    this.end('The picture is gone', 'This computer’s graphics were restarted. Your work is safe: it will be offered when innards starts again.');
  }

  // A thread has stopped in the middle of its work, and the others wait for
  // it for ever. This one is well, and so is the song.
  collapse() {
    if (this.broken) return;
    this.crew.leave();
    this.guard(() => {
      this.studio.keep();
      this.end('Something went wrong', 'The sound has stopped. Your work is safe: it will be offered when innards starts again.');
    });
  }

  end(title, more, why) {
    this.broken = true;
    this.sound.context.suspend();
    this.store.save();
    stop(title, more, 'Start again', () => location.reload());
    report(why);
  }

  // The program can't go on after a mistake of its own.
  guard(f) {
    if (this.broken) return;
    try {
      f();
    } catch (e) {
      console.error(e);
      this.end('Something went wrong', 'innards has stopped. A copy of your work was made not long ago; it will be offered when you start again.', e);
    }
  }

  // ---- what happens on the page ----

  on(target, names, f, options) {
    for (const n of names.split(' ')) {
      target.addEventListener(n, (e) => this.guard(() => {
        f(e);
        this.soon();
      }), options);
    }
  }

  mods(e) {
    this.studio.mods(e.shiftKey, e.ctrlKey, e.altKey, e.metaKey);
  }

  listen() {
    const s = this.studio;
    this.on(window, 'resize', () => {});
    // WebGPU tells the program itself.
    film.addEventListener('webglcontextlost', () => this.broken || this.dark());
    new ResizeObserver(([e]) => {
      const box = e.devicePixelContentBoxSize?.[0];
      this.exact = box && [box.inlineSize, box.blockSize];
      this.soon();
    }).observe(film);

    // Notches and round corners stay free: the canvas begins beside them.
    const at = (e) => {
      this.mods(e);
      const box = film.getBoundingClientRect();
      s.pointer(e.clientX - box.x, e.clientY - box.y);
    };
    new Fingers(this, film, typed);
    const mouse = (e) => e.isPrimary && !Fingers.is(e);
    this.on(film, 'pointermove', (e) => mouse(e) && at(e));
    this.on(film, 'pointerdown', (e) => {
      if (!mouse(e)) return;
      e.preventDefault();
      this.sound.start();
      if (document.activeElement !== typed) film.focus({ preventScroll: true });
      film.setPointerCapture(e.pointerId);
      at(e);
      s.button(e.button, true);
    });
    this.on(film, 'pointerup pointercancel', (e) => {
      if (!mouse(e)) return;
      at(e);
      s.button(Math.max(0, e.button), false);
    });
    this.on(film, 'pointerleave', (e) => mouse(e) && s.pointer_left());
    this.on(film, 'contextmenu', (e) => e.preventDefault());
    this.on(film, 'wheel', (e) => {
      e.preventDefault();
      // Pinching a trackpad arrives as a wheel with ctrl.
      if (e.ctrlKey && !this.held.has('ControlLeft') && !this.held.has('ControlRight')) return s.pinch(Math.exp(-e.deltaY * 0.01));
      at(e);
      const lines = e.deltaMode === 1;
      const k = lines ? 40 / 3 : e.deltaMode === 2 ? innerHeight : 1;
      s.scroll(-e.deltaX * k, -e.deltaY * k, !lines);
    }, { passive: false });
    // Safari.
    let size = 1;
    this.on(film, 'gesturestart', (e) => (e.preventDefault(), (size = 1)));
    this.on(film, 'gesturechange', (e) => {
      e.preventDefault();
      s.pinch(e.scale / size);
      size = e.scale;
    });

    this.keys();
    this.files();

    this.on(window, 'blur', () => {
      this.held.clear();
      s.focus_lost();
    });
    this.on(document, 'fullscreenchange', () => this.soon());
    this.on(window, 'beforeinstallprompt appinstalled', () => this.soon());
    this.on(document, 'visibilitychange', () => {
      if (document.visibilityState === 'hidden') this.leave();
    });
    this.on(window, 'pagehide', () => this.leave());
    window.addEventListener('beforeunload', (e) => {
      if (this.store.waits || (!this.broken && s.is_dirty())) e.preventDefault();
    });
  }

  leave() {
    this.studio.keep();
    this.store.save();
  }

  keys() {
    const s = this.studio;
    // The browser and the system need these: reload, close, hide, tools.
    // They go by the place of a letter where other scripts are on the keys.
    const letter = (e) => (/^[^\x00-\x7f]$/.test(e.key) && /^Key[A-Z]$/.test(e.code) ? e.code[3] : e.key).toLowerCase();
    const theirs = (e, cmd) => {
      const key = letter(e);
      return /^f(5|11|12)$/.test(key) || (cmd && ('rwqh'.includes(key) || (key === 'm' && !e.shiftKey) || (e.altKey && /^Key[IJU]$/.test(e.code))));
    };
    this.on(window, 'keydown', (e) => {
      this.sound.start();
      this.mods(e);
      if (e.isComposing || e.key === 'Process' || e.keyCode === 229) return;
      const cmd = mac ? e.metaKey : e.ctrlKey;
      if (theirs(e, cmd)) return;
      if (cmd && letter(e) === 'v' && !e.altKey && !e.shiftKey) {
        // The browser shows its clipboard only to a field that is pasted to.
        this.pasting = true;
        typed.focus({ preventScroll: true });
        setTimeout(() => (this.pasting = false), 200);
        return;
      }
      if (e.key === 'Dead' && document.activeElement === typed) return;
      e.preventDefault();
      s.key(e.key, e.code, true, e.repeat);
      this.held.set(e.code, e.key);
    });
    this.on(window, 'keyup', (e) => {
      this.mods(e);
      if (this.held.delete(e.code)) s.key(e.key, e.code, false, false);
      // A Mac doesn't tell when keys are let go while ⌘ is down.
      if (e.key === 'Meta') {
        for (const [code, key] of this.held) s.key(key, code, false, false);
        this.held.clear();
      }
    });
    this.on(window, 'paste', (e) => {
      e.preventDefault();
      this.pasting = false;
      const files = [...(e.clipboardData?.files ?? [])];
      if (files.length) return this.drop(files, innerWidth / 2, innerHeight / 2);
      s.paste(e.clipboardData?.getData('text/plain') ?? '');
    });
    // The field itself can't be seen, so the program draws it. With fingers
    // in use touch.js gets there first.
    this.on(typed, 'compositionupdate', (e) => s.preedit(e.data ?? ''));
    this.on(typed, 'compositionend', (e) => {
      s.preedit('');
      if (e.data) s.text(e.data);
      typed.value = '';
    });
    // Emoji, dictation and keyboards on glass come without keys.
    this.on(typed, 'input', (e) => {
      if (e.isComposing) return;
      if (e.inputType !== 'insertCompositionText' && e.data) s.text(e.data);
      typed.value = '';
    });
  }

  files() {
    const s = this.studio;
    const has = (e) => e.dataTransfer?.types.includes('Files');
    this.on(window, 'dragover', (e) => {
      if (!has(e)) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = 'copy';
      s.pointer(e.clientX, e.clientY);
      s.files_hovering(true);
    });
    this.on(window, 'dragleave', (e) => e.relatedTarget || s.files_hovering(false));
    this.on(window, 'drop', (e) => {
      if (!has(e)) return;
      e.preventDefault();
      s.files_hovering(false);
      // They are only there now, so all entries are taken at once.
      const all = [...e.dataTransfer.items].map((i) => i.webkitGetAsEntry?.() ?? i.getAsFile()).filter(Boolean);
      this.drop(all, e.clientX, e.clientY);
    });
  }

  async drop(all, x, y) {
    const paths = [];
    for (const f of all) paths.push(await this.services.bring(f));
    this.guard(() => this.studio.files_dropped(paths.filter(Boolean), x, y));
    this.soon();
  }
}

// ---- the start ----

async function start() {
  const began = performance.now();
  const lacking = lacks();
  if (lacking) return stop('innards can’t run here', lacking);
  const draw = await drawing();
  if (!(await alone())) {
    return stop('innards is open already', 'It runs in another tab or window of this browser. Two at once would write over each other’s songs.', 'Try again', () => location.reload());
  }
  say('innards', 'Music studio with guts.');
  const memory = options.has('alone') ? undefined : share();
  const versions = new Versions(!!memory, (text) => program.guard(() => (program.studio.notice(text), program.soon())));
  const folder = memory ? './threads' : '.';
  const glue = `${folder}/innards.js`;
  const [module, api, demos] = await Promise.all([
    load(folder),
    import(glue),
    fetch(new URL('demos.txt', import.meta.url)).then((a) => (a.ok ? a.text() : '')),
  ]);
  innards = api;
  await innards.default({ module_or_path: module, memory });
  progress(0.9);
  const crew = await hire(module, memory);
  const program = new Program();
  await program.open({ glue, module, shared: !!memory }, crew, demos, draw);
  progress(1);
  requestAnimationFrame(() => cover.classList.add('gone'));
  film.focus({ preventScroll: true });
  program.times.start = performance.now() - began;
  versions.start(options.has('fresh'));
  // For tests and the curious.
  globalThis.innards = Object.assign(program, { api: innards, versions });
}

start().catch((e) => {
  console.error(e);
  stop('innards couldn’t start', String(e.message ?? e), 'Try again', () => location.reload());
  report(e);
});
