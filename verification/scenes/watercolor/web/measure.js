// Evaluated by the test driver only. The shipping site has no API interception.
async ([frames, warmup]) => {
  const {default: init, WatercolorLab} = await import("./watercolor_lab.js");
  const {memory} = await init();
  const request = GPUAdapter.prototype.requestDevice;
  let queue;
  GPUAdapter.prototype.requestDevice = async function (...args) {
    const device = await request.apply(this, args);
    queue = device.queue;
    return device;
  };

  const shaders = await (await fetch("./shaders.json")).text();
  const lab = await WatercolorLab.attach(document.querySelector("canvas"), shaders);
  GPUAdapter.prototype.requestDevice = request;
  if (!queue) throw Error("WebGPU queue not observed");
  const profiling = typeof lab.begin_heap === "function";
  const calls = {};
  if (profiling) {
    const surfaces = new WeakSet();
    const count = name => { calls[name] = (calls[name] ?? 0) + 1; };
    function watch(type, name) {
      const method = type.prototype[name];
      if (!method) return;
      type.prototype[name] = function (...args) {
        const result = method.apply(this, args);
        if (name === "getCurrentTexture") surfaces.add(result);
        if (name === "createView" && surfaces.has(this)) count("canvasView");
        else count(type.name + "." + name);
        return result;
      };
    }
    watch(GPUCanvasContext, "getCurrentTexture");
    watch(GPUTexture, "createView");
    watch(GPUTexture, "destroy");
    watch(GPUBuffer, "destroy");
    watch(GPUQueue, "submit");
    for (const name of Object.getOwnPropertyNames(GPUDevice.prototype)) {
      if (name.startsWith("create")) watch(GPUDevice, name);
    }
  }
  const submit = [], completion = [], interval = [];
  let last = 0;
  const summarize = samples => {
    samples.sort((a, b) => a - b);
    const percentile = p => samples[Math.ceil(samples.length * p / 100) - 1];
    return {n: samples.length, p50: percentile(50), p95: percentile(95),
            p99: percentile(99), max: samples.at(-1),
            over_16_67: samples.filter(ms => ms > 16.67).length};
  };
  const configure = async (width, height, fxaa) => {
    const start = performance.now();
    await lab.configure(width, height, fxaa);
    await queue.onSubmittedWorkDone();
    return performance.now() - start;
  };
  try {
    const setup_ms = await configure(1920, 1080, true);
    const frame = async (index, measured) => {
      await new Promise(requestAnimationFrame);
      const start = performance.now();
      lab.pose((index % 240) / 60, 0.04, 0.215, 7.88);
      if (!lab.draw()) throw Error("missed Canvas submission");
      const sent = performance.now();
      await queue.onSubmittedWorkDone();
      // wgpu dispatches its completion handlers via spawn_local. They can
      // run a few microtasks after the queue's own Promise has resolved.
      for (let turn = 0; !lab.ready(); ++turn) {
        if (turn === 16) throw Error("frame did not retire after queue completion");
        await Promise.resolve();
      }
      await Promise.resolve();
      const end = performance.now();
      if (measured) {
        submit.push(sent - start);
        completion.push(end - start);
        if (last) interval.push(start - last);
        last = start;
      }
    };
    for (let i = 0; i < warmup; ++i) await frame(i, false);
    for (const k in calls) delete calls[k];
    const before = memory.buffer.byteLength;
    if (profiling) lab.begin_heap();
    for (let i = 0; i < frames; ++i) await frame(i, true);
    const after = memory.buffer.byteLength;
    const heap = profiling ? JSON.parse(lab.end_heap()) : null;
    const resources = profiling ? {...calls} : null;
    if (profiling && (calls["GPUCanvasContext.getCurrentTexture"] !== frames ||
                      calls.canvasView !== frames || !calls["GPUQueue.submit"] ||
                      !calls["GPUDevice.createCommandEncoder"])) {
      throw Error("WebGPU resource observations incomplete: " + JSON.stringify(calls));
    }
    const resize_ms = await configure(801, 451, false);
    await frame(0, false);
    const restore_ms = await configure(1920, 1080, true);
    await frame(0, false);
    return {frames, warmup, setup_ms, resize_ms, restore_ms,
            submit_ms: summarize(submit), completion_ms: summarize(completion),
            interval_ms: summarize(interval), wasm_bytes: [before, after], heap, resources};
  } finally {
    await lab.close();
  }
}
