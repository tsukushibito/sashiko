"""Coordinate the library, transport and editor panels for one audio session."""
from pathlib import Path
import tkinter as tk
from tkinter import filedialog, messagebox, ttk

from . import assets
from .client import Client
from .mixer import Mixer
from .waveform import Waveform


class Studio:
    def __init__(self, parent, folder, executable):
        self.folder = Path(folder)
        self.client = Client(executable)
        self.window = w = tk.Toplevel(parent)
        w.title("Sashiko · Audio")
        w.protocol("WM_DELETE_WINDOW", self.close)
        w.bind("<Destroy>", self.on_destroy)
        self.timer = None
        self.document = None
        self.playing = None
        self.paused = False
        self.loop = tk.BooleanVar(w, True)
        self.watch = tk.BooleanVar(w, True)
        self.search = tk.StringVar(w)
        try:
            self.build(w)
            self.refresh()
            self.mix()
            self.update()
        except Exception:
            w.destroy()
            raise

    def build(self, w):
        saved = assets.load_mix(self.folder)
        if saved is None:
            graph = self.client.call("graph")
            levels = [{} for _ in graph]
        else:
            graph, levels = saved["graph"], saved["levels"]
            self.client.call("configure", graph=graph)
            self.client.call("mix", levels=levels)

        top = ttk.Frame(w, padding=8)
        top.pack(fill="x")
        ttk.Entry(top, textvariable=self.search).pack(side="left")
        self.search.trace_add("write", lambda *_: self.refresh())
        for text, action in [("Import", self.import_audio), ("Reload", self.refresh),
                             ("Play", self.play), ("Pause / resume", self.pause),
                             ("Stop", self.stop), ("Save mix", self.save),
                             ("Export WAV", self.export)]:
            ttk.Button(top, text=text, command=lambda f=action: self.safe(f)).pack(side="left")
        ttk.Checkbutton(top, text="Loop", variable=self.loop).pack(side="left")
        ttk.Checkbutton(top, text="Hot reload", variable=self.watch).pack(side="left")
        row = ttk.Frame(w, padding=6)
        row.pack(fill="x")
        self.assets = tk.Listbox(row, width=24, height=9, exportselection=False)
        self.assets.pack(side="left")
        self.assets.bind("<<ListboxSelect>>", lambda _: self.safe(self.select))
        self.waveform = Waveform(w, row, graph, lambda: self.safe(self.region),
                                 lambda frame: self.safe(lambda: self.seek(frame)))
        self.mixer = Mixer(w, graph, levels, lambda: self.safe(self.mix),
                           lambda: self.safe(self.configure))

    def safe(self, action):
        try:
            action()
        except (ValueError, OSError, tk.TclError, KeyError) as exc:
            messagebox.showerror("Audio", str(exc), parent=self.window)

    def refresh(self):
        self.assets.delete(0, "end")
        self.paths = list(assets.manifests(self.folder, self.search.get()))
        for path in self.paths:
            self.assets.insert("end", path.stem)

    def import_audio(self):
        source = filedialog.askopenfilename(parent=self.window,
            filetypes=[("Audio", "*.wav *.ogg *.opus *.mp3 *.flac")])
        if source:
            path = assets.cook(source, self.folder)
            self.search.set("")
            self.assets.selection_set(self.paths.index(path))
            self.select()

    def select(self):
        if self.assets.curselection():
            self.open_asset(self.paths[self.assets.curselection()[0]])

    def open_asset(self, path):
        document = assets.Document.open(path)
        samples = self.client.call("wave", path=str(path))["wave"]
        self.waveform.show(document, samples)
        self.document = document
        self.last_seen = document.stamp

    def seek(self, frame):
        if frame is not None and self.document and self.playing == self.document.path:
            a, b = self.play_range
            self.client.call("seek", frame=max(0, min(b - a - 1, frame - a)))

    def region(self):
        if self.document:
            self.document.set_loop(*self.waveform.region())
            self.reload()

    def reload(self):
        self.open_asset(self.document.path)
        if self.document.path == self.playing:
            self.play()

    def check_reload(self):
        if not self.document or not self.watch.get():
            return
        try:
            stamp = self.document.path.stat().st_mtime_ns
        except FileNotFoundError:
            return
        if stamp != self.last_seen:
            # Report a broken replacement once and keep watching for the next save.
            self.last_seen = stamp
            self.safe(self.reload)

    def play(self):
        if self.document:
            opts = self.waveform.options()
            self.client.call("play", path=str(self.document.path), loop=self.loop.get(), **opts)
            self.paused = False
            self.playing = self.document.path
            self.play_range = ((opts["edit"]["start"], opts["edit"]["end"])
                               if "edit" in opts else (0, self.waveform.frames))

    def pause(self):
        self.client.call("pause", paused=not self.paused)
        self.paused = not self.paused

    def stop(self):
        self.client.call("stop", fade=max(0, self.waveform.release_frames()))
        self.playing = None

    def mix(self):
        self.client.call("mix", levels=self.mixer.levels())

    def configure(self):
        graph = self.mixer.edited_graph()
        self.client.call("configure", graph=graph)
        self.mixer.set_graph(graph)
        self.waveform.bus.configure(values=[b["name"] for b in graph])
        self.mix()
        self.play()

    def save(self):
        self.mix()
        assets.publish(self.folder / "mix.sashiko",
                       dict(graph=self.mixer.graph, levels=self.mixer.levels()))

    def export(self):
        out = filedialog.asksaveasfilename(parent=self.window, defaultextension=".wav")
        if self.document and out:
            self.client.call("export", path=str(self.document.path), out=out,
                             **self.waveform.options())

    def update(self):
        data = self.client.call("audio")
        if not data["voices"]:
            self.playing = None
        self.mixer.display(data)
        self.check_reload()
        self.timer = self.window.after(100, self.update)

    def on_destroy(self, event):
        if event.widget is self.window:
            if self.timer:
                self.window.after_cancel(self.timer)
            self.client.close()

    def close(self):
        self.window.destroy()
