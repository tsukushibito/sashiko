"""Record both Sponza cameras on a single scene-covering 50 cm lattice."""

import hashlib
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import zipfile

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from cycles_compare import cv2, read_image
from decay_screen import encode
from gallery_density import build
from probe_relocation import EVIDENCE, EXE, RUN, SHAPE, gpu
from run import DEFAULT_FIXTURE, KINDS, digest, display, fixture_digest, write_json


OUT = RUN / "scene-50cm"
DARK, LEAD, LIT = 120, 30, 600
QUOTA = 56


def reference(view):
    with zipfile.ZipFile(EVIDENCE / "sponza-settled-evidence.zip") as archive:
        images = [read_image(cv2.imdecode(np.frombuffer(archive.read(f"cycles-{view}-{i}.exr"), "u1"), -1))
                  for i in (1, 2)]
    return np.mean(images, axis=0)


def panels(name, frame, shaded, settled, indirect, font):
    height, width = SHAPE
    sheet = Image.new("RGB", (3*width, height+50), "#1a2029")
    draw = ImageDraw.Draw(sheet)
    moment = "Sun OFF" if frame < 0 else f"Sun ON    {(frame+1)/60:5.2f} s"
    draw.text((8, 3), f"{name}   |   50 cm   |   {moment}", font=font)
    for i, (text, rgb) in enumerate(zip(("DDGI shaded", "Cycles shaded (settled)", "DDGI indirect only"),
                                         (shaded, settled, indirect))):
        draw.text((i*width+8, 27), text, font=font)
        sheet.paste(Image.fromarray(rgb), (i*width, 50))
    return sheet


def capture(view, first, last, dims):
    os.environ["SASHIKO_CAPTURE_VIEW"] = view
    name = "Gallery" if view == "gallery" else "Courtyard"
    exposure = 1 if view == "gallery" else 1/16
    settled = display(reference(view)*exposure)
    black = np.zeros_like(settled)
    quotas = np.full(gpu.PROBES, QUOTA, "u1")
    font = ImageFont.load_default(size=16)
    total = np.zeros(len(KINDS), "i8")
    signature = hashlib.sha256()
    with TemporaryDirectory(dir=OUT) as tmp:
        folder = Path(tmp)
        video = folder / f"{name.lower()}-50cm.mp4"
        def sequence():
            with gpu.renderer(73, save=folder, executable=OUT/"density.exe", validate=True) as render:
                for i in range(-DARK, LIT):
                    index = i+DARK
                    visible = i >= -LEAD
                    flags = int(i<0) | (2 if visible else 0) | (4 if i==-1 else 0)
                    counts, _, hdr = render(index, flags, quotas)
                    if i == -1:
                        header = np.fromfile(folder/"state-1", "<f4").reshape(4,4)
                        np.testing.assert_array_equal(header[3,:3].view("<u4"), dims)
                        np.testing.assert_allclose(header[1,:3], first, atol=2e-5)
                        np.testing.assert_allclose(header[2,:3], .5, atol=2e-6)
                        np.testing.assert_allclose(header[1,:3]+(dims-1)*header[2,:3], last, atol=2e-5)
                    if i >= 0:
                        assert (counts[:,0]==32).all()
                        assert np.isin(counts[:,2], (0, QUOTA)).all()
                        signature.update(counts[:,:7].tobytes())
                        total[:] += counts[:,:7].sum(0).astype("i8")
                    if visible:
                        _, _, full = render(index, 10 | int(i<0), quotas)
                        if i == -1:
                            assert hdr[:,:,:3].max()==0 and full[:,:,:3].max()==0
                        elif i == LIT-1:
                            assert hdr[:,:,:3].max()>0 and full[:,:,:3].max()>0
                        yield panels(name, i, display(full[:,:,:3].astype("f4")*exposure),
                                     black if i<0 else settled, display(hdr[:,:,:3].astype("f4")), font)
                    if i>=0 and (i+1)%120 == 0:
                        print(name, "lit frames", i+1, flush=True)
        encode(video, sequence(), LEAD+LIT)
        dest = OUT / video.name
        video.replace(dest)
    return dict(video=dest.name, sha256=digest(dest), rays_per_frame=dict(zip(KINDS, (total/LIT).tolist())),
                active_mean=float(total[2]/(LIT*QUOTA)), total_mean=float(total.sum()/LIT),
                ray_counts_sha256=signature.hexdigest(), shaded_exposure=exposure)


def main():
    OUT.mkdir(exist_ok=True)
    prior = json.loads((EVIDENCE/"sponza-ddgi-wall-relocation.json").read_bytes())
    assert fixture_digest(DEFAULT_FIXTURE)==prior["fixture_sha256"] and digest(EXE)==prior["executable_sha256"]
    points = np.fromfile(DEFAULT_FIXTURE/"tri.bin", "<f4").reshape(-1,3)
    first, last = np.floor(2*points.min(0))/2, np.ceil(2*points.max(0))/2
    dims = (2*(last-first)).astype(int)+1
    gpu.PROBES = int(dims.prod())
    build(output=OUT, scene_bounds=(first,last))
    views = {view: capture(view, first, last, dims) for view in ("gallery", "renderer")}
    assert views["gallery"]["ray_counts_sha256"] == views["renderer"]["ray_counts_sha256"]
    write_json(OUT/"capture.json", dict(first=first.tolist(), last=last.tolist(), dimensions=dims.tolist(),
               fixture=prior["fixture_sha256"], executable=digest(OUT/"density.exe"), seed=73,
               quota=QUOTA, fps=60, dark_lead=LEAD, sun_on=LIT, views=views))


if __name__ == "__main__":
    main()
