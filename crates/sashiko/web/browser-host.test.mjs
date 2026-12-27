import assert from "node:assert/strict";
import test from "node:test";
import { BrowserHost } from "./browser-host.mjs";

// Fake only the browser clock. Start at request ID 0 to catch sentinel bugs.
function clock(t) {
  let next = 0;
  const callbacks = new Map();
  const doc = new EventTarget();
  globalThis.document = doc;
  globalThis.requestAnimationFrame = callback => {
    const id = next++;
    callbacks.set(id, callback);
    return id;
  };
  globalThis.cancelAnimationFrame = id => callbacks.delete(id);
  t.after(() => {
    delete globalThis.document;
    delete globalThis.requestAnimationFrame;
    delete globalThis.cancelAnimationFrame;
  });
  return {
    get count() { return callbacks.size; },
    hide(value) {
      doc.hidden = value;
      doc.dispatchEvent(new Event("visibilitychange"));
    },
    tick(ms) {
      assert.equal(callbacks.size, 1);
      const [[id, callback]] = callbacks;
      callbacks.delete(id);
      callback(ms);
    },
  };
}

test("manual retries keep the update, take the latest edit and allow overlap", () => {
  const elapsed = [], draws = [];
  let occupied = 0, value = 0;
  const host = new BrowserHost({
    update: dt => elapsed.push(dt),
    draw() {
      if (occupied === 2) return false;
      ++occupied;
      draws.push(value);
      return true;
    },
    ready: () => occupied === 0,
  });
  assert.equal(host.frame(0), true);
  assert.equal(host.frame(16), true);
  assert.equal(host.frame(32), false);
  assert.equal(host.frame(48), false);
  value = 5;
  host.invalidate();
  --occupied;
  assert.equal(host.frame(64), true);
  assert.deepEqual(elapsed, [0, 0.016, 0.016]);
  assert.deepEqual(draws, [0, 0, 5]);
  host.playing = false;
  assert.equal(host.frame(80), false);
  assert.equal(host.needsFrame, true);
  occupied = 0;
  host.frame(96);
  assert.equal(host.needsFrame, false);
  host.playing = true;
  host.frame(5000);
  assert.equal(elapsed.at(-1), 0);
});

test("paused automatic host coalesces edits and sleeps only after retirement", t => {
  const raf = clock(t);
  let draws = 0, polls = 0;
  const host = new BrowserHost({
    update: () => assert.fail("paused"),
    draw() {
      if (++draws === 1) host.invalidate();
      return true;
    },
    ready: () => ++polls === 2,
  }, {playing: false});
  host.run();
  host.run();
  host.invalidate();
  host.invalidate();
  assert.throws(() => host.frame(0), /automatic/);
  for (const t of [0, 16, 32, 48]) raf.tick(t);
  assert.deepEqual([draws, polls, raf.count], [2, 2, 0]);
  host.invalidate();
  assert.equal(raf.count, 1);
  host.stop();
  raf.hide(false);
  assert.equal(raf.count, 0);
  assert.equal(host.frame(64), true);
  assert.equal(raf.count, 0);
});

test("hidden and detached time is excluded on resume", t => {
  const raf = clock(t);
  const elapsed = [];
  const host = new BrowserHost({ update: dt => elapsed.push(dt), draw: () => true });
  host.run();
  raf.tick(0);
  raf.tick(10);
  raf.hide(true);
  host.invalidate();
  assert.equal(raf.count, 0);
  raf.hide(false);
  raf.tick(5000);
  host.stop();
  host.run();
  raf.tick(10000);
  host.stop();
  assert.deepEqual(elapsed, [0, 0.01, 0, 0]);
  assert.equal(raf.count, 0);
});

test("transferring the clock cancels request zero and preserves a pending draw", t => {
  const raf = clock(t);
  const updates = [];
  let attempts = 0;
  const host = new BrowserHost({
    update: dt => updates.push(dt),
    draw: () => ++attempts > 1,
    ready: () => true,
  });
  host.run();
  host.stop();
  assert.equal(raf.count, 0);
  assert.equal(host.frame(50), false);
  host.run();
  raf.tick(1000); // Retry the manual draw, without another update.
  raf.tick(1016);
  host.stop();
  assert.equal(host.frame(2000), true);
  assert.deepEqual(updates, [0, 0, 0]);
  assert.equal(attempts, 4);
  assert.equal(raf.count, 0);
});

test("a callback cannot drive a second frame during the same step", () => {
  const host = new BrowserHost({
    update() { assert.throws(() => host.frame(0), /recursive/); },
    draw: () => true,
    ready: () => true,
  });
  assert.equal(host.frame(0), true);
  assert.equal(host.frame(1), true);
});

test("capped updates survive fractional refresh and do not catch up after a stall", () => {
  const updates = [];
  let polls = 0;
  const host = new BrowserHost({
    update: dt => updates.push(dt),
    draw: () => true,
    ready: () => { ++polls; return true; },
  }, {maxFps: 30});
  for (let i = 0; i < 120; ++i) host.frame(Math.round(i * 10000 / 60) / 10);
  assert.deepEqual([updates.length, polls], [60, 60]);
  assert.equal(host.frame(5000), true);
  assert.equal(host.frame(5001), false);
  host.invalidate();
  assert.equal(host.frame(5002), true);
  assert.equal(updates.length, 61);
  host.setMaxFps(null);
  assert.equal(host.frame(5003), true);
  for (const bad of [-1, 0, NaN, 1.5, Infinity, 65536])
    assert.throws(() => host.setMaxFps(bad), RangeError);
  assert.throws(() => host.frame(NaN), TypeError);
});

test("automatic failure detaches before reporting, manual errors propagate", t => {
  const raf = clock(t);
  const failure = Error("lost");
  let received;
  const host = new BrowserHost({
    update() {},
    draw() { throw failure; },
    error(e) { received = e; },
  });
  host.run();
  raf.tick(0);
  assert.equal(received, failure);
  host.invalidate();
  assert.equal(raf.count, 0);
  assert.throws(() => host.frame(1), e => e === failure);
});

test("an asynchronous result cannot stand in for submission or retirement", () => {
  const client = {draw: async () => true, ready: async () => true};
  const host = new BrowserHost(client, {playing: false});
  assert.throws(() => host.frame(0), /draw.*boolean/);
  client.draw = () => true;
  assert.equal(host.frame(1), true);
  assert.throws(() => host.frame(2), /ready.*boolean/);
  assert.equal(host.needsFrame, true);
  client.ready = () => true;
  host.frame(3);
  assert.equal(host.needsFrame, false);
});
