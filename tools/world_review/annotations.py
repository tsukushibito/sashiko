"""Associate image strokes with the exact color, depth and ID table of a shot."""
from collections import Counter
from hashlib import sha256
from itertools import groupby
import json
import math

import numpy as np
from PIL import Image, ImageDraw, ImageFilter


def fingerprint(folder):
    return {name: sha256((folder / name).read_bytes()).hexdigest()
            for name in ("color.png", "selection.bin", "frame.json")}


def paint(size, strokes):
    """Rasterize in source pixels, independent of window DPI and fit-to-view zoom."""
    w, h = size
    mask = Image.new("L", size)
    draw = ImageDraw.Draw(mask)
    if not isinstance(strokes, list) or not strokes:
        raise ValueError("draw a pin, route or area first")
    for stroke in strokes:
        kind = stroke["type"]
        points = [tuple(p) for p in stroke["points"]]
        radius = stroke.get("radius", 10)
        if (not points or not all(len(p) == 2 and all(type(v) is int and 0 <= v < limit
                                   for v, limit in zip(p, size)) for p in points)
                or kind not in ("pin", "path", "brush", "erase")
                or type(radius) is not int or not 1 <= radius <= 256):
            raise ValueError(f"invalid {kind} stroke in {w}x{h}")
        if kind == "pin":
            draw.point(points[-1], fill=255)
            continue
        r = 2 if kind == "path" else radius
        color = 0 if kind == "erase" else 255
        if len(points) > 1:
            draw.line(points, fill=color, width=2*r+1, joint="curve")
        for x, y in (points[0], points[-1]):
            draw.ellipse((x-r, y-r, x+r, y+r), fill=color)
    if mask.getbbox() is None:
        raise ValueError("the painted area is empty")
    return np.array(mask, dtype=bool)


def spans(points):
    """Lossless horizontal spans [z, first x, last x] on the global sample grid."""
    rows = []
    for z, group in groupby(sorted(set(points)), key=lambda point: point[0]):
        for _, x in group:
            if rows and rows[-1][0] == z and rows[-1][2] + 1 == x:
                rows[-1][2] = x
            else:
                rows.append([z, x, x])
    return rows


class Frame:
    def __init__(self, folder, revision, expected=None, masked_kinds=()):
        self.folder = folder
        self.masked_kinds = masked_kinds
        if expected is not None and fingerprint(folder) != expected:
            raise ValueError(f"frame changed after capture: {folder}")
        self.info = json.loads((folder / "frame.json").read_bytes())
        self.view = self.info["viewpoint"]
        w, h = self.view["extent"]
        self.size = w, h
        if (self.info["format"] != 1 or self.info["revision"] != revision
                or self.info["viewport"] != [0, 0, w, h] or not (0 < w <= 8192 and 0 < h <= 8192)
                or (folder / "selection.bin").stat().st_size != w*h*6):
            raise ValueError("frame version, extent or world differs from the request")
        with Image.open(folder / "color.png") as image:
            if image.size != self.size:
                raise ValueError("image viewport changed")
            self.image = image.convert("RGB")
        self.items = self.info["placements"]
        data = np.fromfile(folder / "selection.bin", dtype=[("id", "<u2"), ("z", "<f4")]).reshape(h, w)
        self.labels, self.depth = data["id"], data["z"]
        if (self.labels.max() >= len(self.items)+3 or not np.all((self.depth >= 0) & (self.depth <= 1))
                or len({p["id"] for p in self.items}) != len(self.items)):
            raise ValueError("invalid frame selection map")
        matrix = np.array(self.info["clip_from_world"], dtype=float)
        step = self.info["grid"]["step_m"]
        if (matrix.shape != (4, 4) or not np.isfinite(matrix).all()
                or type(step) is not int or not 1 <= step <= 65535):
            raise ValueError("invalid frame transform or lattice spacing")
        try:
            self.inverse = np.linalg.inv(matrix.T)
        except np.linalg.LinAlgError as e:
            raise ValueError("singular frame transform") from e

    def terrain(self, mask):
        """Unproject pixel centers using the saved top-origin clip transform."""
        y, x = np.where(mask & (self.depth < 1))
        if not x.size:
            raise ValueError("no detailed terrain here; move closer or use an image instruction")
        w, h = self.size
        grid = self.info["grid"]
        step = grid["step_m"]
        # Bound scratch size even for broad, high-resolution paint strokes.
        coords, center, total = set(), np.zeros(3), 0
        low, high = np.full(3, np.inf), np.full(3, -np.inf)
        for start in range(0, len(x), 16384):
            u, v = x[start:start+16384], y[start:start+16384]
            clip = np.stack((2*(u+0.5)/w-1, 2*(v+0.5)/h-1, self.depth[v, u], np.ones(len(u))))
            hom = self.inverse @ clip
            p = hom[:3] / hom[3]
            if not np.isfinite(p).all():
                raise ValueError("invalid capture projection")
            center += p.sum(1)
            total += p.shape[1]
            low, high = np.minimum(low, p.min(1)), np.maximum(high, p.max(1))
            coords.update(map(tuple, np.rint(p[[2, 0]].T/step).astype(int).tolist()))
        return {"kind": "terrain", "center": (center/total).round(3).tolist(),
                "min": low.round(3).tolist(), "max": high.round(3).tolist(),
                "step_m": step, "grid_spans": spans(coords), "pixels": total}

    def select(self, strokes, mode="auto", placement=None):
        mask = paint(self.size, strokes)
        counts = Counter(self.labels[mask].tolist())
        key, count = counts.most_common(1)[0]
        share = count / sum(counts.values())
        ambiguous = share < 0.75 or key == 2
        if key >= 3 and self.items[key-3]["kind"] in self.masked_kinds:
            ambiguous = True
        if mode == "manual":
            key = next((i+3 for i, p in enumerate(self.items) if p["id"] == placement), None)
            if key is None or not np.any(self.labels == key):
                raise ValueError("select a visible, manually placed ID")
        elif mode == "terrain":
            key = 1
        elif mode == "image":
            key = 0
        elif mode != "auto":
            raise ValueError("unknown target mode")

        if key == 1:
            # Automatic choices never extend underneath an occluder. Only an
            # explicit correction may project paint through the foreground.
            selected = mask & ((self.labels == 1) if mode == "auto" else (self.depth < 1))
            target = self.terrain(selected)
        elif key >= 3:
            selected = self.labels == key
            target = {"kind": "manual", "placement": self.items[key-3]}
        else:
            selected = mask
            target = {"kind": "image"}
            if mode == "auto":
                target["reason"] = "read_only_or_distant" if key == 2 else "sky"
        target.update(mode=mode, uncertain=mode == "auto" and ambiguous,
                      visible_share=round(share, 4),
                      manual_candidates=[self.items[i-3]["id"] for i, _ in counts.most_common() if i >= 3])
        return target, self.overlay(strokes, mask, selected)

    def overlay(self, strokes, mask, selected):
        image = self.image.copy()
        painted = Image.fromarray(mask)
        focus = Image.fromarray(selected)
        image.paste((248, 106, 46), mask=painted.convert("L").point(lambda p: p*0.38))
        highlight = focus.convert("L")
        edge = np.array(highlight.filter(ImageFilter.MaxFilter(5))) != np.array(highlight.filter(ImageFilter.MinFilter(5)))
        image.paste((105, 242, 224), mask=highlight.point(lambda p: p*0.28))
        image.paste((116, 255, 230), mask=Image.fromarray(edge))
        draw = ImageDraw.Draw(image)
        for stroke in strokes:
            if stroke["type"] == "pin":
                x, y = stroke["points"][-1]
                if mask[y, x]:
                    for r, color, width in [(11, "#14212c", 5), (11, "#ffbe60", 3), (2, "white", 2)]:
                        draw.ellipse((x-r, y-r, x+r, y+r), outline=color, width=width)
            elif stroke["type"] == "path" and len(stroke["points"]) > 1:
                (a, b), (x, y) = stroke["points"][-2:]
                if mask[y, x]:
                    angle = math.atan2(y-b, x-a)
                    for t in (angle-0.52, angle+0.52):
                        draw.line([(x, y), (x-14*math.cos(t), y-14*math.sin(t))],
                                  fill="#ffbe60", width=4)
        return image
