"""Run WebGPU Runtime, material or DDGI tests on an installed Chromium browser."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess

from playwright.sync_api import sync_playwright


def build(development_validation, ddgi, material):
    if material:
        package, test = "sashiko-renderer-pbr", "material_webgpu"
    elif ddgi:
        package, test = "sashiko-lighting", "ddgi_portable"
    else:
        package, test = "sashiko-renderer-core", "webgpu_runtime"
    features = "webgpu,development-validation" if development_validation else "webgpu"
    result = subprocess.run(
        [
            "cargo", "test", "--locked", "--release", "--target", "wasm32-unknown-unknown",
            "-p", package, "--features", features, "--test", test,
            "--no-run", "--message-format=json-render-diagnostics",
        ],
        cwd=Path(__file__).resolve().parents[2],
        stdout=subprocess.PIPE,
        text=True,
        check=True,
    )
    for line in result.stdout.splitlines():
        event = json.loads(line)
        if event.get("target", {}).get("name") == test and event.get("executable"):
            return event["executable"]
    raise RuntimeError("Cargo did not produce the WebGPU test module")


def material_sources(directory):
    standard = Path(__file__).resolve().parents[2] / "crates/sashiko-renderer-pbr/standard-shaders"
    sources = {}
    for parent, pattern in ((standard, "*.wgsl"), (directory, "materials/*/*.wgsl")):
        root = parent / "webgpu"
        stages = list(root.glob(pattern))
        if not stages:
            raise RuntimeError(f"missing cooked WGSL stages in {root}")
        for stage in stages:
            name = stage.relative_to(root).with_suffix("").as_posix()
            sources[name] = stage.read_text(encoding="utf-8")
    return sources


def run_browser(url, channel, software, ddgi, fixture, timing, material):
    flags = ["--enable-gpu"]
    if software:
        flags += ["--enable-unsafe-webgpu", "--enable-unsafe-swiftshader", "--use-webgpu-adapter=swiftshader"]
        if os.name == "nt":
            # WARP provides ANGLE's compositor device on GPU-less Windows runners.
            flags += ["--use-angle=d3d11-warp", "--ignore-gpu-blocklist"]
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(channel=channel, args=flags)
        print(f"Testing {channel} {browser.version}", flush=True)
        page = browser.new_page()
        if ddgi or material:
            page.on("console", lambda msg: print(msg.text, flush=True)
                    if "irradiance" in msg.text or "DDGI timing" in msg.text or "material " in msg.text else None)
            page.on("pageerror", lambda error: print(f"Browser error: {error}", flush=True))
        if material:
            sources = material_sources(material)
            page.route(url.rstrip("/") + "/material-stages.json", lambda route: route.fulfill(json=sources))
        if timing:
            page.add_init_script("globalThis.ddgiTiming=true")
        if fixture:
            page.add_init_script("globalThis.ddgiFixture=true")
            for name in ["scene.sdf", "world.bin", "published.bin"]:
                page.route(url.rstrip("/") + "/ddgi/" + name,
                           lambda route, request, path=fixture / name: route.fulfill(path=path))
        page.goto(url)
        info = page.evaluate("""async () => {
            const adapter = await navigator.gpu.requestAdapter();
            if (!adapter) throw Error("WebGPU adapter unavailable");
            return [adapter.info.vendor, adapter.info.architecture, adapter.info.isFallbackAdapter];
        }""")
        print(f"{channel} {browser.version}, WebGPU adapter {info}", flush=True)
        if bool(info[2]) != software:
            raise RuntimeError("The browser did not select the requested hardware/software adapter")
        try:
            page.wait_for_function("document.querySelector('#output').textContent.includes('test result:')",
                                   timeout=120_000)
        finally:
            output = page.locator("#output").text_content()
            print(output, flush=True)
        if not re.search(r"test result: ok\. [1-9]\d* passed; 0 failed; 0 ignored; 0 filtered out;", output):
            raise RuntimeError("Browser tests failed or were skipped")
        browser.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--channel", choices=["chrome", "msedge", "chromium"], default="chrome")
    parser.add_argument("--material-fixture", type=Path, help="Cooked shader material output for material_graph")
    parser.add_argument("--ddgi-timing", action="store_true", help="Estimate wall time for six additional DDGI updates")
    parser.add_argument("--ddgi-fixture", type=Path, help="Sponza DDGI directory with Vulkan publication")
    parser.add_argument("--ddgi", action="store_true", help="Run the DDGI transport fixture")
    parser.add_argument("--software", action="store_true", help="Request SwiftShader for CI")
    parser.add_argument("--development-validation", action="store_true")
    args = parser.parse_args()
    if args.ddgi_fixture or args.ddgi_timing:
        args.ddgi = True
    if args.ddgi_fixture:
        for name in ("scene.sdf", "world.bin", "published.bin"):
            if not (args.ddgi_fixture / name).stat().st_size:
                parser.error("empty DDGI input " + name)
    if args.material_fixture and args.ddgi:
        parser.error("choose one fixture")
    wasm = build(args.development_validation, args.ddgi, args.material_fixture)
    runner = os.environ.get("CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER", "wasm-bindgen-test-runner")
    env = {**os.environ, "NO_HEADLESS": "1", "WASM_BINDGEN_TEST_ADDRESS": "127.0.0.1:0"}
    server = subprocess.Popen([runner, wasm, "--include-ignored"], env=env,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        for line in server.stdout:
            print(line, end="", flush=True)
            match = re.search(r"Interactive browsers tests are now available at (http://127\.0\.0\.1:\d+)", line)
            if match:
                run_browser(match[1], args.channel, args.software, args.ddgi, args.ddgi_fixture, args.ddgi_timing, args.material_fixture)
                return
        raise RuntimeError(f"wasm-bindgen-test-runner exited before serving tests ({server.wait()})")
    finally:
        if server.poll() is None:
            server.terminate()
        server.wait()


if __name__ == "__main__":
    main()
