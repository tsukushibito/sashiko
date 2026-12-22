"""Offline report graphics. All geometry comes from the saved recording."""

from functools import lru_cache
import math
import os
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
import frame_data as data

PAPER, INK, MUTED, RULE = "#f8f9fa", "#14283d", "#54677c", "#d9e1e8"
BLUE, TEAL, GOLD, ORANGE, RED, VIOLET = "#2464ae", "#087d76", "#a66a0b", "#cc5926", "#bc3246", "#7354a3"
NAMES = {
    "input": "入力",
    "scene": "シーン同期",
    "update": "更新",
    "graph_build": "グラフ構築",
    "compile": "コンパイル",
    "submit": "送信",
    "simulation": "ゲーム進行",
    "forest_lod": "森林 LOD",
    "presentation": "提示処理",
    "present_api": "Present API",
    "poll": "完了確認",
    "test_stall": "試験遅延",
    "yield": "実行権の譲渡",
    "draw": "描画・提示",
    "stream": "配信",
}


@lru_cache(None)
def font(size, bold=False):
    directory = Path(os.getenv("WINDIR", "C:/Windows")) / "Fonts"
    for path in (
        directory / ("meiryob.ttc" if bold else "meiryo.ttc"),
        directory / ("YuGothB.ttc" if bold else "YuGothM.ttc"),
        Path("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
    ):
        if path.exists():
            return ImageFont.truetype(str(path), size)
    raise RuntimeError("A Japanese font is required (Meiryo, Yu Gothic or Noto Sans CJK)")


def gpu_color(name):
    if name.startswith("shadow"):
        return VIOLET
    if name == "scene_opaque":
        return TEAL
    if "depth" in name:
        return BLUE
    if "motion" in name or name.lower().startswith("temporal"):
        return GOLD
    return "#8397aa"


def cpu_label(meta):
    status = meta.get("frame_thread")
    if status and status.get("fallback"):
        return f'{status["requested"]} → {status["applied"]}'
    return meta["cpu"]


class Sheet:
    def __init__(self, folder, title):
        self.image = Image.new("RGB", (1920, 1080), PAPER)
        self.draw = ImageDraw.Draw(self.image)
        self.meta = m = data.read(folder)
        self.stats = s = data.read(folder, "summary.json")
        self.draw.rectangle((0, 0, 1919, 11), fill=TEAL)
        preset = m.get("label", m["preset"])[:28]
        vsync = {True: "ON", False: "OFF", None: "?"}[m["vsync"]]
        policy = (m.get("present_mode") or f"VSync {vsync}").upper()
        if m.get("max_fps"):
            policy += f' / {m["max_fps"]} FPS'
        self.text(68, 56, "SASHIKO    /    FRAME PROFILE", 20, TEAL, True)
        self.text(
            1852,
            56,
            f'{preset}     {m["api"].upper()}     {m["mode"]}     {cpu_label(m)}     {policy}',
            21,
            MUTED,
            False,
            "rm",
        )
        self.text(68, 125, title, 44, INK, True)
        self.line(68, 181, 1852, 181)
        self.line(68, 994, 1852, 994)
        self.text(
            68,
            1033,
            f'{m["commit"][:10]}{" + local" if m["dirty"] else ""}     集計 {s["interval_ms"]["n"]:,} 枚    '
            f'平均 {s["fps"]:.1f} fps    p95 {s["interval_ms"]["p95"]:.2f} ms    p99 {s["interval_ms"]["p99"]:.2f} ms',
            20,
            MUTED,
        )
        self.text(
            1852, 1033, "提示成功の間隔を計測  /  画面への表示完了時刻は未計測", 19, MUTED, False, "rm"
        )

    def text(self, x, y, label, size=22, color=INK, bold=False, anchor="lm"):
        self.draw.text((x, y), str(label), fill=color, font=font(size, bold), anchor=anchor)

    def line(self, x, y, end, bottom, color=RULE, width=2):
        self.draw.line((x, y, end, bottom), fill=color, width=width)

    def legend(self, y, labels):
        x = 68
        for label, color in labels:
            self.draw.rounded_rectangle((x, y - 9, x + 18, y + 9), 4, fill=color)
            self.text(x + 28, y, label, 21)
            x += 59 + self.draw.textlength(label, font=font(21))

    def timeline(self, folder, frame, around):
        if self.meta["mode"] == "baseline":
            raise ValueError("Use overview for baseline or capture in frame mode")
        rows = list(data.rows(folder, frame - around, frame + around))
        chosen = next((r for r in rows if r["frame"] == frame), None)
        if chosen is None:
            raise ValueError("Frame outside recording")
        low, high = rows[0]["start"], rows[-1]["end"]
        ordered = [(row["frame"], d) for row in rows for d in row["submissions"]]
        draws = [d for _, d in ordered]
        samples = [g for d in draws for g in [d["gpu"], d["present"] and d["present"]["gpu"]] if g]
        calibrated = all(g["alignment"] for g in samples)
        if calibrated:
            high = max(high, *(g["alignment"]["start"] + g["ns"] for g in samples))
        x = lambda n: max(320, min(1850, 320 + (n - low) * 1530 / (high - low)))
        t0 = chosen["start"]
        self.text(
            1852,
            128,
            f'{data.ms(chosen["end"]-t0):.2f} ms    /    再試行 {chosen["counters"].get("retries",0):,} 回',
            30,
            INK,
            True,
            "rm",
        )
        self.legend(
            226,
            [
                ("CPU 更新", BLUE),
                ("構築・送信", TEAL),
                ("提示", ORANGE),
                *([("試験遅延", RED)] if any("test_stall" in row["spans"] for row in rows) else []),
                ("影", VIOLET),
                ("深度", BLUE),
                ("不透明", TEAL),
                ("時間処理", GOLD),
                ("その他", "#8397aa"),
            ],
        )
        counters = chosen["counters"]
        if "cpu.update" in counters and "cpu.presented" in counters:
            label = f'論理 CPU    更新 {counters["cpu.update"]}    提示 {counters["cpu.presented"]}'
            if "window.focused" in counters:
                label += "    フォーカスあり" if counters["window.focused"] else "    フォーカスなし"
            self.text(1852, 226, label, 20, MUTED, False, "rm")
        self.draw.rectangle((x(t0), 283, x(chosen["end"]), 832), fill="#e5edf5")
        budget = t0 + 1e9 / 60
        if budget <= high:
            for y in range(375, 831, 15):
                self.line(x(budget), y, x(budget), y + 7, RED, 3)
            self.text(min(1840, x(budget)), 273, "+16.67 ms", 18, RED, True, "mm")
        for i, label in enumerate(
            (
                "フレーム",
                "CPU  /  更新",
                "シーン・LOD",
                "構築・送信",
                "提示呼び出し",
                "GPU  /  描画",
                "GPU  /  提示",
            )
        ):
            y = 333 + i * 76
            self.text(68, y, label, 22, INK, i in (0, 1, 5))
            self.line(320, y + 37, 1850, y + 37)

        def bar(lane, start, end, color, label="", repeated=False):
            a, b, y = x(start), x(end), 333 + lane * 76
            if end <= start:
                return
            self.draw.rectangle(
                (a, y - 17, max(b - 1, a + 1), y + 17),
                fill=color if not repeated else "#f8dfca",
                outline=color,
                width=2,
            )
            if self.draw.textlength(label, font=font(18)) + 14 < b - a:
                self.text((a + b) / 2, y, label, 18, INK if repeated else "white", False, "mm")

        for row in rows:
            a, b = x(row["start"]), x(row["end"])
            self.line(a, 286, a, 829)
            if b - a > 68:
                self.text((a + b) / 2, 333, f'#{row["frame"]}', 20, INK, True, "mm")
            for lane, key, color in (
                (1, "update", BLUE),
                (1, "test_stall", RED),
                (2, "scene", BLUE),
                (2, "forest_lod", TEAL),
                (3, "graph_build", TEAL),
                (3, "compile", VIOLET),
                (3, "submit", BLUE),
                (4, "presentation", ORANGE),
            ):
                if p := row["spans"].get(key):
                    many = p["calls"] > 1
                    caption = f'{p["calls"]:,} 回' if many else NAMES[key]
                    if key != "update" or "test_stall" not in row["spans"]:
                        bar(lane, p["start"], p["end"], color, caption, many)
                    else:
                        bar(lane, p["start"], p["end"], color)
        if calibrated:
            for number, d in ordered:
                graph = d["gpu"]
                pos = graph["alignment"]["start"]
                end = pos + graph["ns"]
                if x(end) - x(pos) > 68:
                    self.text((x(pos) + x(end)) / 2, 686, f"#{number}", 15, MUTED, False, "mm")
                bar(5, pos, end, "#8397aa")
                for name, p in d["passes"]:
                    if "ns" not in p:
                        break
                    bar(5, pos, pos + p["ns"], gpu_color(name), name.removeprefix("scene_"))
                    pos += p["ns"]
                if d["present"]:
                    g = d["present"]["gpu"]
                    pos = g["alignment"]["start"]
                    bar(6, pos, pos + g["ns"], ORANGE)
        else:
            self.text(344, 713, "時刻同期なし    選択フレームの GPU 所要時間のみ下段に表示", 21, MUTED)
        for i in range(7):
            self.text(
                x(low + (high - low) * i / 6),
                862,
                f"{(low-t0+(high-low)*i/6)/1e6:+.1f} ms",
                18,
                MUTED,
                False,
                "mm",
            )
        d = chosen["submissions"][-1]
        elapsed = d["gpu"].get("ns")
        total = f"{elapsed/1e6:.2f} ms" if elapsed is not None else "欠測"
        self.text(
            68,
            918,
            f'#{frame}     GPU 描画 {total}     ドロー {d["draws"]:,} 回     '
            f'提示処理の合計 {chosen["spans"].get("presentation",{}).get("ns",0)/1e6:.2f} ms     '
            f'未分類 {chosen["unclassified_ns"]/1e6:.2f} ms',
            23,
            INK,
            True,
        )
        note = "同期済み" if calibrated else "未同期"
        self.text(
            68,
            961,
            f"{note}    横軸は選択フレーム先頭からの時間。薄い橙は複数試行の最初から最後まで。空白には未計測の処理を含みます。",
            20,
            MUTED,
        )

    def overview(self, folder):
        a = self.meta["warmup"] + 1
        rows = data.durations(folder, a)
        values = [ns / 1e6 for ns, _ in rows]
        gpu_peak = max(((gpu or 0) / 1e6 for _, gpu in rows), default=0)
        peak = max(20, math.ceil(max(max(values), gpu_peak) / 10) * 10)
        x = lambda i: 155 + 1670 * i / max(1, len(rows) - 1)
        y = lambda v: 874 - 570 * v / peak
        self.legend(
            230,
            [("提示間隔", BLUE), *([("GPU 描画", TEAL)] if gpu_peak else []), ("60 fps 予算超過", RED)],
        )
        for i in range(6):
            value = peak * i / 5
            self.line(155, y(value), 1825, y(value))
            self.text(130, y(value), f"{value:.0f} ms", 18, MUTED, False, "rm")
        for n in sorted({round((len(rows) - 1) * i / 5) for i in range(6)}):
            self.text(x(n), 918, f"#{n+a}", 19, MUTED, False, "mm")
        self.line(155, y(1000 / 60), 1825, y(1000 / 60), RED)
        if len(rows) == 1:
            self.draw.ellipse((153, y(values[0]) - 2, 157, y(values[0]) + 2), fill=BLUE)
        else:
            self.draw.line([(x(i), y(v)) for i, v in enumerate(values)], fill=BLUE, width=2)
        for i, (v, (_, g)) in enumerate(zip(values, rows)):
            if v > 1000 / 60:
                self.draw.ellipse((x(i) - 2, y(v) - 2, x(i) + 2, y(v) + 2), fill=RED)
            if g is not None:
                self.draw.ellipse((x(i) - 2, y(g / 1e6) - 2, x(i) + 2, y(g / 1e6) + 2), fill=TEAL)
        self.text(
            1852,
            226,
            f"最大   #{values.index(max(values))+a}   {max(values):.2f} ms",
            24,
            INK,
            True,
            "rm",
        )

    def breakdown(self):
        if not self.stats["cpu_ms"]:
            raise ValueError("Breakdown needs a frame or Tracy recording")
        for x, key, title, color in (
            (68, "cpu_ms", "CPU 区間", BLUE),
            (994, "passes_ms", "GPU パス", TEAL),
        ):
            self.text(x, 240, title, 28, INK, True)
            for i, name in enumerate(("平均", "p95", "p99", "最大")):
                self.text(x + 491 + 111 * i, 240, name, 20, MUTED, False, "rm")
            entries = sorted(self.stats[key].items(), key=lambda item: -item[1]["mean"])[:10]
            for i, (name, stats) in enumerate(entries):
                y = 312 + i * 62
                self.text(x, y, NAMES.get(name, name)[:25], 20)
                self.line(x, y + 22, x + 810, y + 22)
                self.line(
                    x,
                    y + 22,
                    x + 360 * stats["mean"] / max(entries[0][1]["mean"], 1e-6),
                    y + 22,
                    color,
                    5,
                )
                for k, field in enumerate(("mean", "p95", "p99", "max")):
                    self.text(
                        x + 491 + 111 * k,
                        y,
                        f"{stats[field]:.3f}",
                        20,
                        color if not k else INK,
                        not k,
                        "rm",
                    )
        self.text(
            68,
            959,
            "単位は ms。記録のあるフレームで集計。CPU の親区間には子区間の時間も含まれます。",
            21,
            MUTED,
        )

    def compare(self, left, right):
        result = data.compare(left, right)
        self.legend(
            230,
            [(f"変更前   {cpu_label(data.read(left))}", BLUE), (f"変更後   {cpu_label(self.meta)}", TEAL)],
        )
        a, b = [data.read(folder, "summary.json") for folder in (left, right)]
        series = [
            (label, [s["interval_ms"][name] for s in (a, b)])
            for label, name in (
                ("提示間隔・平均", "mean"),
                ("提示間隔・p95", "p95"),
                ("提示間隔・p99", "p99"),
                ("提示間隔・最大", "max"),
            )
        ]
        if a["gpu_ms"] and b["gpu_ms"]:
            series.append(("GPU 描画・平均", [s["gpu_ms"]["mean"] for s in (a, b)]))
        if result.get("cpu_time_ms_per_frame"):
            series.append(("メイン CPU・平均", result["cpu_time_ms_per_frame"]["thread"]))
        peak = max(max(pair) for _, pair in series)
        for i, (label, pair) in enumerate(series):
            y = 312 + i * 102
            self.text(68, y, label, 24, INK, True)
            for j, value in enumerate(pair):
                x = 416 + 1240 * value / peak
                self.draw.rectangle((416, y - 33 + j * 38, x, y - 4 + j * 38), fill=(BLUE, TEAL)[j])
                self.text(x + 13, y - 19 + j * 38, f"{value:.2f} ms", 20)
        changed = ", ".join(result["conditions_changed"])
        self.text(
            68,
            947,
            ("実行条件に差があります    " + changed) if changed else "記録した実行条件が一致",
            22,
            RED if changed else TEAL,
        )
        self.text(1852, 947, "平均 %.1f → %.1f fps" % tuple(result["fps"]), 24, INK, True, "rm")


def render(args):
    name = args.action
    if name == "timeline":
        frame = args.frame if args.frame is not None else data.slow(args.run, 1)[0]["frame"]
        sheet = Sheet(args.run, f"CPU と GPU の時間軸     #{frame}")
        sheet.timeline(args.run, frame, args.around)
        name += f"-{frame}"
    elif name == "compare":
        sheet = Sheet(args.after, "フレーム時間の比較")
        sheet.compare(args.run, args.after)
    elif name == "overview":
        sheet = Sheet(args.run, "フレーム時間の推移")
        sheet.overview(args.run)
    else:
        sheet = Sheet(args.run, "処理時間の内訳")
        sheet.breakdown()
    path = args.output or args.run / (name + ".png")
    if path.suffix.lower() != ".png":
        raise ValueError("Choose a .png output path")
    sheet.image.save(path, format="PNG", compress_level=3)
    return {"png": str(path.resolve()), "size": sheet.image.size}
