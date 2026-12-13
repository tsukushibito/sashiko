"""Tk client of the persistent audio-studio NDJSON process."""
import json
import os
from pathlib import Path
import subprocess
import tkinter as tk
from tkinter import ttk, filedialog, messagebox

ROOT = Path(__file__).resolve().parents[2]


class Studio:
    def __init__(self, parent, folder, executable):
        self.folder = Path(folder)
        self.proc = subprocess.Popen([str(executable)], text=True, encoding="utf-8",
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.window = w = tk.Toplevel(parent)
        w.title("Sashiko · Audio")
        w.protocol("WM_DELETE_WINDOW", self.close)
        w.bind("<Destroy>", self.on_destroy)
        self.path = None
        self.samples = []
        self.timer = None
        self.zoom = tk.IntVar(w, 1)
        self.position = tk.DoubleVar(w, 0)
        self.loop = tk.BooleanVar(w, True)
        self.status = tk.StringVar(w)
        self.search = tk.StringVar(w)
        self.graph = self.call("graph")
        self.settings = self.folder / "mix.sashiko"
        self.levels = [{} for _ in self.graph]
        if self.settings.exists():
            saved = json.loads(self.settings.read_text(encoding="utf-8"))
            self.call("configure", graph=saved["graph"])
            self.graph, self.levels = saved["graph"], saved["levels"]
        top = ttk.Frame(w, padding=8)
        top.pack(fill="x")
        ttk.Entry(top, textvariable=self.search).pack(side="left")
        self.search.trace_add("write", lambda *_: self.refresh())
        for text, action in [("Reload", self.refresh), ("Play", self.play),
                             ("Stop", lambda: self.call("stop")), ("Save mix", self.save),
                             ("Export WAV", self.export)]:
            ttk.Button(top, text=text, command=lambda f=action: self.safe(f)).pack(side="left")
        ttk.Checkbutton(top, text="Loop", variable=self.loop).pack(side="left")
        row = ttk.Frame(w, padding=6)
        row.pack(fill="x")
        self.assets = tk.Listbox(row, width=24, height=9, exportselection=False)
        self.assets.pack(side="left")
        self.assets.bind("<<ListboxSelect>>", lambda _: self.safe(self.select))
        self.wave = tk.Canvas(row, bg="#17263a", width=680, height=170)
        self.wave.pack(fill="x", expand=True)
        self.wave.bind("<Button-1>", lambda e: self.safe(lambda: self.seek(e)))
        bar = ttk.Frame(w, padding=6)
        bar.pack(fill="x")
        self.values = {}
        for label, value in [("In", 0), ("Out", 0), ("Fade ms", 10)]:
            ttk.Label(bar, text=label).pack(side="left")
            self.values[label] = tk.IntVar(w, value)
            ttk.Entry(bar, width=10, textvariable=self.values[label]).pack(side="left")
        ttk.Button(bar, text="Apply loop", command=lambda: self.safe(self.region)).pack(side="left")
        tk.Scale(bar, from_=1, to=16, label="Zoom", orient="horizontal", variable=self.zoom,
                 command=lambda _: self.draw()).pack(side="left")
        ttk.Scale(bar, from_=0, to=1, variable=self.position,
                  command=lambda _: self.draw()).pack(side="left", fill="x", expand=True)
        self.info = tk.StringVar(w)
        ttk.Label(w, textvariable=self.info).pack(anchor="w")
        self.controls = []
        mixer = ttk.Frame(w, padding=6)
        mixer.pack(fill="x")
        for i, (bus, level) in enumerate(zip(self.graph, self.levels)):
            col = ttk.LabelFrame(mixer, text=bus["name"], padding=4)
            col.grid(row=i // 8, column=i % 8)
            db = tk.DoubleVar(w, level.get("db", 0))
            mute = tk.BooleanVar(w, level.get("mute", False))
            solo = tk.BooleanVar(w, level.get("solo", False))
            tk.Scale(col, from_=12, to=-72, resolution=.5, variable=db, label="dB",
                     command=lambda _: self.safe(self.mix)).pack(side="left")
            meter = ttk.Progressbar(col, orient="vertical", length=90, maximum=1)
            meter.pack(side="left")
            for title, variable in [("Mute", mute), ("Solo", solo)]:
                ttk.Checkbutton(col, text=title, variable=variable,
                                command=lambda: self.safe(self.mix)).pack()
            self.controls.append((db, mute, solo, meter))
        ttk.Label(w, text='Routing and ordered DSP · e.g. "effects": [{"low_pass": 8000}, {"limiter": 0.9}]').pack(anchor="w")
        self.dsp = tk.Text(w, height=6, width=110)
        self.dsp.insert("1.0", json.dumps(self.graph, indent=2))
        self.dsp.pack(fill="x")
        ttk.Button(w, text="Apply routing / DSP and restart preview",
                   command=lambda: self.safe(self.configure)).pack(anchor="w")
        ttk.Label(w, textvariable=self.status, wraplength=860).pack(anchor="w")
        self.refresh()
        self.mix()
        self.update()

    def call(self, op, **params):
        q = dict(op=op, path=str(self.path), **params)
        self.proc.stdin.write(json.dumps(q, allow_nan=False) + "\n")
        self.proc.stdin.flush()
        result = json.loads(self.proc.stdout.readline())
        if "error" in result:
            raise ValueError(result["error"])
        return result["result"]

    def safe(self, action):
        try:
            action()
        except (ValueError, OSError, tk.TclError, KeyError) as exc:
            messagebox.showerror("Audio", str(exc), parent=self.window)

    def refresh(self):
        self.assets.delete(0, "end")
        self.paths = []
        for path in sorted(self.folder.glob("*.json")):
            if self.search.get().casefold() not in path.stem.casefold():
                continue
            try:
                if "packets" not in json.loads(path.read_text(encoding="utf-8")):
                    continue
            except ValueError:
                continue
            self.paths.append(path)
            self.assets.insert("end", path.stem)

    def select(self):
        if not self.assets.curselection():
            return
        self.path = self.paths[self.assets.curselection()[0]]
        self.original = self.path.read_bytes()
        meta = json.loads(self.original)
        self.frames = meta["frames"]
        self.info.set(f'{meta["rate"]} Hz · {meta["channels"]} ch · {meta["bits"]} bit · '
                      f'{meta["mode"]} · {(self.folder / meta["file"]).stat().st_size:,} bytes')
        self.samples = self.call("wave")["wave"]
        a, b = meta["region"] or (0, self.frames)
        self.values["In"].set(a)
        self.values["Out"].set(b)
        self.draw()

    def draw(self):
        if not self.samples:
            return
        self.wave.delete("all")
        self.span = max(2, len(self.samples) // self.zoom.get())
        self.first = int((len(self.samples) - self.span) * self.position.get())
        w = self.wave.winfo_width()
        for i, v in enumerate(self.samples[self.first:self.first + self.span]):
            x = w * i / self.span
            self.wave.create_line(x, 85 - v * 80, x, 85 + v * 80, fill="#64d6be")
        for key in ("In", "Out"):
            x = (self.values[key].get() / self.frames * len(self.samples) - self.first) * w / self.span
            self.wave.create_line(x, 0, x, 170, fill="#ffcb74", width=2)

    def seek(self, event):
        if self.samples:
            fraction = (self.first + event.x * self.span / self.wave.winfo_width()) / len(self.samples)
            self.call("seek", frame=min(self.frames - 1, int(fraction * self.frames)))

    def region(self):
        from scene import edit_lock
        a, b = self.values["In"].get(), self.values["Out"].get()
        if not 0 <= a < b <= self.frames:
            raise ValueError("Invalid loop")
        with edit_lock(self.path):
            if self.path.read_bytes() != self.original:
                raise ValueError("Reload the changed asset")
            meta = json.loads(self.original)
            meta.update(region=[a, b], generation=meta["generation"] + 1)
            temp = self.path.with_suffix(".json.new")
            temp.write_text(json.dumps(meta), encoding="utf-8")
            os.replace(temp, self.path)
        self.select()

    def play(self):
        if self.path:
            self.call("play", loop=self.loop.get(), fade=self.values["Fade ms"].get() * 48)

    def mix(self):
        self.levels = [dict(db=d.get(), mute=m.get(), solo=s.get()) for d, m, s, _ in self.controls]
        self.call("mix", levels=self.levels)

    def configure(self):
        graph = json.loads(self.dsp.get("1.0", "end"))
        if len(graph) != len(self.controls):
            raise ValueError("Retain the current number of channel strips")
        self.call("configure", graph=graph)
        self.graph = graph
        self.mix()
        self.play()

    def save(self):
        self.mix()
        self.settings.write_text(json.dumps(dict(graph=self.graph, levels=self.levels), indent=2), encoding="utf-8")

    def export(self):
        out = filedialog.asksaveasfilename(parent=self.window, defaultextension=".wav")
        if self.path and out:
            self.call("export", out=out)

    def update(self):
        data = self.call("audio")
        for (_, _, _, meter), peak in zip(self.controls, data["peaks"]):
            meter["value"] = peak
        self.status.set(f'{data["stats"]} · callback {data["callback_ns"]/1000:.0f} µs · '
                        f'late {data["late"]} · {data["voices"][:2]}')
        self.timer = self.window.after(100, self.update)

    def on_destroy(self, event):
        if event.widget is self.window:
            if self.timer:
                self.window.after_cancel(self.timer)
            self.proc.stdin.close()
            self.proc.wait(timeout=5)
            self.proc.stdout.close()

    def close(self):
        self.window.destroy()


def show_audio(parent):
    folder = filedialog.askdirectory(parent=parent, title="Cooked audio library")
    if folder:
        exe = "audio-studio.exe" if os.name == "nt" else "audio-studio"
        target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
        try:
            Studio(parent, folder, target / "release" / "examples" / exe)
        except (OSError, ValueError) as err:
            messagebox.showerror("Build audio-studio with output,metrics", str(err), parent=parent)
