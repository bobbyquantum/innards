// A second copy of the program beside the page: it makes factory sounds, in
// memory of its own.

let ready;

async function load({ glue, module, shared }) {
  const api = await import(glue);
  // As much as the largest of them needs.
  const own = shared ? new WebAssembly.Memory({ initial: 512, maximum: 16384, shared: true }) : undefined;
  await api.default({ module_or_path: module, memory: own });
  return api;
}

onmessage = async ({ data }) => {
  if (data.module) {
    ready = load(data);
    return;
  }
  const sound = (await ready).make_sound(data.name);
  postMessage({ name: data.name, sound }, sound ? [sound.buffer] : []);
};
