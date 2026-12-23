// Fingers. They are only passed on: what they mean is decided in
// crates/ui/src/ui/touch.rs, where it can be tested. What only a page can do
// is here: getting the keyboard on the screen to come up, keeping what is
// typed in sight above it, and understanding what it says.

// Something has to be in the field, or there is nothing to delete and the
// keyboard says nothing.
const FILLER = '\u200b';
const DOWN = 0;
const MOVED = 1;
const UP = 2;
const CANCELLED = 3;

export class Fingers {
  constructor(program, film, typed) {
    Object.assign(this, { program, film, typed });
    this.on = matchMedia('(pointer: coarse)').matches;
    this.down = new Set();
    this.composed = '';
    this.shift = 0;
    program.studio.fingers(this.on);
    this.points();
    this.words();
    // After every picture it is known where text is being typed.
    const dress = program.dress;
    program.dress = () => {
      dress.call(program);
      this.keepInSight();
    };
    program.on(window.visualViewport ?? window, 'resize scroll', () => this.keepInSight());
  }

  // Pens work like fingers.
  static is(e) {
    return e.pointerType === 'touch' || e.pointerType === 'pen';
  }

  // ---- fingers ----

  points() {
    const { program, film } = this;
    const s = program.studio;
    const tell = (e, what) => {
      const box = film.getBoundingClientRect();
      s.touch(e.pointerId, what, e.clientX - box.x, e.clientY - box.y);
    };
    const listen = (names, f) => program.on(film, names, (e) => Fingers.is(e) && f(e));
    listen('pointerdown', (e) => {
      e.preventDefault();
      this.on = true;
      this.down.add(e.pointerId);
      program.sound.start();
      film.setPointerCapture(e.pointerId);
      program.mods(e);
      tell(e, DOWN);
    });
    listen('pointermove', (e) => this.down.has(e.pointerId) && tell(e, MOVED));
    listen('pointerup', (e) => {
      if (!this.down.delete(e.pointerId)) return;
      // Sound may only begin when a finger is lifted.
      program.sound.start();
      tell(e, UP);
      if (!this.down.size) this.answer();
    });
    listen('pointercancel', (e) => this.down.delete(e.pointerId) && tell(e, CANCELLED));
    program.on(film, 'pointermove', (e) => e.pointerType === 'mouse' && (this.on = false));
  }

  // Draw now: browsers only bring up the keyboard while they still know that
  // it was a finger that chose the field.
  answer() {
    const p = this.program;
    const before = document.activeElement === this.typed;
    for (let i = 0; i < 2 && !p.studio.typing(); i++) {
      [p.next, p.shown] = [0, 0];
      p.frame();
    }
    // Someone has put the keyboard away and wants it back.
    const seen = window.visualViewport;
    const hidden = !seen || seen.height > innerHeight * 0.85;
    if (before && hidden && p.studio.typing()) {
      this.typed.blur();
      this.typed.focus({ preventScroll: true });
    }
  }

  // The keyboard covers the lower half of the page. The picture moves up as
  // far as it takes to see what is typed.
  keepInSight() {
    const at = this.on ? this.program.studio.typing() : undefined;
    const seen = window.visualViewport;
    let shift = 0;
    if (at && seen) {
      const top = this.film.offsetTop;
      const below = top + at[1] + at[3] + 14 - (seen.offsetTop + seen.height);
      shift = Math.max(0, Math.min(below, top + at[1] - seen.offsetTop - 8));
      this.typed.style.top = `${top + at[1] - shift}px`;
    }
    if (shift === this.shift) return;
    this.shift = shift;
    this.film.style.transform = shift ? `translateY(${-shift}px)` : '';
  }

  // ---- words ----

  // Keyboards on glass suggest, correct and complete: what they have in work
  // changes until they are done with it. It is typed at once all the same,
  // and what changes is taken back.
  words() {
    const { program, typed } = this;
    const s = program.studio;
    const press = (key) => [true, false].forEach((down) => s.key(key, key, down, false));
    const change = (to) => {
      const [old, now] = [[...this.composed], [...to]];
      let same = 0;
      while (same < old.length && old[same] === now[same]) same++;
      for (let i = same; i < old.length; i++) press('Backspace');
      if (now.length > same) s.text(now.slice(same).join(''));
      this.composed = to;
    };
    const again = () => {
      typed.value = FILLER;
      typed.setSelectionRange(1, 1);
    };
    // Before the page's own listeners, which are for keys.
    const listen = (name, f) => program.on(window, name, (e) => {
      if (!this.on || e.target !== typed) return;
      e.stopImmediatePropagation();
      f(e);
    }, true);
    listen('compositionstart', () => (this.composed = ''));
    listen('compositionupdate', (e) => change(e.data ?? ''));
    listen('compositionend', (e) => {
      change(e.data ?? '');
      this.composed = '';
      again();
    });
    listen('input', (e) => {
      if (e.isComposing || e.inputType === 'insertCompositionText') return;
      if (e.inputType.startsWith('delete')) press('Backspace');
      else if (e.inputType === 'insertLineBreak') press('Enter');
      else if (e.data) s.text(e.data);
      again();
    });
    program.on(typed, 'focus', () => this.on && again());
  }
}
