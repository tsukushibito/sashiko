"""Interactive character studio. The renderer is a persistent local child process."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime
from functools import lru_cache
import json
from math import asin, atan2, cos, exp, radians, sin, tan
from pathlib import Path
import subprocess
import tkinter as tk
from tkinter import ttk

import cv2
import numpy as np
from PIL import Image, ImageTk

from reference import displayed, SIZE


def orbit(shot, dx, dy, pan=False, zoom=0):
    center = np.array(shot["target"], dtype=float)
    offset = shot["eye"] - center
    distance = np.linalg.norm(offset)
    yaw = atan2(offset[0], offset[2])
    pitch = asin(offset[1] / distance)
    if pan:
        right = np.array([cos(yaw), 0, -sin(yaw)])
        up = np.cross(offset / distance, right)
        center += (dy * up - dx * right) * distance * .001
    else:
        yaw -= dx * .007
        pitch = np.clip(pitch + dy * .007, -1.48, 1.48)
    direction = np.array([sin(yaw) * cos(pitch), sin(pitch), cos(yaw) * cos(pitch)])
    eye = center + direction * np.clip(distance * exp(-zoom * .11), .025, 3.6)
    return dict(shot, target=center.tolist(), eye=eye.tolist())


def fixation(pivots, gaze, distance):
    """Converge both eyes on a point in front of the midpoint of their sockets."""
    x, y = map(radians, gaze)
    direction = np.array([tan(x), tan(y) / cos(x), 1.0])
    return (np.mean(pivots, axis=0) + direction * distance).tolist()


@lru_cache(maxsize=1)
def tone_table():
    lut = np.arange(65536, dtype="<u2").view("<f2").astype("f")
    return displayed(np.where(np.isfinite(lut), lut, 0))


def rgb(frame):
    return tone_table()[frame[:, :, :3].view("<u2")]


def compare(a, b, mode, split):
    if mode == "A":
        return rgb(a)
    if mode == "B":
        return rgb(b)
    if mode == "Difference":
        return np.clip(np.abs(rgb(a).astype("i2") - rgb(b)) * 4, 0, 255).astype("uint8")
    cut = int(a.shape[1] * split)
    result = rgb(a)
    result[:, :cut] = rgb(b[:, :cut])
    result[:, cut:cut+1] = (255, 175, 60)
    return result


class Renderer:
    def __init__(self, args):
        self.work = args.work
        self.width = args.width
        self.height = args.width * 9 // 16
        self.process = subprocess.Popen(
            [args.lab, "--assets", self.work / "assets", "--api", args.api,
             "--technique", args.technique, "--output", self.work / "captures",
             "--width", str(args.width), "--preview"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def frame(self, shot):
        self.process.stdin.write((json.dumps(shot) + "\n").encode("ascii"))
        self.process.stdin.flush()
        count = self.width * self.height * 8
        data = self.process.stdout.read(count)
        if len(data) != count:
            raise RuntimeError("Renderer stopped before completing the frame. Check the terminal.")
        return np.frombuffer(data, "<f2").reshape(self.height, self.width, 4)

    def close(self):
        self.process.stdin.close()
        self.process.stdout.close()
        status = self.process.wait(timeout=90)
        if status:
            raise RuntimeError(f"Renderer failed with status {status}")

    @lru_cache(maxsize=2)
    def reference(self, name):
        path = self.work / "nvidia" / (name + ".rgba16f")
        ref = np.fromfile(path, "<f2").reshape(SIZE[1], SIZE[0], 4)
        if (self.width, self.height) == SIZE:
            return ref
        return cv2.resize(ref.astype("f"), (self.width, self.height),
                          interpolation=cv2.INTER_AREA).astype("<f2")

    def render(self, shot, baseline, ref):
        a = self.frame(shot)
        if baseline is None:
            b = a
        elif baseline == "NVIDIA":
            b = self.reference(ref)
        elif baseline == "PBR":
            b = self.frame(dict(shot, name="", variant="pbr"))
        else:
            b = self.frame(dict(shot, name="", variant="skin"))
        return a, b


class Studio:
    def __init__(self, args, root, renderer, executor):
        self.root, self.renderer, self.executor = root, renderer, executor
        self.requested, self.active, self.frames = False, None, None
        self.capture = ""
        self.closing = False
        manifest = json.loads((args.work / "assets/heads.json").read_bytes())
        self.shots = {s["name"]: s for s in manifest["shots"]}
        self.pivots = [manifest["meshes"][eye]["pivot"] for eye in ("eyeL", "eyeR")]
        root.title(f"Sashiko   /   Character rendering lab     {args.api}  ·  {args.technique}")
        toolbar = ttk.Frame(root, padding=8)
        toolbar.pack(side="top", fill="x")
        self.preset = self.select(toolbar, "Camera + key", list(self.shots), 19, self.reset)
        self.variant = self.select(toolbar, "A", ["extended", "skin", "pbr"], 10, self.request)
        self.baseline = self.select(toolbar, "B", ["PBR", "NVIDIA", "Skin"], 9, self.request)
        self.mode = self.select(toolbar, "Show", ["A", "B", "Split", "Difference"], 11, self.request)
        ttk.Button(toolbar, text="Reset", command=self.reset).pack(side="left", padx=5)
        self.save = ttk.Button(toolbar, text="Save A", command=self.snapshot)
        self.save.pack(side="left")
        self.status = tk.StringVar(value="Preparing shaders and loading textures…")
        ttk.Label(root, textvariable=self.status, padding=6).pack(side="bottom", anchor="w")
        controls = ttk.Frame(root, padding=10)
        controls.pack(side="right", fill="y")
        self.sliders = {}
        for label, low, high, initial in [
                ("Key azimuth", -3.14, 3.14, .7), ("Key elevation", -1.56, 1.56, .4),
                ("Key power", 0, 4, 1), ("Ambient", 0, 4, 1),
                ("Gaze X°", -25, 25, 0), ("Gaze Y°", -15, 15, 0), ("Pupil", 0, .85, .5),
                ("Focus distance (m)", .18, 3, .75),
                ("Split", 0, 1, .5)]:
            row = ttk.Frame(controls)
            row.pack(fill="x")
            ttk.Label(row, text=label).pack(side="left")
            value = ttk.Label(row, text=f"{initial:.2f}")
            value.pack(side="right")
            variable = tk.DoubleVar(value=initial)
            callback = self.blend if label == "Split" else self.request
            def refresh(*_, v=variable, field=value, callback=callback):
                field.config(text=f"{v.get():.2f}")
                callback()
            variable.trace_add("write", refresh)
            ttk.Scale(controls, variable=variable, from_=low, to=high, length=186).pack(fill="x")
            self.sliders[label] = variable
        self.converge = tk.BooleanVar(value=False)
        ttk.Checkbutton(controls, text="Converge on target", variable=self.converge,
                        command=self.request).pack(anchor="w")
        self.effects = {}
        for label, key in [("Skin diffusion", "diffusion"), ("Sclera diffusion", "sclera_diffusion"),
                           ("Transmission", "transmission"),
                           ("Second lobe", "dual_lobe"), ("Refraction", "refraction"),
                           ("Eyelid contact", "contact"), ("Mask brows / lashes", "masked")]:
            var = tk.BooleanVar(value=True)
            ttk.Checkbutton(controls, text=label, variable=var, command=self.request).pack(anchor="w")
            self.effects[key] = var
        w = min(renderer.width, root.winfo_screenwidth() - 260)
        self.canvas = tk.Canvas(root, width=w, height=w*9//16, bg="#292929", highlightthickness=0)
        self.canvas.pack(side="left", fill="both", expand=True)
        self.image = self.canvas.create_image(0, 0, anchor="center")
        self.canvas.bind("<Configure>", self.blend)
        for button in (1, 3):
            self.canvas.bind(f"<ButtonPress-{button}>", self.start_drag)
            self.canvas.bind(f"<B{button}-Motion>", self.drag)
        self.canvas.bind("<MouseWheel>", self.zoom)
        self.canvas.bind("<Button-4>", lambda e: self.zoom(e, 1))
        self.canvas.bind("<Button-5>", lambda e: self.zoom(e, -1))
        root.bind("<Control-s>", self.snapshot)
        root.protocol("WM_DELETE_WINDOW", self.close)
        self.reset()
        self.tick()

    @staticmethod
    def select(parent, label, choices, width, callback):
        ttk.Label(parent, text=label).pack(side="left", padx=5)
        box = ttk.Combobox(parent, values=choices, width=width, state="readonly")
        box.pack(side="left")
        box.current(0)
        box.bind("<<ComboboxSelected>>", callback)
        return box

    def reset(self, *_):
        self.shot = dict(self.shots[self.preset.get()], name="")
        self.converge.set(False)
        for var, x in zip(self.sliders.values(), [*self.shot["light"], 1, 0, 0, .5, .75, .5], strict=True):
            var.set(x)
        for key, var in self.effects.items():
            var.set(key != "masked")
        self.request()

    def request(self, *_):
        self.requested = True

    def start_drag(self, event):
        self.anchor = event.x, event.y

    def drag(self, event):
        self.shot = orbit(self.shot, event.x - self.anchor[0], event.y - self.anchor[1],
                          bool(event.state & 0x400))
        self.start_drag(event)
        self.request()

    def zoom(self, event, delta=None):
        self.shot = orbit(self.shot, 0, 0, zoom=event.delta/120 if delta is None else delta)
        self.request()

    def settings(self):
        yaw, pitch, energy, sky, x, y, pupil, distance, _ = [v.get() for v in self.sliders.values()]
        point = fixation(self.pivots, [x, y], distance) if self.converge.get() else None
        return dict(self.shot, name=self.capture, variant=self.variant.get(),
                    light=[yaw, pitch, energy], ambient=sky, gaze=[x, y], pupil=pupil, fixation=point,
                    **{key: v.get() for key, v in self.effects.items()})

    def snapshot(self, *_):
        if not self.capture:
            self.capture = "studio-" + datetime.now().strftime("%Y%m%d-%H%M%S-%f")
            self.save.state(["disabled"])
            self.request()

    def blend(self, *_):
        if self.frames is None:
            return
        frame = compare(*self.frames, self.mode.get(), self.sliders["Split"].get())
        width, height = self.canvas.winfo_width(), self.canvas.winfo_height()
        scale = min(width / frame.shape[1], height / frame.shape[0])
        if scale <= 0:
            return
        if abs(scale - 1) > .001:
            frame = cv2.resize(frame, (max(1, int(frame.shape[1]*scale)),
                                       max(1, int(frame.shape[0]*scale))), interpolation=cv2.INTER_LINEAR)
        self.photo = ImageTk.PhotoImage(Image.fromarray(frame))
        self.canvas.coords(self.image, width//2, height//2)
        self.canvas.itemconfigure(self.image, image=self.photo)

    def tick(self):
        if self.active and self.active.done():
            try:
                self.frames = self.active.result()
                self.blend()
                self.status.set(self.message)
            except Exception as error:
                self.status.set(str(error))
            if self.saving:
                self.save.state(["!disabled"])
            self.active = None
        if self.active is None and self.requested:
            self.requested = False
            shot = self.settings()
            self.saving = bool(self.capture)
            self.message = ("Saved captures/" + self.capture if self.saving else
                            "Left drag: orbit   ·   Right drag: pan   ·   Wheel: zoom   ·   "
                            "Split: B on left   ·   Difference: 4× display RGB")
            baseline = None if self.mode.get() == "A" else self.baseline.get()
            if baseline == "NVIDIA":
                self.message += "   ·   NVIDIA stays at preset " + self.preset.get()
            self.capture = ""
            self.active = self.executor.submit(self.renderer.render, shot, baseline, self.preset.get())
        if self.closing and self.active is None:
            self.root.destroy()
        else:
            self.root.after(12, self.tick)

    def close(self):
        self.closing = True


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("--lab", default="character-rendering-lab")
    parser.add_argument("--width", type=int, default=960)
    parser.add_argument("--api", choices=["vulkan", "d3d12"], default="vulkan")
    parser.add_argument("--technique", choices=["forward", "forward-plus", "visibility-buffer"], default="forward")
    options = parser.parse_args()
    window = tk.Tk()
    host = Renderer(options)
    try:
        with ThreadPoolExecutor(1) as worker:
            Studio(options, window, host, worker)
            window.mainloop()
    finally:
        host.close()
