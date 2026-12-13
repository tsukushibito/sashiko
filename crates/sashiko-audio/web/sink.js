class SashikoSink extends AudioWorkletProcessor {
  constructor({processorOptions: {buffer}}) {
    super();
    this.samples = new Float32Array(buffer, 32);
    this.state = new Int32Array(buffer, 0, 8);
    this.read = 0;
  }
  process(_, outputs) {
    const out = outputs[0];
    if (!Atomics.load(this.state, 5)) return true;
    const available = (Atomics.load(this.state, 1) - this.read) >>> 0;
    const count = Math.min(available, out[0].length);
    let peak = 0;
    for (let i=0; i<count; i++) {
      const index = ((this.read + i) % 4096) * 2;
      out[0][i] = this.samples[index];
      out[1][i] = this.samples[index + 1];
      peak = Math.max(peak, Math.abs(out[0][i]), Math.abs(out[1][i]));
    }
    // Output arrays are initially silent, so a shortage affects only the missing tail.
    if (count < out[0].length) Atomics.add(this.state, 2, out[0].length - count);
    this.read = (this.read + count) >>> 0;
    Atomics.store(this.state, 0, this.read);
    Atomics.notify(this.state, 0, 1);
    if (peak*1e6 > Atomics.load(this.state, 3)) Atomics.store(this.state, 3, peak*1e6);
    return true;
  }
}
registerProcessor('sashiko', SashikoSink);
