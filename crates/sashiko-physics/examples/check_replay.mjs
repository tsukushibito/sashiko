// node check_replay.mjs <native physics_replay executable> <physics_replay.wasm>
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";

const [, , native, wasm] = process.argv;
const output = execFileSync(native, { encoding: "utf8" });
const [summary, ...ticks] = output.trim().split(/\r?\n/);
const { instance } = await WebAssembly.instantiate(readFileSync(wasm), {});
const base = instance.exports.sashiko_replay_ticks();
const memory = new DataView(instance.exports.memory.buffer);
assert.equal(ticks.length, Number(/^ticks=(\d+)/.exec(summary)[1]));
for (const [index, nativeTick] of ticks.entries()) {
    const value = memory.getBigUint64(base + 8 * index, true).toString(16).padStart(16, "0");
    assert.equal(`${index + 1} ${value}`, nativeTick, "first divergent tick " + (index + 1));
}
const snapshot = new Uint8Array(instance.exports.memory.buffer,
    instance.exports.sashiko_replay_checkpoint(), instance.exports.sashiko_replay_checkpoint_size());
const resumed = execFileSync(native, ["--resume"], { encoding: "utf8", input: snapshot });
assert.equal(resumed, output, "resuming from WebAssembly changed the native replay");
console.log("native and WebAssembly agree", summary, "checkpoint bytes=" + snapshot.length);
