// Observe the shipping UI. Do not insert a queue wait between animation frames.
// Playwright starts with reduced motion so setup and resizing are already idle.
async ([frames, warmup]) => {
  const button = document.querySelector("#play");
  const canvas = document.querySelector("#painting");
  const time = document.querySelector("#time");
  if (!matchMedia("(prefers-reduced-motion: reduce)").matches || button.disabled ||
      canvas.width !== 1920 || canvas.height !== 1080 || !document.querySelector("#fxaa").checked)
    throw Error("expected the paused 1080p Lab with FXAA");

  const submit = GPUQueue.prototype.submit;
  const gaps = new Float64Array(frames - 1);
  let pending = 0, sent = 0, framesSeen = 0, ticks = 0, first = 0, last = 0;
  let firstTick = 0, moved = false, firstPose = 0;
  GPUQueue.prototype.submit = function (commands) {
    const result = submit.call(this, commands);
    sent = performance.now();
    ++pending;
    return result;
  };
  let raf;
  try {
    await new Promise((resolve, reject) => {
      // Register after the Lab callback on each turn, including the first.
      const observe = () => {
        if (button.disabled || document.hidden || pending > 1)
          return reject(Error("playback stopped, hidden or submitted more than once per tick"));
        ++ticks;
        if (pending) {
          pending = 0;
          const index = framesSeen++ - warmup;
          if (index === 0) {
            firstTick = ticks;
            first = sent;
            firstPose = time.valueAsNumber;
          } else if (index > 0) {
            gaps[index - 1] = sent - last;
            moved ||= time.valueAsNumber !== firstPose;
          }
          last = sent;
          if (index === frames - 1) return resolve();
        }
        if (ticks > (warmup + frames) * 12 + 60)
          return reject(Error("too few Canvas submissions during playback"));
        raf = requestAnimationFrame(observe);
      };
      button.click();
      raf = requestAnimationFrame(observe);
    });
  } finally {
    cancelAnimationFrame(raf);
    GPUQueue.prototype.submit = submit;
    button.click();
  }
  if (!moved || last <= first) throw Error("the Lab animation did not advance");
  gaps.sort();
  const p = q => gaps[Math.ceil(gaps.length * q) - 1];
  const seconds = (last - first) / 1000;
  return {
    frames, warmup, seconds, submissions_per_second: (frames - 1) / seconds,
    raf_per_second: (ticks - firstTick) / seconds, skipped_raf: ticks - firstTick - (frames - 1),
    submission_interval_ms: {p50: p(.50), p95: p(.95), p99: p(.99), max: gaps.at(-1),
                             over_25: gaps.filter(ms => ms > 25).length},
  };
}
