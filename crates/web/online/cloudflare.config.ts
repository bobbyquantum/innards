// Puts the page online: build it with `cargo web`, then, in this folder,
// `cf deploy ../../../dist`. There is no code on the server, only files.
export default {
  worker: {
    name: "innards",
    compatibilityDate: "2026-12-01",
    domains: ["innards.quantum.observer"],
    workersDev: false,
    previewUrls: false,
  },
};
