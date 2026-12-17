import init, {prepare} from './engine.js';
import {writer} from './output.js';
const fail = e => postMessage({error:String(e)});
onmessage = async ({data}) => {
  try {
    const {memory} = await init();
    const session = prepare();
    const files = [];
    for (const name of ['tone', 'bass', 'pulse', 'pad']) {
      const asset = await (await fetch('audio/'+name+'.json')).text();
      const {mode, file} = JSON.parse(asset);
      if (!/^[0-9a-f]{64}\.flac$/.test(file)) throw new Error('Invalid audio filename');
      const url = 'audio/'+file;
      if (mode === 'resident') {
        session.resident(asset, new Uint8Array(await (await fetch(url)).arrayBuffer()));
      } else {
        session.add(asset);
        const bytes = mode === 'compressed' ? new Uint8Array(await (await fetch(url)).arrayBuffer()) : null;
        files.push({url, bytes});
      }
    }
    const busy = new Set();
    async function pump(file, i) {
      if (busy.has(i)) return;
      busy.add(i);
      try {
        for (;;) {
          const request = session.need(i);
          if (!request) return;
          const [packet, start, size] = request.split(',').map(Number);
          if (file.bytes) {
            session.supply(i, packet, file.bytes.subarray(start, start+size));
            continue;
          }
          const r = await fetch(file.url, {headers:{Range:'bytes='+start+'-'+(start+size-1)}});
          if (r.status !== 206) throw new Error('Streaming requires HTTP byte ranges');
          session.supply(i, packet, new Uint8Array(await r.arrayBuffer()));
        }
      } finally { busy.delete(i); }
    }
    await Promise.all(files.map(pump));
    session.start();
    const fill = writer(data, memory, () => session.render());
    const counts = new Int32Array(data, 0, 8);
    fill();
    Atomics.store(counts, 5, 1);
    postMessage({ready:true});
    // Wake on consumption instead of relying on throttled timers. Keep network
    // callbacks runnable while waiting for the audio worklet.
    for (;;) {
      const consumed = Atomics.load(counts, 0);
      fill();
      Atomics.store(counts, 4, session.underruns());
      files.forEach((file, i) => { if (!busy.has(i) && session.need(i)) pump(file, i).catch(fail); });
      if (Atomics.waitAsync) {
        const wait = Atomics.waitAsync(counts, 0, consumed);
        if (wait.async) await wait.value;
      } else {
        await new Promise(resolve => setTimeout(resolve, 3));
      }
    }
  } catch (e) { fail(e); }
};
