"""Channel strips, routing editor and device telemetry."""
import json
import tkinter as tk
from tkinter import ttk


class Mixer:
    def __init__(self, w, graph, levels, mix, apply_graph):
        self.graph = graph
        self.status = tk.StringVar(w)
        self.controls = []
        mixer = ttk.Frame(w, padding=6)
        mixer.pack(fill="x")
        for i, (bus, level) in enumerate(zip(self.graph, levels)):
            col = ttk.LabelFrame(mixer, text=bus["name"], padding=4)
            col.grid(row=i // 8, column=i % 8)
            db = tk.DoubleVar(w, level.get("db", 0))
            mute = tk.BooleanVar(w, level.get("mute", False))
            solo = tk.BooleanVar(w, level.get("solo", False))
            tk.Scale(col, from_=12, to=-72, resolution=.5, variable=db, label="dB",
                     command=lambda _: mix()).pack(side="left")
            meter = ttk.Progressbar(col, orient="vertical", length=90, maximum=1)
            meter.pack(side="left")
            for title, variable in [("Mute", mute), ("Solo", solo)]:
                ttk.Checkbutton(col, text=title, variable=variable,
                                command=mix).pack()
            self.controls.append((db, mute, solo, meter))
        self.strips = mixer.winfo_children()
        ttk.Label(w, text='Routing and ordered DSP · e.g. "effects": [{"low_pass": 8000}, {"limiter": 0.9}]').pack(anchor="w")
        self.dsp = tk.Text(w, height=6, width=110)
        self.dsp.insert("1.0", json.dumps(self.graph, indent=2))
        self.dsp.pack(fill="x")
        ttk.Button(w, text="Apply routing / DSP and restart preview",
                   command=apply_graph).pack(anchor="w")
        ttk.Label(w, textvariable=self.status, wraplength=860).pack(anchor="w")

    def levels(self):
        return [dict(db=d.get(), mute=m.get(), solo=s.get()) for d, m, s, _ in self.controls]

    def edited_graph(self):
        graph = json.loads(self.dsp.get("1.0", "end"))
        if len(graph) != len(self.controls):
            raise ValueError("Retain the current number of channel strips")
        return graph

    def set_graph(self, graph):
        self.graph = graph
        for strip, bus in zip(self.strips, graph):
            strip.configure(text=bus["name"])

    def display(self, data):
        for (_, _, _, meter), peak in zip(self.controls, data["peaks"]):
            meter["value"] = peak
        stats = data["stats"]
        frames = max((v["frame"] for v in data["voices"]), default=0)
        self.status.set(f'{stats["physical"]}/{stats["active"]} voices · frame {frames:,} · '
                        f'{stats["bytes"]/1048576:.2f} MiB · latency {data["latency_frames"]/48:.1f} ms · '
                        f'callback {data["callback_ns"]/1000:.0f} µs · peak {data["max_callback_ns"]/1000:.0f} µs\n'
                        f'late {data["late"]} · underruns {stats["underruns"]} · '
                        f'rejected {stats["rejected"]} · missed starts {stats["missed_starts"]} · '
                        f'free commands {data["commands_free"]}')
