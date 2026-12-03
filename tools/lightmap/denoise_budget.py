"""Offline OIDN RTLightmap pass over isolated chart interiors, before seam reconciliation."""

import ctypes as ct
import ctypes.util
import json
import os
from pathlib import Path
import sys
from collections import OrderedDict
from contextlib import ExitStack

import numpy as np


class LightmapFilter:
    def __init__(self, resources):
        path = os.environ.get("OIDN_LIBRARY")
        if path and os.name == "nt":
            resources.enter_context(
                os.add_dll_directory(str(Path(path).resolve().parent))
            )
        name = (
            path
            or ctypes.util.find_library("OpenImageDenoise")
            or {
                "win32": "OpenImageDenoise.dll",
                "darwin": "libOpenImageDenoise.2.dylib",
            }.get(sys.platform, "libOpenImageDenoise.so.2")
        )
        try:
            lib = ct.CDLL(name)
        except OSError as error:
            raise RuntimeError(
                "Install Intel Open Image Denoise 2 or set OIDN_LIBRARY to its shared library"
            ) from error
        ptr, size, string = ct.c_void_p, ct.c_size_t, ct.c_char_p
        signatures = {
            "NewDevice": (ptr, ct.c_int),
            "CommitDevice": (None, ptr),
            "GetDeviceError": (ct.c_int, ptr, ct.POINTER(string)),
            "GetDeviceInt": (ct.c_int, ptr, string),
            "NewFilter": (ptr, ptr, string),
            "NewBuffer": (ptr, ptr, size),
            "SetFilterImage": (
                None,
                ptr,
                string,
                ptr,
                ct.c_int,
                size,
                size,
                size,
                size,
                size,
            ),
            "CommitFilter": (None, ptr),
            "ExecuteFilter": (None, ptr),
            "WriteBuffer": (None, ptr, size, size, ptr),
            "ReadBuffer": (None, ptr, size, size, ptr),
            "ReleaseBuffer": (None, ptr),
            "ReleaseFilter": (None, ptr),
            "ReleaseDevice": (None, ptr),
        }
        for key, (result, *args) in signatures.items():
            fn = getattr(lib, "oidn" + key)
            fn.restype, fn.argtypes = result, args
        self.lib = lib
        self.device = lib.oidnNewDevice(0)
        self.check()
        if not self.device:
            raise RuntimeError("OIDN could not create a device")
        resources.callback(lib.oidnReleaseDevice, self.device)
        lib.oidnCommitDevice(self.device)
        self.check()
        self.version = lib.oidnGetDeviceInt(self.device, b"version")
        self.device_type = lib.oidnGetDeviceInt(self.device, b"type")
        self.check()
        if self.version // 10000 != 2:
            raise RuntimeError(f"OIDN 2 required, loaded version {self.version}")
        self.cache = OrderedDict()
        resources.callback(self.close)

    def check(self):
        message = ct.c_char_p()
        if self.lib.oidnGetDeviceError(self.device, ct.byref(message)):
            raise RuntimeError(
                (message.value or b"OIDN device error").decode(errors="replace")
            )

    def close(self):
        for _, _, lifetime in self.cache.values():
            lifetime.close()

    def apply(self, image):
        height, width, _ = image.shape
        shape = height, width
        if shape not in self.cache:
            if len(self.cache) == 4:
                self.cache.popitem(last=False)[1][2].close()
            with ExitStack() as lifetime:
                buf = self.lib.oidnNewBuffer(self.device, image.nbytes)
                self.check()
                lifetime.callback(self.lib.oidnReleaseBuffer, buf)
                filt = self.lib.oidnNewFilter(self.device, b"RTLightmap")
                self.check()
                lifetime.callback(self.lib.oidnReleaseFilter, filt)
                for slot in (b"color", b"output"):
                    self.lib.oidnSetFilterImage(
                        filt, slot, buf, 3, width, height, 0, 12, 0
                    )
                self.lib.oidnCommitFilter(filt)
                self.check()
                self.cache[shape] = filt, buf, lifetime.pop_all()
        self.cache.move_to_end(shape)
        filt, buf, _ = self.cache[shape]
        self.lib.oidnWriteBuffer(buf, 0, image.nbytes, image.ctypes.data)
        self.lib.oidnExecuteFilter(filt)
        self.lib.oidnReadBuffer(buf, 0, image.nbytes, image.ctypes.data)
        self.check()


def padded(length):
    return (length + 8 + 15) // 16 * 16


def edge(a, b, c):
    first, second = a - b, b - c
    slope = np.maximum(np.minimum(first, second), 0) + np.minimum(
        np.maximum(first, second), 0
    )
    return np.maximum(a + slope, 0)


def footprint(w, h):
    grid = 4 if min(w, h) >= 16 else 2 if min(w, h) >= 8 else 1
    return ((w + 4 + grid - 1) // grid * grid, (h + 4 + grid - 1) // grid * grid)


def replace_chart(page, rect, result):
    x, y, w, h = rect
    outer_w, outer_h = footprint(w, h)
    tile = page[y - 2 : y - 2 + outer_h, x - 2 : x - 2 + outer_w]
    core = tile[2 : 2 + h]
    core[:, 2 : 2 + w] = result
    left, right = result[:, 0], result[:, -1]
    if w >= 3:
        left = edge(left, result[:, 1], result[:, 2])
        right = edge(right, result[:, -2], result[:, -3])
    core[:, :2], core[:, 2 + w :] = left[:, None], right[:, None]
    top, bottom = core[0], core[-1]
    if h >= 3:
        top = edge(top, core[1], core[2])
        bottom = edge(bottom, core[-2], core[-3])
    tile[:2], tile[2 + h :] = top, bottom


def denoise(atlas, output):
    pages = json.loads((atlas / "atlas.json").read_bytes())["pages"]
    counts = [0, 0]
    with ExitStack() as resources:
        oidn = LightmapFilter(resources)
        for i, metadata in enumerate(pages):
            width, height = metadata["size"]
            if not (0 < width <= 2046 and 0 < height <= 2048):
                raise ValueError("invalid lightmap dimensions")
            count = width * height
            indirect = np.fromfile(
                atlas / f"{i}.rgba16f", "<f2", count=count * 4
            ).reshape(height, width, 4)
            sky = np.fromfile(atlas / f"{i}.static.rgb32f", "<f4").reshape(
                height, width, 3
            )
            page = sky + indirect[:, :, :3]
            if not np.isfinite(page).all() or np.any(page < 0):
                raise ValueError(f"invalid HDR input on page {i}")
            rects = metadata.get("charts")
            if not rects:
                raise ValueError(
                    "missing chart rectangles; regenerate the atlas using bake-budget"
                )
            occupied = np.zeros((height, width), dtype=bool)
            for rect in sorted(rects, key=lambda r: (padded(r[3]), padded(r[2]))):
                x, y, w, h = rect
                outer_w, outer_h = footprint(w, h)
                if not (
                    x >= 2
                    and y >= 2
                    and w >= 1
                    and h >= 1
                    and x - 2 + outer_w <= width
                    and y - 2 + outer_h <= height
                ):
                    raise ValueError(f"invalid chart on page {i}")
                ownership = occupied[y - 2 : y - 2 + outer_h, x - 2 : x - 2 + outer_w]
                if ownership.any():
                    raise ValueError(f"overlapping chart guards on page {i}")
                ownership.fill(True)
                chart = page[y : y + h, x : x + w]
                if w * h == 1 or np.all(chart == chart[0, 0]):
                    counts[1] += 1
                    continue
                data = np.pad(
                    chart,
                    ((4, padded(h) - h - 4), (4, padded(w) - w - 4), (0, 0)),
                    mode="edge",
                )
                oidn.apply(data)
                replace_chart(page, rect, data[4 : 4 + h, 4 : 4 + w])
                counts[0] += 1
            if not np.isfinite(page).all() or np.any(page < 0):
                raise ValueError(f"invalid OIDN output on page {i}")
            page.astype("<f4", copy=False).tofile(output / f"{i}.rgb32f")
    print(
        f"OIDN RTLightmap: {counts[0]} filtered charts, {counts[1]} constant charts",
        flush=True,
    )


if __name__ == "__main__":
    if sys.argv[1] == "--toolchain":
        print(f"Python {sys.version}; NumPy {np.__version__}")
        recipe = json.loads(Path(sys.argv[2]).read_bytes())
        if recipe.get("denoise", True):
            with ExitStack() as resources:
                filt = LightmapFilter(resources)
                print(
                    f"Open Image Denoise {filt.version}, device type {filt.device_type}"
                )
    else:
        denoise(Path(sys.argv[1]), Path(sys.argv[2]))
