"""Build the static WebGPU Lab, optionally serving it only on loopback."""
import argparse
import base64
from functools import partial
import hashlib
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import shutil
import subprocess
import sys
from threading import Thread

LAB = Path(__file__).resolve().parent
ROOT = LAB.parents[2]
WEB = LAB / "web"
HOST = ROOT / "crates/sashiko/web/browser-host.mjs"
SHADERS = ROOT / "crates/sashiko-renderer-watercolor/cooked/webgpu"
STATIC = ("index.html", "lab.css", "lab.js")
FILES = (*STATIC, HOST.name, "watercolor_lab.js", "watercolor_lab_bg.wasm", "shaders.json")


def read(path, digest):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"unreviewed stage: {path}")
    return data.decode("utf-8")


def shaders(output, compare, validation):
    subprocess.run([sys.executable, "-B", ROOT / "xtask/shaders/cook_watercolor.py",
                    "--backend", "webgpu", "--with-output", "--verify"], cwd=ROOT, check=True)
    review = ROOT / "crates/sashiko-renderer-watercolor/shaders.sha256"
    # Only the development pixel test draws dithered instances.
    dither = {"dither.vert.wgsl", "ditherDetail.frag.wgsl"} if validation else set()
    stages = {name: read(SHADERS / name, digest)
              for digest, name in map(str.split, review.read_text().splitlines())
              if name.endswith(".wgsl") and (not name.startswith("dither") or name in dither)}
    standard = json.loads((ROOT / "crates/sashiko-renderer-pbr/src/shader_assets/webgpu-manifest.json")
                          .read_bytes())["standard_modules"]
    for module in ("output/sdr.frag", "output/sdr_fxaa.frag", "skin.comp"):
        stages[module + ".wgsl"] = read(SHADERS / (module + ".wgsl"), standard[module])
    if compare:
        material = output / "comparison"
        command = ["cargo", "run", "--locked", "--quiet", "-p", "sashiko-asset-cook", "--", "shader"]
        profile = ["--backend", "webgpu", "--profile", WEB / "materials.json"]
        modules = json.loads(subprocess.check_output([*command, "plan", *profile], cwd=ROOT))
        subprocess.run([*command, "cook", *profile, "--output", material], cwd=ROOT, check=True)
        # Both renderers have a shadow.vert with a different ABI. Only the
        # common output stages have shared names in the download.
        for module, name in modules.items():
            key = name if module.startswith("output/") else "pbr/" + name
            stages[key] = read(material / "webgpu" / name, standard[module])
        expected = (WEB / "materials-webgpu.review").read_text(encoding="ascii").splitlines()
        if (material / "materials-webgpu.review").read_text(encoding="ascii").splitlines() != expected:
            raise ValueError("WebGPU material inventory differs from review")
        for line in expected[1:]:
            backend, name, digest = line.split()
            stages["pbr/" + name + ".wgsl"] = read(material / backend / (name + ".wgsl"), digest)
    return stages


def build(args, site):
    stages = shaders(args.output, args.pbr_compare, args.development_validation)
    features = ["webgpu"]
    for feature in ("pbr-compare", "development-validation", "memory-profiling"):
        if getattr(args, feature.replace("-", "_")):
            features.append(feature)
    result = subprocess.run(
        ["cargo", "rustc", "--locked", "--release", "-p", "watercolor-lab", "--lib", "--crate-type", "cdylib",
         "--target", "wasm32-unknown-unknown", "--no-default-features", "--features",
         ",".join(features), "--message-format=json-render-diagnostics"],
        cwd=ROOT, check=True, stdout=subprocess.PIPE,
    )
    modules = [Path(name) for e in map(json.loads, result.stdout.splitlines())
               if e.get("target", {}).get("name") == "watercolor_lab"
               for name in e.get("filenames", []) if name.endswith(".wasm")]
    if len(modules) != 1:
        raise RuntimeError("expected one WebAssembly module for Watercolor Lab")
    site.mkdir(parents=True, exist_ok=True)
    subprocess.run(["wasm-bindgen", "--target", "web", "--no-typescript",
                    "--out-dir", site, modules[0]], cwd=ROOT, check=True)
    for filename in STATIC:
        shutil.copyfile(WEB / filename, site / filename)
    (site / HOST.name).write_text(HOST.read_text(encoding="utf-8"), encoding="utf-8", newline="\n")
    (site / "shaders.json").write_text(json.dumps(stages, separators=(",", ":")), encoding="utf-8")
    print(f"Watercolor Lab ({', '.join(features)}): {len(stages)} WGSL modules in {site}", flush=True)


def single_file(site):
    """Embed only the Lab's static dependencies, without a server or directory access."""
    def embed(source, filename, mime):
        ref = f'"./{filename}"'
        if source.count(ref) != 1:
            raise ValueError(f"expected one reference to {filename} in the Lab")
        data = base64.b64encode((site / filename).read_bytes()).decode("ascii")
        return source.replace(ref, f'"data:{mime};base64,{data}"')

    script = (site / "lab.js").read_text(encoding="utf-8")
    for name, mime in ((HOST.name, "text/javascript"), ("watercolor_lab.js", "text/javascript"),
                       ("watercolor_lab_bg.wasm", "application/wasm"),
                       ("shaders.json", "application/json")):
        script = embed(script, name, mime)
    html = embed((site / "index.html").read_text(encoding="utf-8"), "lab.css", "text/css")
    tag = '<script type="module" src="./lab.js"></script>'
    if html.count(tag) != 1 or "</script" in script.lower():
        raise ValueError("cannot inline the Lab module")
    output = site.with_name("watercolor-lab.html")
    output.write_text(html.replace(tag, f'<script type="module">{script}</script>'), encoding="utf-8")
    print(f"Standalone Watercolor Lab: {output}", flush=True)
    return output


class LabFiles(SimpleHTTPRequestHandler):
    extensions_map = {**SimpleHTTPRequestHandler.extensions_map, ".mjs": "text/javascript"}

    def send_head(self):
        name = self.path.split("?", 1)[0]
        if name != "/" and name not in ("/" + f for f in FILES):
            self.send_error(404)
            return None
        return super().send_head()

    def log_message(self, *args):
        pass


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path, help="issue directory (site goes in site/)")
    parser.add_argument("--pbr-compare", action="store_true")
    parser.add_argument("--development-validation", action="store_true")
    parser.add_argument("--memory-profiling", action="store_true")
    parser.add_argument("--no-build", action="store_true", help="reuse this output's existing site")
    parser.add_argument("--single-file", action="store_true", help="also export an offline watercolor-lab.html")
    parser.add_argument("--frames", type=int, help="measure animated frames instead of running image checks")
    parser.add_argument("--playback", action="store_true", help="measure the live Lab animation with --frames")
    parser.add_argument("--warmup", type=int, help="frames before measurement (default 120)")
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--serve", type=int, metavar="PORT")
    action.add_argument("--channel", choices=("chrome", "msedge"), help="run real-adapter browser checks")
    args = parser.parse_args()
    if args.frames is not None and (not args.channel or not 2 <= args.frames <= 10000):
        parser.error("--frames requires --channel and 2..10000 frames")
    if args.playback and not args.frames:
        parser.error("--playback requires --frames")
    if args.warmup is not None and (not args.frames or not 1 <= args.warmup <= 10000):
        parser.error("--warmup requires --frames and 1..10000 frames")
    if args.no_build and (args.pbr_compare or args.development_validation or args.memory_profiling):
        parser.error("--no-build reuses the existing site and cannot change its build features")
    args.output = args.output.resolve()
    site = args.output / "site"
    if not args.no_build:
        build(args, site)
    if any(not (site / name).is_file() for name in FILES):
        parser.error(f"incomplete site in {site}")
    standalone = single_file(site) if args.single_file else None
    if args.serve is None and not args.channel:
        return
    handler = partial(LabFiles, directory=site)
    with ThreadingHTTPServer(("127.0.0.1", args.serve or 0), handler) as server:
        url = f"http://127.0.0.1:{server.server_port}/"
        if args.channel:
            from web_check import verify
            Thread(target=server.serve_forever, daemon=True).start()
            try:
                verify(url, args.channel, args.output / args.channel, args.frames, args.warmup or 120,
                       standalone, playback=args.playback)
            finally:
                server.shutdown()
        else:
            print(url, flush=True)
            server.serve_forever()


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"watercolor-webgpu: {error}")
