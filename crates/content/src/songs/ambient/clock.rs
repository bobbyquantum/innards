//! The tide clock: an instrument that writes its own melodies. Hold one key
//! and it plays for as long as you like. Read it from left to right: *when*
//! to strike, *where* to go, *which* note that is, and five strings that
//! take turns. Everything runs on the song position, so the same bar always
//! brings the same notes.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, Sig, View, VoiceMode};

use super::parts::{self, P, dice, hz, pct, secs, semis};

pub fn build() -> Arc<Patch> {
    let mut b = P::new("Tide Clock");
    b.meta(
        "synth",
        "Hold one key and it composes: a clock with a memory decides when, chaos decides where, five strings take turns.",
        0.53,
    );
    b.voice_mode(VoiceMode::poly(2));
    let [strike, note, force] = composer(&mut b);
    let strings = b.instance("five strings", &strings(), &[strike, note, force]);
    let held = b.instance1("held key", &parts::held(0.01, 9.0), &[]);
    let (l, r) = (b.mul(strings[0], held), b.mul(strings[1], held));
    let (l, r) = (b.voice_sum(l), b.voice_sum(r));
    let (l, r) = (b.label(l, "all voices left"), b.label(r, "all voices right"));
    let wake = b.instance("wake", &wake(), &[l, r]);
    let out = b.instance("tone and level", &parts::finish(7000.0), &wake);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section("When", View::Steps, &["pace", "line", "busy", "tide", "drag"], Some("when: the escapement/accents"));
    b.section("Memory", View::Knobs, &["almanac", "memory", "forget"], None);
    b.section("Where", View::Scope, &["swell", "turbulence", "wander", "reach", "register"], Some("where: the sea/chaos"));
    b.section("Which", View::Selector, &["water"], None);
    b.section("Strings", View::Knobs, &["glass", "material", "edge", "ring", "rust", "spread"], None);
    b.section("Held key", View::Knobs, &["arrive", "leave"], None);
    b.section("Wake", View::Space, &["wake", "wake length"], None);
    b.section("Tone", View::Knobs, &["low cut", "brightness", "level"], None);
    b.build()
}

/// The part that writes music: a trigger, a note number and a force.
pub fn composer(b: &mut P) -> [Sig; 3] {
    let when = b.instance("when: the escapement", &when(), &[]);
    let [page, strike, heavy, force] = when[..] else { unreachable!("four outputs") };
    let wish = b.instance1("where: the sea", &sea(), &[page]);
    let note = b.instance1("shore: which note", &parts::shore(), &[wish, heavy]);
    let note = b.instance1("never twice", &never_twice(), &[strike, note, wish]);
    [strike, note, force]
}

/// Steps of the song, a line of so many steps, and a throw of the dice for
/// each of them: heavy steps are likely to sound, light ones seldom.
fn when() -> Arc<Patch> {
    let mut b = P::new("when: the escapement");
    let step = b.instance1("slow hands", &position(), &[]);
    let memory = b.instance("memory", &memory(), &[step]);
    let (page, column) = (memory[0], memory[1]);

    // Accents of the line; redraw them on the faceplate.
    let accents = [1.0, 0.1, 0.45, 0.7, 0.2, 0.85, 0.3, 0.1, 0.75, 0.15, 0.5, 0.05, 0.6, 0.2, 0.35, 0.1];
    let cfg = Config { points: accents.iter().map(|a| [*a, 0.5]).collect(), ..Default::default() };
    let one = b.konst(1.0);
    let accents = b.kernel("accents", "steps", cfg, &[("beats", column), ("rate", one)]).out("value");

    let busy = b.knob(pct("busy", 0.4, "How many steps sound: from a drop now and then to a stream."));
    let tide = b.instance1("tide", &tide(), &[]);
    let busy = b.add(busy, tide);
    let favour = b.scale(accents, 1.4);
    let favour = b.offset(favour, 0.25);
    let chance = b.mul(busy, favour);
    let chance = b.label(chance, "chance");
    let throw = dice(&mut b, "strike dice", page, 5.0).out("unipolar");
    let lucky = b.gt(chance, throw);
    let tick = b.instance1("new step?", &new_step(), &[step]);
    let gate = b.voice_gate();
    let strike = b.mul(tick, lucky);
    let strike = b.mul(strike, gate);
    let strike = b.label(strike, "strike");

    let limit = b.konst(0.55);
    let heavy = b.gt(accents, limit);
    let heavy = b.label(heavy, "heavy?");
    let touch = dice(&mut b, "touch dice", page, 5.0).out("unipolar");
    let touch = b.scale(touch, 0.3);
    let weight = b.scale(accents, 0.35);
    let force = b.sum(&[touch, weight]);
    let force = b.offset(force, 0.28);
    let force = b.label(force, "force");
    b.output("page", page);
    b.output("strike", strike);
    b.output("heavy", heavy);
    b.output("force", force);
    b.build()
}

/// Steps since the start of the song, dragged about a little: the tide
/// pulls at the hands.
fn position() -> Arc<Patch> {
    let mut b = P::new("slow hands");
    let beat = b.beat();
    let drag = b.knob(pct("drag", 0.4, "How far the clock runs ahead and falls behind."));
    let slow = b.scale(beat, 1.0 / 7.0);
    let sway = dice(&mut b, "sway", slow, 6.0).first();
    let sway = b.mul(sway, drag);
    let sway = b.scale(sway, 0.8);
    let beat = b.add(beat, sway);
    let pace = b.knob(ParamSpec::choice("pace", 1, &["quarters", "eighths", "triplets", "sixteenths"]).doc("The step of the clock."));
    let rate = pick(&mut b, pace, &[1.0, 2.0, 3.0, 4.0]);
    let steps = b.mul(beat, rate);
    b.output("steps", steps);
    b.build()
}

fn pick(b: &mut P, choice: Sig, values: &[f32]) -> Sig {
    let mut out = b.konst(values[0]);
    for (k, v) in values.iter().enumerate().skip(1) {
        let from = b.konst(k as f32 - 0.5);
        let on = b.gt(choice, from);
        let v = b.konst(*v);
        out = b.select(on, v, out);
    }
    out
}

/// Turns the endless count of steps into a place in a book: the same page is
/// read again and again before the next is turned. Dice that are given the
/// same place fall the same way, so a line comes back; `forget` makes them
/// look elsewhere now and then.
fn memory() -> Arc<Patch> {
    let mut b = P::new("memory");
    let step = b.input("step");
    let line = b.knob(ParamSpec::new("line", 11.0, 3.0, 16.0).steps().doc("Steps in a line of melody. Odd numbers never settle on the bar."));
    let returns = b.knob(ParamSpec::new("memory", 3.0, 1.0, 12.0).steps().doc("How many times a line comes back before a new one is written."));
    let almanac = b.knob(ParamSpec::new("almanac", 1.0, 0.0, 99.0).steps().doc("Another number, another book of melodies."));
    let forget = b.knob(pct("forget", 0.06, "How often a remembered note is changed on its way back."));
    let lines = b.div(step, line);
    let nth = b.floor(lines);
    let nth = b.label(nth, "line number");
    let begun = b.mul(nth, line);
    let column = b.sub(step, begun);
    let column = b.label(column, "column");
    let page = b.div(nth, returns);
    let page = b.floor(page);
    let page = b.label(page, "page");
    // Pages lie 16 steps apart, books a thousand.
    let (row, book) = (b.scale(page, 16.0), b.scale(almanac, 1000.0));
    let read = b.sum(&[book, row, column]);
    let now = b.scale(nth, 16.0);
    let now = b.add(now, column);
    let slip = dice(&mut b, "slip dice", now, 5.0).out("unipolar");
    let slips = b.gt(forget, slip);
    let elsewhere = b.offset(now, 500.5);
    let elsewhere = b.floor(elsewhere);
    let elsewhere = b.add(book, elsewhere);
    let read = b.select(slips, elsewhere, read);
    b.output("page", read);
    b.output("column", column);
    b.build()
}

/// 1 for one sample whenever the count passes a whole number. A step back by
/// one is only the tide tugging and doesn't count twice; a long way back is
/// the song starting over.
fn new_step() -> Arc<Patch> {
    let mut b = P::new("new step?");
    let step = b.input("step");
    let whole = b.floor(step);
    let (last, back) = b.feedback("highest so far");
    let tick = b.gt(whole, last);
    let behind = b.sub(last, whole);
    let far = b.konst(2.5);
    let again = b.gt(behind, far);
    let highest = b.max(whole, last);
    let next = b.select(again, whole, highest);
    b.close(back, next);
    b.output("tick", tick);
    b.build()
}

/// Half a minute of ebb, half a minute of flow.
fn tide() -> Arc<Patch> {
    let mut b = P::new("tide");
    let beat = b.beat();
    let slow = b.scale(beat, 1.0 / 53.0);
    let turn = b.sin2pi(slow);
    let depth = b.knob(pct("tide", 0.2, "Lets the clock grow talkative and fall silent again, about once a minute."));
    let depth = b.scale(depth, 0.4);
    let out = b.mul(turn, depth);
    b.output("tide", out);
    b.build()
}

/// A slow strange attractor carries the melody up and down; the page of the
/// almanac draws the line on top of it.
fn sea() -> Arc<Patch> {
    let mut b = P::new("where: the sea");
    let page = b.input("page");
    let swell = b.knob(hz("swell", 0.035, 0.01, 1.0, "How fast the sea heaves under the melody."));
    let wild = b.knob(pct("turbulence", 0.6, "Even swell to unforeseeable weather."));
    let sea = b.kernel("chaos", "chaos", parts::mode(0), &[("hz", swell), ("chaos", wild)]).out("x");
    let wander = b.knob(semis("wander", 2.5, 0.0, 24.0, "How far the sea carries the melody."));
    let carried = b.mul(sea, wander);
    let carried = b.scale(carried, 1.5);

    let slow = b.scale(page, 1.0 / 2.6);
    let line = dice(&mut b, "line", slow, 6.0).first();
    let leap = dice(&mut b, "leaps", page, 5.0).first();
    let (a, c) = (b.scale(line, 0.85), b.scale(leap, 0.35));
    let line = b.add(a, c);
    let reach = b.knob(semis("reach", 8.0, 0.0, 24.0, "How wide the melody itself is drawn."));
    let line = b.mul(line, reach);

    let key = b.voice_note();
    let register = b.knob(semis("register", 0.0, -36.0, 36.0, "Moves the middle of the melody away from the held key."));
    let wish = b.sum(&[key, register, carried, line]);
    let wish = b.label(wish, "wish");
    let (lo, hi) = (b.konst(33.0), b.konst(98.0));
    let wish = b.clamp(wish, lo, hi);
    b.output("wish", wish);
    b.build()
}

/// A note that would only repeat the last one is played an octave away,
/// towards the middle of the line and never down into the mud.
fn never_twice() -> Arc<Patch> {
    let mut b = P::new("never twice");
    let (strike, note, wish) = (b.input("strike"), b.input("note"), b.input("wish"));
    let (last, back) = b.feedback("last note");
    let apart = b.sub(note, last);
    let apart = b.abs(apart);
    let half = b.konst(0.5);
    let same = b.gt(half, apart);
    let same = b.label(same, "same again?");
    let below = b.gt(wish, note);
    let floor = b.konst(52.0);
    let deep = b.gt(floor, note);
    let below = b.max(below, deep);
    let (up, down) = (b.konst(12.0), b.konst(-12.0));
    let octave = b.select(below, up, down);
    let away = b.add(note, octave);
    let out = b.select(same, away, note);
    let kept = b.kernel("struck", "s&h", Config::default(), &[("in", out), ("trig", strike)]).out("held");
    b.close(back, kept);
    b.output("note", out);
    b.build()
}

const SEATS: [(&str, f32); 5] = [("first string", -0.55), ("second string", 0.6), ("third string", 0.0), ("fourth string", -0.95), ("fifth string", 0.9)];

/// Each strike goes to the next string, so that the last ones ring on.
fn strings() -> Arc<Patch> {
    let mut b = P::new("five strings");
    let (strike, note, force) = (b.input("strike"), b.input("note"), b.input("force"));
    let count = b.instance1("whose turn", &whose_turn(), &[strike]);
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for (k, (name, at)) in SEATS.iter().enumerate() {
        let near = b.offset(count, -(k as f32));
        let near = b.abs(near);
        let half = b.konst(0.5);
        let mine = b.gt(half, near);
        let turn = b.mul(strike, mine);
        let s = b.instance(name, &string(*at), &[turn, note, force]);
        left.push(s[0]);
        right.push(s[1]);
    }
    let (l, r) = (b.sum(&left), b.sum(&right));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

/// Counts strikes: 0, 1, 2, 3, 4, 0 …
fn whose_turn() -> Arc<Patch> {
    let mut b = P::new("whose turn");
    let strike = b.input("strike");
    let (last, back) = b.feedback("last");
    let next = b.add(last, strike);
    let (end, start) = (b.konst(SEATS.len() as f32 - 0.5), b.konst(0.0));
    let over = b.gt(next, end);
    let next = b.select(over, start, next);
    b.close(back, next);
    b.output("turn", next);
    b.build()
}

/// One string: remembers its note, and is wire, glass or both.
fn string(at: f32) -> Arc<Patch> {
    let mut b = P::new("string");
    let (turn, note, force) = (b.input("turn"), b.input("note"), b.input("force"));
    let c = Config::default;
    let note = b.kernel("its note", "s&h", c(), &[("in", note), ("trig", turn)]).out("held");
    let force = b.kernel("its force", "s&h", c(), &[("in", force), ("trig", turn)]).out("held");
    let hz = b.instance1("pitch", &parts::to_hz(), &[note]);
    let ring = b.knob(secs("ring", 7.0, 0.3, 20.0, "How long a struck string sounds."));
    let edge = b.knob(pct("edge", 0.55, "Thumb and yarn, or fingernail and steel."));
    let scratch = b.instance1("rust", &rust(), &[turn, hz]);
    let (stiff, soft) = (b.konst(0.22), b.konst(0.28));
    let wire = b
        .kernel("wire", "string", parts::mode(3), &[("hz", hz), ("trig", turn), ("velocity", force), ("in", scratch), ("hardness", edge), ("decay", ring), ("damping", soft), ("stiffness", stiff)])
        .first();
    let wire = b.tanh(wire);
    let wire = b.label(wire, "strained");
    let seated = b.instance("seat", &parts::seat(at), &[wire]);
    let material = b.knob(ParamSpec::new("material", 4.0, 1.0, 7.0).doc("What the glass is made of: kalimba 1, vibraphone 2, steel 3, glass 4, bowl 5, church bell 6, gong 7."));
    let glass = b.kernel("glass", "modal", c(), &[("hz", hz), ("trig", turn), ("velocity", force), ("model", material), ("hardness", edge), ("decay", ring), ("damping", soft)]);
    let amount = b.knob(pct("glass", 0.35, "From plucked wire to struck glass."));
    let l = b.mix(seated[0], glass.out("left"), amount);
    let r = b.mix(seated[1], glass.out("right"), amount);
    b.output("left", l);
    b.output("right", r);
    b.build()
}

/// Audio-rate chaos that scrapes along the string while it fades: at first
/// only a rasp, turned up it keeps the string howling.
fn rust() -> Arc<Patch> {
    let mut b = P::new("rust");
    let (turn, hz) = (b.input("turn"), b.input("hz"));
    let amount = b.knob(pct("rust", 0.0, "Chaos scrapes along the strings: a rasp, then a howl."));
    let wild = b.konst(0.75);
    let grit = b.kernel("grit", "chaos", parts::mode(3), &[("hz", hz), ("chaos", wild)]).out("x");
    let (attack, hold, decay) = (b.konst(0.6), b.konst(0.4), b.konst(3.5));
    let env = b.kernel("scrape", "ahd", Config::default(), &[("trig", turn), ("attack", attack), ("hold", hold), ("decay", decay)]).first();
    let loud = b.mul(amount, amount);
    let x = b.mul(grit, env);
    let x = b.mul(x, loud);
    // A string sums up everything that pushes it in time: a little is a lot.
    let x = b.scale(x, 0.05);
    b.output("out", x);
    b.build()
}

/// Echoes in the time of the song.
fn wake() -> Arc<Patch> {
    let mut b = P::new("wake");
    let (l, r) = (b.input("left"), b.input("right"));
    let tempo = b.tempo();
    let sixty = b.konst(60.0);
    let beat = b.div(sixty, tempo);
    let (tl, tr) = (b.scale(beat, 1.5), b.scale(beat, 1.0));
    let mix = b.knob(pct("wake", 0.3, "What each note leaves behind on the water."));
    let mix = b.scale(mix, 0.7);
    let back = b.knob(pct("wake length", 0.55, "How long the wake takes to close."));
    let back = b.scale(back, 0.85);
    let (low, high, wow) = (b.konst(250.0), b.konst(3200.0), b.konst(0.35));
    let e = b.kernel(
        "echo",
        "echo",
        Config::default(),
        &[("left", l), ("right", r), ("time l", tl), ("time r", tr), ("feedback", back), ("low cut", low), ("high cut", high), ("wow", wow), ("mix", mix)],
    );
    b.output("left", e.out("left"));
    b.output("right", e.out("right"));
    b.build()
}
