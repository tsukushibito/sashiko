// Drive one synchronous draw at a time. The client owns simulation and can
// use a fixed step, interpolation or an absolute animation clock in update().
// draw() polls its own GPU work and returns false when it must try again.
// ready() retires outstanding draws while paused and reports an empty queue.
export class BrowserHost {
  #client;
  #playing;
  #period = 0;
  #previous = null;
  #next = null;
  #dirty = true;
  #retry = false;
  #pending = false;
  #running = false;
  #inside = false;
  #request = null;

  constructor(client, {playing = true, maxFps = null} = {}) {
    this.#client = client;
    this.#playing = playing;
    this.setMaxFps(maxFps);
  }

  // Cap new updates. Explicit repaints, retries and retirement stay responsive.
  setMaxFps(fps) {
    if (fps !== null && (!Number.isInteger(fps) || fps < 1 || fps > 65535))
      throw new RangeError("maxFps must be null or an integer in 1..65535");
    this.#period = fps === null ? 0 : 1000 / fps;
    this.#next = null;
  }

  get playing() { return this.#playing; }

  set playing(value) {
    if (this.#playing === value) return;
    this.#playing = value;
    this.#resetClock();
    this.#schedule();
  }

  // An embedding loop can stop calling frame() when this becomes false.
  get needsFrame() { return this.#playing || this.#dirty || this.#retry || this.#pending; }

  invalidate() {
    this.#dirty = true;
    this.#schedule();
  }

  // Use the browser's clock until stop(). No callback is requested while idle.
  run() {
    if (this.#running) return;
    this.#running = true;
    this.#resetClock();
    document.addEventListener("visibilitychange", this.#visibility);
    this.#schedule();
  }

  // Detach before awaiting reconfiguration, capture or device disposal.
  // The client retains its state and any outstanding GPU submissions.
  stop() {
    this.#resetClock();
    if (!this.#running) return;
    this.#running = false;
    this.#cancel();
    document.removeEventListener("visibilitychange", this.#visibility);
  }

  // External clock, in milliseconds as for requestAnimationFrame. True means
  // a draw was submitted. The external owner decides when to supply the next tick.
  frame(now) {
    if (this.#running) throw new Error("stop the automatic loop before driving a frame");
    if (!Number.isFinite(now)) throw new TypeError("expected a finite frame timestamp");
    return this.#step(now);
  }

  #resetClock() {
    this.#previous = this.#next = null;
  }

  #visibility = () => {
    this.#resetClock();
    if (document.hidden) this.#cancel();
    else this.invalidate();
  };

  #cancel() {
    if (this.#request !== null) cancelAnimationFrame(this.#request);
    this.#request = null;
  }

  #schedule() {
    if (this.#running && this.#request === null && !document.hidden && this.needsFrame)
      this.#request = requestAnimationFrame(this.#tick);
  }

  #tick = now => {
    this.#request = null;
    try {
      this.#step(now);
      this.#schedule();
    } catch (error) {
      this.stop();
      if (!this.#client.error) throw error;
      this.#client.error(error);
    }
  };

  #step(now) {
    if (this.#inside) throw new Error("recursive frame");
    this.#inside = true;
    try {
      // Reuse the current state on a retry. Never consume input twice or
      // queue a burst of simulation ticks after a missed update deadline.
      if (this.#playing && !this.#retry && (this.#next === null || now + 0.1 >= this.#next)) {
        const elapsed = this.#previous === null ? 0 : Math.max(0, now - this.#previous) / 1000;
        this.#previous = now;
        if (this.#period) {
          // Preserve phase across fractional refresh intervals. Reset after a stall.
          const missed = this.#next === null || now >= this.#next + this.#period;
          this.#next = (missed ? now : this.#next) + this.#period;
        }
        this.#dirty = true;
        this.#client.update(elapsed);
      }
      if (this.#dirty || this.#retry) {
        this.#dirty = false; // An invalidation inside draw belongs to the next turn.
        this.#retry = true;
        const submitted = this.#client.draw();
        if (typeof submitted !== "boolean") throw new TypeError("draw() must return a boolean");
        if (!submitted) return false;
        this.#retry = false;
        this.#pending = true;
        return true;
      }
      if (this.#pending) {
        const idle = this.#client.ready();
        if (typeof idle !== "boolean") throw new TypeError("ready() must return a boolean");
        this.#pending = !idle;
      }
      return false;
    } finally {
      this.#inside = false;
    }
  }
}
