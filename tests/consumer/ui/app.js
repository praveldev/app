// Uses only what a page of an application uses: the global API of Tauri.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const say = (text) => invoke("page.say", { text });

(async () => {
  let arrived;
  const created = new Promise((resolve) => { arrived = resolve; });
  const unlisten = await listen("cats:created", (event) => arrived(event.payload));
  await say("find " + await invoke("cats.find", { id: 1 }));
  await invoke("cats.find", { id: 9 }).catch((e) => say(`missing ${e.statusCode} ${e.message}`));
  await invoke("cats.find", {}).catch((e) => say(`invalid ${e.statusCode}`));
  await invoke("cats.create", { name: "Felix" });
  await say("event " + await created);
  unlisten();
  await say("bytes " + await invoke("cats.photo", new Uint8Array([1, 2, 3])));
  await say("window " + await invoke("page.window"));
  await invoke("page.close");
})().catch((error) => say("error " + JSON.stringify(error)));
