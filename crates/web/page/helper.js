// A second copy of the program beside the page: it makes factory sounds, in
// memory of its own.

let ready;

// Some browsers refuse to promise much.
const MOST = [16384, 8192, 4096];

function memory() {
  for (const maximum of MOST) {
    try {
      return new WebAssembly.Memory({ initial: 512, maximum, shared: true });
    } catch (e) {
      if (maximum === MOST.at(-1)) throw e;
    }
  }
}

async function load({ glue, module, shared }) {
  const api = await import(glue);
  // As much as the largest of them needs.
  await api.default({ module_or_path: module, memory: shared ? memory() : undefined });
  return api;
}

onmessage = async ({ data }) => {
  if (data.module) {
    ready = load(data);
    return;
  }
  try {
    const sound = (await ready).make_sound(data.name);
    postMessage({ name: data.name, sound }, sound ? [sound.buffer] : []);
  } catch (e) {
    // The page only hears of what nobody could have caught. It lets somebody
    // else make the sound then.
    setTimeout(() => { throw e; });
  }
};
