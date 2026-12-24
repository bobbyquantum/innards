// MIDI keyboards and controllers, in browsers that have them (Chrome, Edge,
// Firefox). Nobody is asked before they press “Use MIDI keyboards” in the
// settings; after that the page finds them by itself.

const [MISSING, OFF, ON, REFUSED] = [0, 1, 2, 3];

export class Keyboards {
  constructor(page) {
    this.page = page;
    if (!navigator.requestMIDIAccess) return this.say(MISSING);
    this.say(OFF);
    if (page.studio.midi_remembered()) this.again();
  }

  say(what) {
    this.page.guard(() => this.page.studio.midi_is(what));
    this.page.soon();
  }

  // What was allowed before. If the browser would ask, or can't tell whether
  // it would, that waits for the button.
  async again() {
    const p = await navigator.permissions?.query({ name: 'midi' }).catch(() => null);
    if (p?.state === 'granted') this.open();
  }

  // After every frame: has the button been pressed?
  wish() {
    const wish = this.page.studio.midi_wish();
    if (wish) this.open();
    else if (wish === false) this.close();
  }

  async open() {
    try {
      this.access = await navigator.requestMIDIAccess({ sysex: false });
    } catch {
      return this.say(REFUSED);
    }
    this.say(ON);
    this.access.onstatechange = () => this.look();
    this.look();
  }

  close() {
    if (this.access) {
      this.access.onstatechange = null;
      for (const input of this.access.inputs.values()) {
        input.onmidimessage = null;
        input.close().catch(() => {});
      }
    }
    this.access = undefined;
    this.tell([]);
  }

  look() {
    const all = [...this.access.inputs.values()].filter((i) => i.state === 'connected');
    // Listening opens an input.
    for (const input of all) input.onmidimessage ??= (e) => this.hear(input.id, e.data);
    this.tell(all);
  }

  tell(inputs) {
    this.page.guard(() => this.page.studio.midi_ports(inputs.map((i) => i.id), inputs.map((i) => i.name ?? 'MIDI input')));
    this.page.soon();
  }

  hear(id, data) {
    // Clocks tick all the time, and nothing here follows them.
    if (!(data?.[0] < 0xf0)) return;
    this.page.guard(() => this.page.studio.midi_message(id, data));
    this.page.soon();
  }
}
