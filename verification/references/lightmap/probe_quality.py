"""Measure both static probe products on cooker's independent area-sampled receivers."""
import argparse
import json
from pathlib import Path

import numpy as np


def diffuse(path, points, normals):
    raw = np.fromfile(path, dtype="<f4", offset=8).reshape(-1, 4)
    origin, span = raw[0, :3], raw[0, 3]
    nodes, _, _, tag = raw[1].astype(int)
    if abs(tag) != 1:
        raise ValueError("expected one lighting scenario")
    coeff = 9 if tag < 0 else 4
    tree = raw[4:4 + 3 * nodes].reshape(-1, 3, 4)
    probes = raw[4 + 3 * nodes:].reshape(-1, 2 + coeff, 4)
    frac = (points - origin) / span
    outside = ((frac < 0) | (frac > 1)).any(axis=1)
    size = np.full(len(points), span)
    ids = np.zeros(len(points), dtype=int)
    while True:
        first = tree[ids, 0, 0].astype(int)
        active = first != 0
        if not active.any():
            break
        side = frac[active] >= 0.5
        ids[active] = first[active] + side @ [1, 2, 4]
        frac[active] = np.clip(2 * frac[active] - side, 0, 1)
        size[active] *= 0.5
    corners = np.array([[i & 1, (i >> 1) & 1, i >> 2] for i in range(8)])
    records = probes[tree[ids, 1:].reshape(-1, 8).astype(int)]
    f = frac[:, None, :]
    delta = (f - corners) * size[:, None, None] - records[:, :, 2:5, 3]
    fade = np.maximum(size * 0.05, 1e-6)[:, None, None]
    n = normals[:, None, :]
    dist = abs(delta) + (((delta*n).sum(axis=2, keepdims=True) > 0)
                         * np.maximum(np.sign(delta)*n, 0) * fade)
    wall = np.where(delta >= 0, records[:, :, 1, :3], records[:, :, 0, :3])
    weights = np.where(corners, f, 1-f).prod(axis=2) * records[:, :, 0, 3]
    weights *= np.clip(1+(wall-dist)/fade, 0, 1).min(axis=2)
    x, y, z = normals.T
    basis = np.stack([np.ones_like(x), x, y, z, x*y, y*z, x*z, x*x-y*y, 3*z*z-1], axis=1)
    pred = np.einsum("ij,ijkl,ik->il", weights, records[:, :, 2:, :3], basis[:, :coeff])
    pred = np.maximum(pred / np.maximum(weights.sum(axis=1, keepdims=True), 1e-6), 0)
    pred[outside] = raw[2, :3]
    return pred


def taps(uv, height):
    xy = uv * [128, height] - 0.5
    ix, iy = np.floor(xy).astype(int).T
    u, v = (xy - np.floor(xy)).T
    for x, wx in [(ix, 1-u), (ix+1, u)]:
        for y, wy in [(iy, 1-v), (iy+1, v)]:
            yield x % 128, np.clip(y, 0, height-1), wx*wy


def latlong(d):
    return np.column_stack((0.5 + np.arctan2(d[:, 2], d[:, 0])/(2*np.pi),
                            np.arccos(np.clip(d[:, 1], -1, 1))/np.pi))


def specular(folder, catalog, p, n, view, roughness, sky, response):
    """Evaluate local catalog coverage before camera-dependent residency selection."""
    captures = catalog["captures"]
    weights = np.zeros((len(p), len(captures)))
    colors = np.zeros((len(p), len(captures), 3))
    reflected = 2*(n*view).sum(axis=1, keepdims=True)*n-view
    for i, c in enumerate(captures):
        offset = p-c["position"]
        plane = (offset*n).sum(axis=1)
        distance = np.linalg.norm(offset, axis=1)
        edge = np.minimum(p-c["min"], c["max"]-p).min(axis=1)
        use = (edge > 0) & ((plane <= 0) | (distance < 0.001))
        if not use.any():
            continue
        atlas = np.fromfile(folder/c["radiance_depth"]["hash"], "<f4").reshape(132, 128, 4)
        d = distance[use]
        vis = np.zeros_like(d)
        for x, y, w in taps(latlong(offset[use]/np.maximum(d[:, None], 1e-12)), 64):
            lon, lat = ((x+0.5)/128-0.5)*(2*np.pi), (y+0.5)/64*np.pi
            ray = np.stack([np.cos(lon)*np.sin(lat), np.cos(lat), np.sin(lon)*np.sin(lat)], axis=1)
            denom = (n[use]*ray).sum(axis=1)
            target = np.where(denom < -0.0001, np.clip(plane[use]/np.minimum(denom, -0.0001), 0.8*d, 1.2*d), d)
            bias = np.maximum(0.015, 0.002*d)/np.maximum(abs(denom), 0.2)
            vis += w*(atlas[y, x, 3] >= target-bias)
        weights[use, i] = np.minimum(edge[use]/c["blend_distance"], 1)*np.where(d < 0.001, 1, vis)
        r = reflected[use]
        ext = np.where(r >= 0, c["max"]-p[use], p[use]-c["min"])
        ray = offset[use] + r*(ext/np.maximum(abs(r),1e-20)).min(axis=1, keepdims=True)
        uv = latlong(ray / np.maximum(np.linalg.norm(ray,axis=1,keepdims=True),1e-20))
        lod = 6*roughness[use]
        radiance = np.zeros((len(d),3))
        for level in range(7):
            height = 64 >> level
            row = 128 if level == 6 else 128-2*height
            for x, y, w in taps(uv, height):
                radiance += atlas[row+y,x,:3]*(w*np.maximum(0,1-abs(lod-level)))[:,None]
        colors[use,i] = radiance
    top = np.argsort(-weights, axis=1, kind="stable")[:, :catalog["blended_probes"]]
    w = np.take_along_axis(weights, top, axis=1)
    rgb = np.take_along_axis(colors, top[:,:,None], axis=1)
    total = w.sum(axis=1, keepdims=True)
    return (w[:,:,None]*rgb).sum(axis=1)/np.maximum(total,1)*response + np.maximum(1-total,0)*sky


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("references", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    root = args.references
    sites = json.loads((root/"receivers.json").read_bytes())
    fields = {k:np.asarray([s[k] for s in sites]) for k in sites[0]}
    report = {"receivers":len(sites), "samples":1024}
    for name in ["old","new"]:
        catalog = json.loads((root/(name+".json")).read_bytes())
        irr = diffuse(root/(name+"-diffuse"),fields["p"],fields["n"])
        refl = specular(root,catalog,fields["p"],fields["n"],fields["v"],fields["rough"],fields["sky"],fields["response"])
        report[name] = {}
        for k,pred in [("diffuse",irr),("reflection",refl)]:
            error = abs(pred-fields[k]).mean(axis=1)
            report[name][k] = {"mae":float(error.mean()),"p95":float(np.percentile(error,95))}
    args.output.write_text(json.dumps(report,indent=2,allow_nan=False)+"\n")


if __name__ == "__main__":
    main()
