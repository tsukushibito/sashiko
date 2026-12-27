import init, { WatercolorLab } from "./watercolor_lab.js";
import { BrowserHost } from "./browser-host.mjs";

const byId = id => document.getElementById(id);
const canvas = byId("painting");
const status = byId("status");
const time = byId("time");
const pbr = byId("pbr");
const controls = ["tools", "play", "time", "reset", "save"].map(byId);
const labels = ["影", "希釈", "色相変化", "色むら", "輪郭の揺れ", "にじみ", "縁の濃淡", "紙の歪み", "粒状感", "紙の凹凸"];
const gains = [];
let lab;
let yaw = 0.04, tilt = 0.215, radius = 7.88;
let busy = true, closing = false, drag;
const host = new BrowserHost({
  update(elapsed) {
    time.valueAsNumber = (time.valueAsNumber + Math.min(0.1, elapsed)) % 4;
  },
  draw() {
    pose();
    if (!lab.draw()) return false;
    message("");
    document.documentElement.dataset.painted = "true";
    return true;
  },
  ready: () => lab.ready(),
  error: failure,
}, {playing: !matchMedia("(prefers-reduced-motion: reduce)").matches});

function message(text, failed = false) {
  status.textContent = text;
  status.toggleAttribute("data-error", failed);
  status.hidden = !text;
}

function lock(value) {
  busy = value || closing;
  if (busy) host.stop();
  else host.run();
  for (const control of controls) control.disabled = busy;
  drag = null;
}

function failure(error) {
  console.error(error);
  lock(true);
  message("描画を続けられません。ページを再読み込みしてください。\n" + error.message, true);
}

function redraw() {
  delete document.documentElement.dataset.painted;
  host.invalidate();
}

function pose() {
  lab.pose(time.valueAsNumber, yaw, tilt, radius);
  byId("seconds").value = time.valueAsNumber.toFixed(2) + " s";
}

function play(value) {
  host.playing = value;
  byId("play").textContent = value ? "一時停止" : "再生";
}

function selectView() {
  lab.view(byId("view").selectedIndex, pbr.checked);
  byId("view").disabled = byId("effects").disabled = byId("map").disabled =
    byId("file").disabled = pbr.checked;
  redraw();
}

async function configure() {
  lock(true);
  delete document.documentElement.dataset.painted;
  message("描画を準備しています…");
  const [width, height] = byId("size").value.split(" × ").map(Number);
  try {
    let map;
    const custom = byId("map").value === "custom";
    byId("file").hidden = !custom;
    if (custom) {
      const file = byId("file").files[0];
      if (!file) throw Error("RGBA 形式の PNG を選んでください。");
      map = new Uint8Array(await file.arrayBuffer());
      if (!map.length) throw Error("画像ファイルが空です。");
    } else if (byId("map").value === "none") {
      map = new Uint8Array();
    }
    await lab.configure(width, height, byId("fxaa").checked, map);
    byId("info").textContent = width + " × " + height + " px";
    lock(false);
    selectView();
  } catch (error) {
    // A bad control file must not require a reload. Keep the setup controls usable.
    message(error.message, true);
    byId("tools").disabled = byId("reset").disabled = false;
  }
}

async function save() {
  lock(true);
  try {
    pose();
    const bytes = await lab.capture();
    const url = URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = pbr.checked ? "still-pbr.png" : "still-watercolor.png";
    anchor.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    lock(false);
    redraw();
  } catch (error) {
    failure(error);
  }
}

function installControls() {
  for (const [index, title] of labels.entries()) {
    const label = document.createElement("label");
    const input = document.createElement("input");
    const value = document.createElement("output");
    Object.assign(input, { type: "range", min: 0, max: 2, step: 0.01, value: 1 });
    input.setAttribute("aria-label", title);
    value.value = "1.00";
    input.oninput = () => {
      value.value = input.valueAsNumber.toFixed(2);
      lab.effect(index, input.valueAsNumber);
      redraw();
    };
    label.append(title, input, value);
    byId("effects").append(label);
    gains.push(input);
  }
  byId("compare").hidden = !WatercolorLab.comparison();
  byId("play").onclick = () => play(!host.playing);
  time.oninput = () => { play(false); redraw(); };
  byId("view").onchange = pbr.onchange = selectView;
  for (const id of ["size", "fxaa", "map", "file"])
    byId(id).onchange = () => { operation = configure(); };
  byId("save").onclick = () => { operation = save(); };
  byId("reset").onclick = () => {
    yaw = 0.04;
    tilt = 0.215;
    radius = 7.88;
    time.value = 0;
    pbr.checked = false;
    byId("view").selectedIndex = byId("map").selectedIndex = 0;
    byId("fxaa").checked = true;
    byId("file").value = "";
    for (const input of gains) { input.value = 1; input.oninput(); }
    selectView();
    operation = configure();
  };
  canvas.onpointerdown = event => {
    if (busy || !event.isPrimary) return;
    canvas.setPointerCapture(event.pointerId);
    drag = { x: event.clientX, y: event.clientY, yaw, tilt };
  };
  canvas.onlostpointercapture = () => { drag = null; };
  canvas.onpointermove = event => {
    if (!drag || !event.isPrimary) return;
    yaw = drag.yaw - (event.clientX - drag.x) * 0.006;
    tilt = Math.max(-1.4, Math.min(1.4, drag.tilt + (event.clientY - drag.y) * 0.005));
    redraw();
  };
  canvas.onwheel = event => {
    if (busy) return;
    event.preventDefault();
    radius = Math.max(2, Math.min(17, radius * Math.exp(0.001 * event.deltaY)));
    redraw();
  };
  document.addEventListener("keydown", event => {
    if (busy || event.target !== document.body || event.repeat) return;
    if (event.code === "Space") { event.preventDefault(); play(!host.playing); }
    if (event.code === "KeyR") byId("reset").click();
    if (event.code === "KeyS" && !event.ctrlKey && !event.metaKey) byId("save").click();
  });
}

async function open() {
  if (!navigator.gpu) throw Error("WebGPU 対応のブラウザーで localhost または HTTPS から開いてください。");
  const [, response] = await Promise.all([
    init({ module_or_path: "./watercolor_lab_bg.wasm" }), fetch("./shaders.json"),
  ]);
  if (!response.ok) throw Error("シェーダーを読み込めませんでした。");
  lab = await WatercolorLab.attach(canvas, await response.text());
  installControls();
  play(host.playing);
  await configure();
}

// Async Wasm calls borrow the Lab until their promise settles. Never consume
// it in close() during an outstanding capture, resize or initial attach.
let operation = open().catch(failure);
window.addEventListener("pagehide", event => {
  if (event.persisted || closing) return;
  closing = true;
  lock(true);
  operation.then(() => lab?.close()).catch(console.error);
});
