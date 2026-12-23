// How often to draw, and how finely. The sound comes first: pictures get
// what it leaves, and wait when there is little of it ready.

const SMOOTH = 1 / 60;
const LAZIEST = 1 / 4; // seconds between pictures at worst
const SPARE = 0.15; // of the time, for neither
const FINEST = 2; // pixels per point; more can't be seen on a small screen
const COARSEST = 1.25;
const PAINT = 14; // ms that the graphics may take

export class Pace {
  constructor() {
    this.cost = 0; // seconds that a picture takes, usually
    this.paint = []; // ms the graphics took lately
    this.fine = 1;
  }

  drew(seconds, paint) {
    this.cost += (seconds - this.cost) * 0.1;
    this.paint.push(paint);
    if (this.paint.length < 40) return;
    // Other work of the page delays the news of it, but never all of them.
    const best = this.paint.sort((a, b) => a - b)[4];
    if (best > PAINT) this.fine = Math.max(0.5, this.fine * 0.8);
    this.paint = [];
  }

  // Seconds from one picture to the next. `share` is the part of the time
  // that the sound takes on this thread, `full` how well there is some.
  gap(playing, share, full) {
    if (!playing) return 0;
    const left = Math.max(0.05, 1 - SPARE - share);
    const gap = Math.min(LAZIEST, Math.max(SMOOTH, this.cost / left));
    return full < 0.5 ? Math.max(gap, LAZIEST / 2) : gap;
  }

  // Pixels per point on a screen that has `ratio` of them.
  scale(ratio) {
    const wish = Math.min(ratio, FINEST) * this.fine;
    return Math.min(ratio, Math.max(COARSEST, wish));
  }
}
