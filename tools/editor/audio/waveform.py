"""Waveform view and range, tempo and pitch controls, in source frames."""
import tkinter as tk
from tkinter import ttk


class Waveform:
    def __init__(self, w, row, graph, apply_loop, seek):
        self.samples = []
        self.zoom = tk.IntVar(w, 1)
        self.position = tk.DoubleVar(w, 0)
        self.trim = tk.BooleanVar(w, False)
        self.wave = tk.Canvas(row, bg="#17263a", width=680, height=170)
        self.wave.pack(fill="x", expand=True)
        self.wave.bind("<Button-1>", lambda event: seek(self.frame_at(event.x)))
        bar = ttk.Frame(w, padding=6)
        bar.pack(fill="x")
        self.values = {}
        for label, value in [("In", 0), ("Out", 0), ("Fade in ms", 10), ("Fade out ms", 10)]:
            ttk.Label(bar, text=label).pack(side="left")
            self.values[label] = tk.IntVar(w, value)
            ttk.Entry(bar, width=10, textvariable=self.values[label]).pack(side="left")
        ttk.Button(bar, text="Apply loop", command=apply_loop).pack(side="left")
        ttk.Checkbutton(bar, text="Trim to range", variable=self.trim).pack(side="left")
        bar = ttk.Frame(w, padding=6)
        bar.pack(fill="x")
        self.bus = ttk.Combobox(bar, state="readonly", values=[b["name"] for b in graph])
        self.bus.current(1)
        self.bus.pack(side="left")
        for label, start, end, step, value in [("Speed", .5, 2, .05, 1), ("Pitch (st)", -12, 12, .5, 0)]:
            ttk.Label(bar, text=label).pack(side="left")
            self.values[label] = tk.DoubleVar(w, value)
            ttk.Spinbox(bar, from_=start, to=end, increment=step, width=6,
                        textvariable=self.values[label]).pack(side="left")
        tk.Scale(bar, from_=1, to=16, label="Zoom", orient="horizontal", variable=self.zoom,
                 command=lambda _: self.draw()).pack(side="left")
        ttk.Scale(bar, from_=0, to=1, variable=self.position,
                  command=lambda _: self.draw()).pack(side="left", fill="x", expand=True)
        self.info = tk.StringVar(w)
        ttk.Label(w, textvariable=self.info).pack(anchor="w")

    def show(self, document, samples):
        self.samples = samples
        meta = document.meta
        size = (document.path.parent / meta["file"]).stat().st_size
        self.frames = meta["frames"]
        self.info.set(f'{meta["rate"]} Hz · {meta["channels"]} ch · {meta["bits"]} bit · '
                      f'{meta["mode"]} · {size:,} bytes')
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

    def frame_at(self, x):
        if not self.samples:
            return None
        fraction = (self.first + x * self.span / self.wave.winfo_width()) / len(self.samples)
        return int(fraction * self.frames)

    def region(self):
        return self.values["In"].get(), self.values["Out"].get()

    def release_frames(self):
        return self.values["Fade out ms"].get() * 48

    def options(self):
        fade = self.values["Fade in ms"].get() * 48
        release = self.release_frames()
        if min(fade, release) < 0:
            raise ValueError("Expected non-negative fades")
        options = dict(speed=self.values["Speed"].get(), pitch=self.values["Pitch (st)"].get(),
                       bus=self.bus.current(), fade=fade)
        if self.trim.get():
            options.update(edit=dict(start=self.values["In"].get(), end=self.values["Out"].get(),
                                     fade_in=fade, fade_out=release), fade=0)
        return options
