// Drive the packaged host from an embedding loop with the real Wasm renderer.
async lab => {
  const {BrowserHost} = await import("./browser-host.mjs");
  const canvas = document.querySelector("canvas");
  const width = canvas.width;
  let updates = 0, accepted = 0;
  const host = new BrowserHost({
    update() { lab.pose(++updates / 4, 0.04, 0.215, 7.88); },
    draw() {
      if (!lab.draw()) return false;
      ++accepted;
      return true;
    },
    ready: () => lab.ready(),
  });
  canvas.width = 0;
  if (host.frame(0) || !lab.ready()) throw Error("zero extent consumed a frame");
  canvas.width = width + 1;
  let rejected = false;
  try {
    host.frame(16);
  } catch (error) {
    if (!/matching.*RGBA8/.test(error.message)) throw error;
    rejected = true;
  }
  if (!rejected || !lab.ready()) throw Error("rejected draw consumed a slot");
  canvas.width = width;
  // A single browser turn cannot dispatch a GPU completion callback.
  if (!host.frame(32) || !host.frame(48) || host.frame(64) || host.frame(80))
    throw Error("unexpected Canvas capacity after recovery");
  if (updates !== 3 || accepted !== 2) throw Error("an update was repeated on retry");
  host.playing = false;
  for (let i = 0; host.needsFrame && i < 240; ++i) {
    await new Promise(requestAnimationFrame);
    host.frame(96 + i * 16);
  }
  if (updates !== 3 || accepted !== 3 || host.needsFrame || !lab.ready())
    throw Error("a paused host must finish the pending draw and retire it");
  lab.pose(0, 0.04, 0.215, 7.88);
}
