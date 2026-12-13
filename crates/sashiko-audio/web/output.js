// One writer per source. The worklet is the only reader. Counters wrap at 2^32.
export class AudioOutput {
  async connect(worker, sinkId) {
    if (!crossOriginIsolated || !globalThis.SharedArrayBuffer)
      throw new Error('Audio requires COOP same-origin and COEP require-corp');
    this.context = new AudioContext({sampleRate: 48000, latencyHint: 'interactive'});
    await this.context.resume();
    if (sinkId) await this.select(sinkId);
    await this.context.audioWorklet.addModule(new URL('./sink.js', import.meta.url));
    const buffer = new SharedArrayBuffer(32 + 4096 * 2 * 4);
    this.counters = new Int32Array(buffer, 0, 8);
    this.node = new AudioWorkletNode(this.context, 'sashiko', {
      numberOfInputs: 0, outputChannelCount: [2], processorOptions: {buffer}
    });
    this.worker = worker;
    await new Promise((resolve, reject) => {
      worker.onerror = e => reject(new Error(e.message));
      worker.onmessage = ({data}) => {
        if (data.error) {
          this.error = data.error;
          reject(new Error(data.error));
        } else if (data.ready) resolve();
      };
      worker.postMessage(buffer);
    });
    this.node.connect(this.context.destination);
  }
  async select(id) {
    if (!this.context.setSinkId) throw new Error('Output selection unavailable');
    await this.context.setSinkId(id);
  }
  pause() { return this.context.suspend(); }
  resume() { return this.context.resume(); }
  stats() {
    const get = i => Atomics.load(this.counters, i) >>> 0;
    return {frames:get(0), queued:(get(1)-get(0))>>>0, missing:get(2), peak:get(3)/1e6,
            decodeMisses:get(4), state:this.context.state, latency:this.context.baseLatency,
            error:this.error};
  }
  async close() {
    this.worker?.terminate();
    this.node?.disconnect();
    await this.context?.close();
  }
}

// Run in a dedicated worker. Decode/fetch scheduling remains under host control.
export function writer(buffer, memory, render) {
  const counters = new Int32Array(buffer, 0, 8);
  const samples = new Float32Array(buffer, 32);
  let position = 0, view;
  return () => {
    const consumed = Atomics.load(counters, 0) >>> 0;
    while (((position - consumed) >>> 0) < 1536) {
      const ptr = render();
      if (!view || view.buffer !== memory.buffer || view.byteOffset !== ptr)
        view = new Float32Array(memory.buffer, ptr, 256);
      samples.set(view, (position % 4096)*2);
      position = (position + 128) >>> 0;
      Atomics.store(counters, 1, position);
    }
  };
}
