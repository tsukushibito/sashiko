"""Fit an immutable shot to the viewport without changing source-pixel strokes."""
import tkinter as tk
from PIL import Image, ImageChops, ImageEnhance, ImageTk


class Board(tk.Canvas):
    def __init__(self, parent, changed):
        super().__init__(parent, bg="#0e1319", highlightthickness=0, cursor="crosshair",
                         width=640, height=360)
        self.changed = changed
        self.photo = self.overlay = self.pair = self.current = None
        self.tool = "pin"
        self.radius = 18
        self.strokes = []
        self.mode = "original"
        self.annotations = tk.BooleanVar(value=True)
        self.split = .5
        self.drawing = self.editing = False
        self.bind("<Configure>", lambda _: self.redraw())
        self.bind("<ButtonPress-1>", self.start)
        self.bind("<B1-Motion>", self.drag)
        self.bind("<ButtonRelease-1>", self.finish)
        self.bind("<Motion>", self.hover)
        self.bind("<Leave>", lambda _: self.delete("cursor"))
        self.bind("<Control-z>", lambda _: self.undo())

    def load(self, frame, strokes, editing):
        self.photo = frame
        self.overlay = self.pair = None
        self.mode = "original"
        self.strokes = list(strokes)
        self.drawing = False
        self.editing = editing
        self.redraw()

    def undo(self):
        if self.editing and self.strokes:
            self.strokes.pop()
            self.drawing = False
            self.changed()

    def clear(self):
        if self.editing:
            self.strokes = []
            self.drawing = False
            self.changed()

    def images(self, folder):
        with Image.open(folder / "before.png") as a, Image.open(folder / "after.png") as b:
            if a.size != self.photo.size or b.size != self.photo.size:
                raise ValueError("comparison viewport mismatch")
            self.pair = a.convert("RGB"), b.convert("RGB")
        self.show("split")

    def show(self, mode):
        self.mode = mode
        self.redraw()

    def content(self):
        original = self.photo.image
        if self.mode == "original" or self.pair is None:
            return self.overlay if self.annotations.get() and self.overlay else original
        before, after = self.pair
        if self.mode == "difference":
            delta = ImageChops.difference(before, after).convert("L")
            layer = ImageEnhance.Brightness(before.convert("L").convert("RGB")).enhance(.5)
            layer.paste("#ff9e43", mask=delta.point(lambda n: min(255, max(0, n-3)*6)))
        elif self.mode == "split":
            edge = round(self.split * before.width)
            layer = after.copy()
            layer.paste(before.crop((0, 0, edge, after.height)))
        else:
            layer = (before if self.mode == "before" else after).copy()
        if self.annotations.get() and self.overlay:
            # Transfer only the annotation contribution, never old scenery.
            plus = ImageChops.subtract(self.overlay, original)
            minus = ImageChops.subtract(original, self.overlay)
            layer = ImageChops.subtract(ImageChops.add(layer, plus), minus)
        return layer

    def redraw(self):
        self.delete("all")
        w, h = self.winfo_width(), self.winfo_height()
        if not self.photo:
            self.create_text(w/2, h/2, text="3D ビューアーで最初の視点を撮影", fill="#93aabc",
                             font=("Yu Gothic UI", -17))
            return
        image = self.content()
        self.scale = min(max(w, 1)/image.width, max(h, 1)/image.height)
        width, height = (max(1, round(n*self.scale)) for n in image.size)
        self.origin = x, y = (w-width)//2, (h-height)//2
        self.current = ImageTk.PhotoImage(image.resize((width, height), Image.Resampling.BILINEAR))
        self.create_image(x, y, anchor="nw", image=self.current)
        self.configure(cursor="sb_h_double_arrow" if self.mode == "split" else
                       "crosshair" if self.editing else "arrow")
        if self.mode == "split":
            cx = x+round(width*self.split)
            self.create_line(cx, y, cx, y+height, fill="white", width=2)
            cy = y+height//2
            self.create_oval(cx-15, cy-15, cx+15, cy+15, fill="#18222b", outline="white", width=2)
            self.create_text(cx, cy, text="↔", fill="white", font=("Segoe UI", -20, "bold"))
            self.tag_text(x+13, y+14, "変更前")
            self.tag_text(x+width-89, y+14, "変更後", "#147d70")
        elif self.mode != "original":
            self.tag_text(x+13, y+14, {"before": "変更前", "after": "変更後",
                                       "difference": "差分"}[self.mode])

    def tag_text(self, x, y, text, color="#18222b"):
        self.create_rectangle(x, y, x+76, y+29, fill=color, outline="")
        self.create_text(x+38, y+14, text=text, fill="white", font=("Yu Gothic UI", -14, "bold"))

    def point(self, event):
        if self.photo is None:
            return None
        x, y = self.origin
        if event.x < x or event.y < y:
            return None
        u, v = int((event.x-x)/self.scale), int((event.y-y)/self.scale)
        return [u, v] if u < self.photo.size[0] and v < self.photo.size[1] else None

    def hover(self, e):
        self.delete("cursor")
        if self.editing and self.point(e) and self.tool in ("brush", "erase"):
            r = self.radius*self.scale
            self.create_oval(e.x-r, e.y-r, e.x+r, e.y+r, outline="white", tags="cursor")

    def start(self, event):
        self.focus_set()
        if self.mode == "split":
            self.drag(event)
            return
        point = self.point(event)
        if not self.editing or point is None:
            return
        self.drawing = True
        self.annotations.set(True)
        self.strokes.append({"type": self.tool, "points": [point], "radius": self.radius})

    def drag(self, event):
        if self.mode == "split":
            self.split = min(.99, max(.01, (event.x-self.origin[0])/(self.photo.size[0]*self.scale)))
            self.redraw()
        elif self.drawing and self.tool != "pin":
            point = self.point(event)
            if point and point != self.strokes[-1]["points"][-1]:
                pts = self.strokes[-1]["points"]
                last = pts[-1]
                pts.append(point)
                size = 2 if self.tool == "path" else self.radius
                self.create_line(self.origin[0]+last[0]*self.scale, self.origin[1]+last[1]*self.scale,
                                 event.x, event.y, capstyle="round", width=max(2, size*2*self.scale),
                                 stipple="gray50", fill="#ffffff" if self.tool == "erase" else "#ffac5a")

    def finish(self, event):
        if self.drawing:
            self.drag(event)
            self.drawing = False
            self.changed()
