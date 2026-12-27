import init, { WatercolorLab } from "./watercolor_lab.js";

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
let playing = !matchMedia("(prefers-reduced-motion: reduce)").matches;
let busy = true, dirty = true, previous = 0, drag;
let raf = 0;

function message(text, failed = false) {
  status.textContent = text;
  status.toggleAttribute("data-error", failed);
  status.hidden = !text;
}

function lock(value) {
  busy = value;
  for (const control of controls) control.disabled = value;
  drag = null;
  previous = 0;
}

function failure(error) {
  console.error(error);
  lock(true);
  message("描画を続けられません。ページを再読み込みしてください。\n" + error.message, true);
}

function schedule() {
  if (!busy && !raf) raf = requestAnimationFrame(frame);
}

function redraw() {
  delete document.documentElement.dataset.painted;
  dirty = true;
  schedule();
}

function pose() {
  lab.pose(time.valueAsNumber, yaw, tilt, radius);
  byId("seconds").value = time.valueAsNumber.toFixed(2) + " s";
}

function frame(now) {
  raf = 0;
  if (busy) return;
  try {
    if (playing && previous) {
      time.valueAsNumber = (time.valueAsNumber + Math.min(0.1, (now - previous) / 1000)) % 4;
      dirty = true;
    }
    previous = now;
    if (dirty) {
      pose();
      if (lab.draw()) {
        dirty = false;
        message("");
        document.documentElement.dataset.painted = "true";
      }
      // Retry with the latest pose when busy. A paused still also needs a
      // later turn to retire its last submissions.
      schedule();
    } else if (playing || !lab.ready()) schedule();
  } catch (error) {
    failure(error);
  }
}

function play(value) {
  playing = value;
  byId("play").textContent = playing ? "一時停止" : "再生";
  previous = 0;
  schedule();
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
  byId("play").onclick = () => play(!playing);
  time.oninput = () => { play(false); redraw(); };
  byId("view").onchange = pbr.onchange = selectView;
  for (const id of ["size", "fxaa", "map", "file"]) byId(id).onchange = configure;
  byId("save").onclick = save;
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
    configure();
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
    if (event.code === "Space") { event.preventDefault(); play(!playing); }
    if (event.code === "KeyR") byId("reset").click();
    if (event.code === "KeyS" && !event.ctrlKey && !event.metaKey) save();
  });
  document.addEventListener("visibilitychange", () => { previous = 0; redraw(); });
}

async function open() {
  if (!navigator.gpu) throw Error("WebGPU 対応のブラウザーで localhost または HTTPS から開いてください。");
  const [, response] = await Promise.all([
    init({ module_or_path: "./watercolor_lab_bg.wasm" }), fetch("./shaders.json"),
  ]);
  if (!response.ok) throw Error("シェーダーを読み込めませんでした。");
  lab = await WatercolorLab.attach(canvas, await response.text());
  installControls();
  play(playing);
  await configure();
}

window.addEventListener("pagehide", event => {
  if (event.persisted || !lab || busy) return;
  lock(true);
  lab.close().catch(console.error);
});
open().catch(failure);
