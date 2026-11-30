"""Edit the lighting_bake section of a scene cook recipe or render its preview."""

import argparse
import itertools
import json
import math
import os
from pathlib import Path
import subprocess
import tempfile

from PIL import Image, ImageDraw


def save_recipe(path, volumes, previous):
    # Keep authored settings outside this editor's section and detect conflicting edits.
    document = json.loads(path.read_bytes())
    settings = document.setdefault("lighting_bake", {})
    if settings.get("volumes", []) != previous:
        raise ValueError("Quality volumes changed on disk. Reload before saving.")
    settings["volumes"] = volumes
    with tempfile.NamedTemporaryFile(
        mode="w", encoding="utf8", dir=path.parent, delete=False
    ) as file:
        temp = Path(file.name)
        try:
            json.dump(document, file, indent=2, ensure_ascii=False, allow_nan=False)
            file.write("\n")
        except BaseException:
            file.close()
            temp.unlink(missing_ok=True)
            raise
    try:
        os.replace(temp, path)
    finally:
        temp.unlink(missing_ok=True)


def validated(name, lo, hi, multiplier, metric_charts=False):
    if (
        not name.strip()
        or not all(math.isfinite(v) for v in [*lo, *hi, multiplier])
        or not all(a < b for a, b in zip(lo, hi))
        or multiplier < 1
    ):
        raise ValueError(
            "Use a name, ordered finite XYZ bounds, and a density multiplier >= 1."
        )
    box = dict(name=name.strip(), min=lo, max=hi, multiplier=multiplier)
    if metric_charts:
        box["metric_charts"] = True
    return box


def report(args, recipe):
    result = subprocess.run(
        [args.cook, "preview-lighting", args.package, recipe],
        capture_output=True,
        text=True,
    )
    if result.returncode:
        raise ValueError(result.stderr.strip())
    return json.loads(result.stdout)


def project(view, p, size):
    def dot(a, b):
        return sum(x * y for x, y in zip(a, b))

    def cross(a, b):
        return [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]

    def unit(a):
        return [x / math.sqrt(dot(a, a)) for x in a]

    f = unit(view["forward"])
    right = unit(cross(f, view["up"]))
    up = unit(cross(right, f))
    delta = [x - y for x, y in zip(p, view["position"])]
    depth = dot(delta, f)
    if depth < 0.02:
        return None
    scale = size[1] / (
        2 * math.tan(math.radians(view["vertical_fov_degrees"]) / 2) * depth
    )
    x = dot(delta, right) * scale * (-1 if view.get("mirror_x") else 1)
    return size[0] / 2 + x, size[1] / 2 - dot(delta, up) * scale


def map_geometry(plan, height):
    rows = plan["entries"]
    xs = [row[edge][0] for row in rows for edge in ("min", "max")]
    zs = [row[edge][2] for row in rows for edge in ("min", "max")]
    return (
        min(xs),
        min(zs),
        (height - 30) / max(max(xs) - min(xs), max(zs) - min(zs), 1),
    )


def picture(args, capture, plan):
    image = capture.copy()
    draw = ImageDraw.Draw(image)
    scene = json.loads((args.package / "scene.json").read_bytes())
    view = scene["settings"]["views"][args.view]
    for box in plan["volumes"]:
        corners = [
            project(
                view,
                [box["max" if bit else "min"][axis] for axis, bit in enumerate(bits)],
                image.size,
            )
            for bits in itertools.product((0, 1), repeat=3)
        ]
        for i, a in enumerate(corners):
            for axis in (1, 2, 4):
                b = corners[i ^ axis]
                if i & axis == 0 and a and b:
                    draw.line((*a, *b), fill="#ffd166", width=3)

    w, h = image.size
    sheet = Image.new("RGB", (w + h, h + 52), "#162129")
    sheet.paste(image, (0, 0))
    draw = ImageDraw.Draw(sheet)
    rows = plan["entries"]
    xmin, zmin, factor = map_geometry(plan, h)

    def pos(x, z):
        return w + 15 + (x - xmin) * factor, h - 15 - (z - zmin) * factor

    def rect(row):
        return (*pos(row["min"][0], row["max"][2]), *pos(row["max"][0], row["min"][2]))

    def layer(row):
        if row["method"] == "missing":
            return 3
        if row["method"] == "probe":
            return 0
        return 2 if row["multiplier"] > 1 else 1

    for row in sorted(rows, key=layer):
        color = "#648eaf" if row["method"] == "probe" else "#8aba9a"
        if row["method"] == "lightmap" and row["multiplier"] > 1:
            color = "#ffa843"
        if row["method"] == "missing":
            color = "#ff3b68"
        draw.rectangle(rect(row), outline=color)
    for v in plan["volumes"]:
        draw.rectangle(rect(v), outline="#ffdb65", width=2)
    draw.text(
        (12, h + 7),
        "Named view  |  quality volumes in yellow     /     XZ plan  |  green: standard   orange: high   blue: probes   red: missing",
        fill="white",
    )
    budget = plan["budget_bytes"]
    detail = "" if budget is None else f"   /   budget {budget/2**20:.2f} MiB"
    draw.text(
        (12, h + 28),
        f'{plan["surface_pages"]} surface pages    '
        f'{plan["surface_min_bytes"]/2**20:.2f}–{plan["surface_bytes"]/2**20:.2f} MiB estimated{detail}',
        fill=(
            "#ff7280"
            if budget is not None and plan["surface_min_bytes"] > budget
            else "white"
        ),
    )
    return sheet


def editor(args, capture):
    import tkinter as tk
    from tkinter import ttk, messagebox
    from PIL import ImageTk
    import copy

    root = tk.Tk()
    root.title("Sashiko | Lighting bake")
    preview = ttk.Label(root)
    preview.pack()
    controls = ttk.Frame(root)
    controls.pack(fill="x")
    selection = tk.Listbox(controls, height=6, exportselection=False)
    selection.grid(row=0, column=0, rowspan=3)
    fields = [tk.StringVar() for _ in range(8)]
    for col, (title, var) in enumerate(
        zip(
            ("Name", "Min X", "Min Y", "Min Z", "Max X", "Max Y", "Max Z", "Density"),
            fields,
        ),
        1,
    ):
        ttk.Label(controls, text=title).grid(row=0, column=col)
        ttk.Entry(controls, width=14 if col == 1 else 8, textvariable=var).grid(
            row=1, column=col
        )
    metric_charts = tk.BooleanVar()
    ttk.Checkbutton(controls, text="World-scale UV charts", variable=metric_charts).grid(
        row=1, column=9
    )
    volumes = []
    previous = []
    dirty = False
    plan = None
    scale = 1.0
    drag = None

    def render():
        nonlocal plan, scale
        doc = json.loads(args.recipe.read_bytes())
        doc.setdefault("lighting_bake", {})["volumes"] = volumes
        with tempfile.TemporaryDirectory() as tmp:
            file = Path(tmp) / "recipe.json"
            file.write_text(json.dumps(doc), encoding="utf8")
            plan = report(args, file)
        im = picture(args, capture, plan)
        width = im.width
        im.thumbnail((1150, 630))
        scale = im.width / width
        photo = ImageTk.PhotoImage(im)
        preview.configure(image=photo)
        preview.image = photo

    def edit():
        nonlocal dirty
        i = selection.curselection()
        box = validated(
            fields[0].get(),
            [float(f.get()) for f in fields[1:4]],
            [float(f.get()) for f in fields[4:7]],
            float(fields[7].get()),
            metric_charts.get(),
        )
        if any(
            v["name"] == box["name"]
            for j, v in enumerate(volumes)
            if not i or j != i[0]
        ):
            raise ValueError("Volume name already in use")
        index = i[0] if i else len(volumes)
        if i:
            volumes[index] = box
        else:
            volumes.append(box)
        dirty = True
        refresh()
        selection.selection_set(index)
        render()

    def refresh():
        selection.delete(0, "end")
        for v in volumes:
            selection.insert("end", v["name"])

    def fill(v):
        metric_charts.set(v.get("metric_charts", False))
        for f, x in zip(fields, [v["name"], *v["min"], *v["max"], v["multiplier"]]):
            f.set(str(x))

    def map_point(event):
        w, h = capture.size
        x = event.x / scale
        y = event.y / scale
        if x < w or y > h:
            return None
        xmin, zmin, factor = map_geometry(plan, h)
        return xmin + (x - w - 15) / factor, zmin + (h - 15 - y) / factor

    def press(event):
        nonlocal drag
        point = map_point(event)
        if point is None:
            return
        for i in reversed(range(len(volumes))):
            v = volumes[i]
            if all(
                v["min"][axis] <= point[j] <= v["max"][axis]
                for j, axis in enumerate((0, 2))
            ):
                selection.selection_clear(0, "end")
                selection.selection_set(i)
                fill(v)
                drag = (i, point, bool(event.state & 1))
                return

    def release(event):
        nonlocal drag, dirty
        if drag is None:
            return
        i, start, resize = drag
        drag = None
        end = map_point(event)
        if end is None or end == start:
            return
        v = copy.deepcopy(volumes[i])
        for j, axis in enumerate((0, 2)):
            delta = end[j] - start[j]
            v["max"][axis] += delta
            if not resize:
                v["min"][axis] += delta
        volumes[i] = validated(
            v["name"], v["min"], v["max"], v["multiplier"], v.get("metric_charts", False)
        )
        dirty = True
        fill(volumes[i])
        render()

    preview.bind("<ButtonPress-1>", press)
    preview.bind("<ButtonRelease-1>", lambda event: guard(lambda: release(event))())

    def select(_=None):
        if selection.curselection():
            fill(volumes[selection.curselection()[0]])

    def new():
        selection.selection_clear(0, "end")
        view = json.loads((args.package / "scene.json").read_bytes())["settings"][
            "views"
        ][args.view]
        eye = view["position"]
        fill(
            dict(
                name="Volume",
                min=[round(v - 2, 2) for v in eye],
                max=[round(v + 2, 2) for v in eye],
                multiplier=2,
            )
        )

    def remove():
        nonlocal dirty
        if selection.curselection():
            volumes.pop(selection.curselection()[0])
            dirty = True
            refresh()
            new()
            render()

    def reload():
        nonlocal previous, volumes, dirty
        volumes = (
            json.loads(args.recipe.read_bytes())
            .get("lighting_bake", {})
            .get("volumes", [])
        )
        previous = copy.deepcopy(volumes)
        dirty = False
        refresh()
        new()
        render()

    def save():
        nonlocal previous, dirty
        save_recipe(args.recipe, volumes, previous)
        previous = copy.deepcopy(volumes)
        dirty = False

    def guard(call):
        def run():
            try:
                call()
            except (OSError, RuntimeError, ValueError) as e:
                messagebox.showerror("Lighting bake", str(e))

        return run

    selection.bind("<<ListboxSelect>>", select)
    for i, (name, call) in enumerate(
        [
            ("New", new),
            ("Apply", edit),
            ("Remove", remove),
            ("Reload", reload),
            ("Save", save),
        ],
        1,
    ):
        ttk.Button(controls, text=name, command=guard(call)).grid(row=2, column=i)
    ttk.Label(
        controls,
        text="XZ plan: drag to move, Shift-drag to resize. Use fields for height.",
    ).grid(row=3, column=0, columnspan=9)
    root.protocol(
        "WM_DELETE_WINDOW",
        lambda: (
            root.destroy()
            if not dirty
            or messagebox.askyesno("Lighting bake", "Discard unsaved volumes?")
            else None
        ),
    )
    reload()
    root.mainloop()


def main():
    parser = argparse.ArgumentParser()
    for key in ("viewer", "cook", "package", "recipe"):
        parser.add_argument(key, type=Path)
    parser.add_argument("view")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--api", default="vulkan")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        capture = Path(tmp) / "frame.png"
        subprocess.run(
            [
                args.viewer,
                "--api",
                args.api,
                args.package,
                args.view,
                "--capture-1080p",
                capture,
            ],
            check=True,
        )
        with Image.open(capture) as f:
            image = f.convert("RGB")
        image.thumbnail((720, 405), Image.Resampling.LANCZOS)
    if args.output:
        picture(args, image, report(args, args.recipe)).save(args.output)
    else:
        editor(args, image)


if __name__ == "__main__":
    main()
