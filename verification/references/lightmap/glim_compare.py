"""Windows x64 adapter for the pinned Glim 0.15.1 C ABI (bindings.rs, mesh.rs, pack.rs)."""
import ctypes as ct
import hashlib
import json
import sys
import time
from pathlib import Path

import numpy as np

U, I, F, B, P = ct.c_uint32, ct.c_int32, ct.c_float, ct.c_bool, ct.c_void_p
PIN = "97a2e9a1e97e51d28da161b253052523c0976038336fb3b453a92be053ef9568"


class String(ct.Structure):
    _fields_ = [("raw", ct.c_char_p), ("length", U)]

    @classmethod
    def of(cls, value):
        data = str(value).encode("utf-8")
        return cls(data, len(data))


class Log(ct.Structure):
    _fields_ = [("kind", U), ("progress", F), ("message", String)]


class Probes(ct.Structure):
    _fields_ = [("data", P), ("count", U)]


LogFn, ProbeFn = ct.CFUNCTYPE(None, Log), ct.CFUNCTYPE(None, Probes)


class Settings(ct.Structure):
    _fields_ = [("width", U), ("height", U), ("dilate", B), ("denoise", B),
                ("seams", B), ("discard", B)]


class Config(ct.Structure):
    _fields_ = [
        ("coordinates", U), ("preview", B), ("validation", B), ("seams", B), ("hardware_rt", B),
        ("throttle", U), ("device", I), ("preview_settings", Settings),
        ("camera", F * 3), ("forward", F * 3), ("log", LogFn), ("probes", ProbeFn),
        ("probe_samples", U), ("falloff", U), ("tree", B), ("direct", U), ("emission", U),
        ("indirect", U), ("bounces", U), ("mode", U), ("sky", F), ("indirect_scale", F),
        ("dering", F), ("emission_scale", F), ("ao", F), ("ao_range", F), ("coverage", U),
        ("coverage_threshold", F), ("antialias", B), ("leak_detection", B)]


class Mesh(ct.Structure):
    _fields_ = [
        ("vertices", P), ("normals", P), ("uv", P), ("main_uv", P), ("tangents", P), ("indices", P),
        ("vertex_count", U), ("index_count", U), ("group", U), ("backface", B), ("emissive", B),
        ("seams", B), ("transparent", B), ("no_shadows", B), ("alpha_index", I), ("wrap", B),
        ("cutoff", F), ("blend", B), ("alpha_intensity", F), ("transmission", F),
        ("emission_multiplier", F), ("terminator", B)]


def library(path):
    if hashlib.sha256(path.read_bytes()).hexdigest() != PIN:
        raise ValueError("Glim DLL does not match the pinned ABI")
    dll = ct.CDLL(str(path.resolve()))
    signatures = {
        "uvpacker_create": (P, U, U, U, B, B, B, F),
        "uvpacker_add_mesh": (None, P, P, U, P, U, P, U, F, U), "uvpacker_pack": (B, P),
        "uvpacker_get_mesh_uvs": (B, P, U, P, U), "uvpacker_destroy": (None, P),
        "app_new": (P, Config, String), "app_add_mesh": (None, P, Mesh),
        "app_set_skybox": (None, P, P, U, U, U), "app_run": (None, P), "app_destroy": (None, P),
        "app_add_lightmap_group": (None, P, Settings, P, U, P, U, String, String, String)}
    for name, (returns, *args) in signatures.items():
        fn = getattr(dll, name)
        fn.restype, fn.argtypes = returns, args
    return dll


def pack(dll, job, size):
    meshes = []
    packer = dll.uvpacker_create(size, size, 8, False, True, False, 1)
    try:
        for index, c in enumerate(job["charts"]):
            vertices = np.asarray(c["vertices"], dtype="f")
            uv = np.asarray(c["uv"], dtype="f")
            indices = np.arange(len(uv), dtype=np.uint32)
            dll.uvpacker_add_mesh(packer, vertices.ctypes.data, len(uv), uv.ctypes.data, len(uv),
                                  indices.ctypes.data, len(indices), 1, index)
            meshes.append((c, vertices, uv, indices))
        if not dll.uvpacker_pack(packer):
            raise ValueError("Glim UV packing failed")
        for index, (_, _, uv, _) in enumerate(meshes):
            if not dll.uvpacker_get_mesh_uvs(packer, index, uv.ctypes.data, len(uv)):
                raise ValueError("missing packed UV")
    finally:
        dll.uvpacker_destroy(packer)
    return meshes


def bake(dll, job, out):
    errors = []
    devices = []
    denoise = job.get("denoise", False)
    ran_denoiser = False

    @LogFn
    def log(event):
        nonlocal ran_denoiser
        if event.kind != 2:
            # raw is a length-delimited Rust slice, not a C string
            raw = ct.c_void_p.from_address(ct.addressof(event.message)).value
            msg = ct.string_at(raw, event.message.length).decode(errors="replace")
            print(msg, flush=True)
            if msg.startswith("Using Vulkan Device: "):
                devices.append(msg.split('"')[1])
            if event.kind == 1:
                errors.append(msg)
            if denoise:
                if any(marker in msg for marker in ("Denoise Failed", "OIDN error", "failed to reserve")):
                    errors.append(msg)
                if msg.startswith("Benchmarks:") and '"Denoise Diffuse"' in msg:
                    ran_denoiser = True

    cfg = Config()
    cfg.log, cfg.probes = log, ProbeFn(lambda _: None)
    cfg.device, cfg.hardware_rt, cfg.tree = -1, True, True
    cfg.direct = cfg.emission = cfg.indirect = job["samples"]
    cfg.bounces, cfg.coverage, cfg.coverage_threshold = 8, 4, 0.1
    cfg.antialias = cfg.leak_detection = True
    cfg.sky = cfg.indirect_scale = cfg.emission_scale = cfg.ao_range = 1
    start = time.perf_counter()
    size = job["atlas_size"]
    meshes = pack(dll, job, size)
    for c, _, uv, _ in meshes:
        if c["name"] == "Lucy":
            np.save(out / "lucy-uv.npy", uv)
    albedo = np.zeros((size, size, 4), dtype="B")
    emission = np.zeros((size, size), dtype=np.uint32)
    # Lucy has one constant material across an irregular UV layout. Fill the
    # background first, then only overwrite the packed rectangular room charts.
    for c, _, _, _ in meshes:
        if "normals" in c:
            albedo[:] = [*(np.zeros(3) if job["direct"] else np.round(np.array(c["diffuse"])*255)), 255]
    for c, _, uv, _ in meshes:
        if "normals" in c:
            continue
        lo = np.maximum(0, np.floor(uv.min(axis=0) * size).astype(int))
        hi = np.minimum(size, np.ceil(uv.max(axis=0) * size).astype(int))
        region = np.s_[lo[1]:hi[1], lo[0]:hi[0]]
        rgb = np.zeros(3) if job["direct"] else np.array(c["diffuse"])
        albedo[region] = [*np.round(rgb * 255), 255]
        # R11G11B10 unsigned float, common fixture contains a single neutral emitter.
        if any(c["emission"]):
            if c["emission"] != [8, 8, 8]:
                raise ValueError("unsupported M0 emitter")
            emission[region] = (18 << 6) | (18 << 17) | (18 << 27)
        if c["name"] == "floor":
            rect = [*uv.min(axis=0).tolist(), *np.ptp(uv, axis=0).tolist()]
    app = dll.app_new(cfg, String.of(out))
    if not app:
        raise RuntimeError("Glim device initialization failed")
    try:
        dll.app_add_lightmap_group(app, Settings(size, size, True, denoise, False, False),
                                   albedo.ctypes.data, albedo.nbytes, emission.ctypes.data,
                                   emission.nbytes, String.of("0"), String.of("1"), String.of("2"))
        for c, vertices, uv, indices in meshes:
            count = len(uv)
            normal = (np.asarray(c["normals"], dtype="f") if "normals" in c else
                      np.tile(np.array(c["normal"], dtype="f"), (count, 1)))
            tangent = np.tile(np.array([1, 0, 0, 1], dtype="f"), (count, 1))
            mesh = Mesh(vertices.ctypes.data, normal.ctypes.data, uv.ctypes.data, uv.ctypes.data,
                        tangent.ctypes.data, indices.ctypes.data, count, count)
            mesh.backface, mesh.emissive = True, any(c["emission"])
            mesh.alpha_index, mesh.emission_multiplier = -1, 1
            dll.app_add_mesh(app, mesh)
        sky = np.tile(np.array([*job["sky"], 1], dtype="f"), 6 * 8 * 8)
        dll.app_set_skybox(app, sky.ctypes.data, sky.size, 8, 8)
        begin = time.perf_counter()
        dll.app_run(app)
        end = time.perf_counter()
    finally:
        dll.app_destroy(app)
    image = "Lightmap-0_Diffuse.exr"
    if denoise and not ran_denoiser:
        errors.append("Glim did not run its diffuse denoiser")
    if errors or len(devices) != 1 or not (out / image).is_file():
        raise RuntimeError(f"Glim bake failed: {errors}")
    return dict(sources=[[image, 1]], floor_layer=0, gpu=devices[0],
                pages=[[size, size]], uv=rect, top_origin=True,
                bake_seconds=end-begin, prepare_and_bake_seconds=end-start)


if __name__ == "__main__":
    path, out = map(Path, sys.argv[1:])
    result = bake(library(path), json.loads((out / "job.json").read_text()), out)
    (out / "measurement.json").write_text(json.dumps(result), encoding="utf-8")
