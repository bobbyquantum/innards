// A second copy of the program beside the page: it makes factory sounds.

import init, { make_sound } from './innards.js';

let ready;

onmessage = async ({ data }) => {
  if (data.module) {
    ready = init({ module_or_path: data.module });
    return;
  }
  await ready;
  const sound = make_sound(data.name);
  postMessage({ name: data.name, sound }, sound ? [sound.buffer] : []);
};
