"""Browser acceptance for the packaged Lab. No software adapter fallback."""
import base64
import json
from pathlib import Path
import struct

from playwright.sync_api import sync_playwright


def painted(page):
    page.wait_for_function("""() => document.documentElement.dataset.painted ||
                              document.querySelector('#status').hasAttribute('data-error')""")
    message = page.locator("#status").text_content()
    if message:
        raise RuntimeError(message)


def capture(page, path, expected):
    with page.expect_download() as download:
        page.locator("#save").click()
    download.value.save_as(path)
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n" or struct.unpack(">II", data[16:24]) != expected:
        raise RuntimeError(f"unexpected PNG: {path}")
    return data


def hardware(page):
    adapter = page.evaluate("window.labAdapter")
    if not adapter or adapter["fallback"] or not adapter["vendor"]:
        raise RuntimeError(f"expected a hardware adapter, got {adapter}")
    print("WebGPU", adapter, flush=True)
    return adapter


def ui(page, url, output):
    page.goto(url)
    painted(page)
    adapter = hardware(page)
    for width in (390, 866, 1440):
        page.set_viewport_size({"width": width, "height": 960})
        if page.evaluate("document.documentElement.scrollWidth > innerWidth"):
            raise RuntimeError(f"Lab controls overflow the viewport at {width} px")
    page.screenshot(path=output / "lab.png")
    initial = capture(page, output / "initial.png", (1280, 720))
    page.locator("#time").fill("1.25")
    page.locator("#view").select_option(index=3)
    painted(page)
    if capture(page, output / "depth.png", (1280, 720)) == initial:
        raise RuntimeError("depth view did not change")
    page.locator("#view").select_option(index=0)
    page.locator("#effects input").nth(5).fill("0")
    page.locator("#size").select_option(index=0)
    page.wait_for_function("() => document.querySelector('canvas').width === 960")
    painted(page)
    current = capture(page, output / "resized.png", (960, 540))
    compare = page.locator("#pbr")
    if compare.is_visible():
        compare.check()
        painted(page)
        if capture(page, output / "reference.png", (960, 540)) == current:
            raise RuntimeError("PBR switch did not change the image")
        compare.uncheck()
        painted(page)
        if capture(page, output / "returned.png", (960, 540)) != current:
            raise RuntimeError("watercolor changed across PBR switch")
    page.locator("#play").click()
    page.wait_for_function("() => document.querySelector('#time').valueAsNumber !== 1.25")
    page.locator("#play").click()
    page.locator("#map").select_option("custom")
    picker = page.locator("#file")
    empty = page.locator("#status[data-error]").text_content()
    picker.set_input_files({"name": "bad.png", "mimeType": "image/png", "buffer": b"invalid"})
    page.wait_for_function("""empty => document.querySelector('#status').hasAttribute('data-error')
        && document.querySelector('#status').textContent !== empty""", arg=empty)
    # Recover without reloading. The previously exported RGBA8 PNG is a valid map.
    picker.set_input_files(output / "resized.png")
    painted(page)
    page.locator("#fxaa").uncheck()
    painted(page)
    page.locator("#reset").click()
    painted(page)
    if not page.locator("#fxaa").is_checked() or page.locator("#map").input_value() != "study":
        raise RuntimeError("reset did not restore FXAA and the flower map")
    # Keep the test page alive long enough to observe the async teardown.
    # A cached page can resume. A final pagehide during resize must wait for
    # the Wasm borrow, then close exactly once without scheduling a new draw.
    page.evaluate("""() => {
        const destroy = GPUDevice.prototype.destroy;
        window.closedDevices = 0;
        GPUDevice.prototype.destroy = function () {
            ++window.closedDevices;
            return destroy.call(this);
        };
        window.dispatchEvent(new PageTransitionEvent("pagehide", {persisted: true}));
        const play = document.querySelector("#play");
        if (play.disabled) throw Error("closed a cached page");
        const size = document.querySelector("#size");
        size.selectedIndex = 0;
        size.dispatchEvent(new Event("change"));
        if (!play.disabled) throw Error("expected a resize in progress");
        window.dispatchEvent(new PageTransitionEvent("pagehide"));
        window.dispatchEvent(new PageTransitionEvent("pagehide"));
    }""")
    page.wait_for_function("() => window.closedDevices > 0")
    if page.evaluate("window.closedDevices") != 1 or not page.locator("#play").is_disabled():
        raise RuntimeError("unexpected shutdown during resize")
    return adapter


def observe(page):
    # Observe the adapter requested by CanvasTarget itself.
    page.add_init_script("""
        if (navigator.gpu) {
          const request = navigator.gpu.requestAdapter.bind(navigator.gpu);
          navigator.gpu.requestAdapter = async options => {
            const adapter = await request(options);
            if (adapter) {
              const info = adapter.info;
              window.labAdapter = {vendor: info.vendor, architecture: info.architecture,
                description: info.description, fallback: info.isFallbackAdapter ?? adapter.isFallbackAdapter ?? true};
            }
            return adapter;
          };
        }
    """)


def canvas(page, url):
    page.route(url + "checks", lambda route: route.fulfill(
        content_type="text/html", body='<link rel="icon" href="data:,"><canvas></canvas>'))
    page.goto(url + "checks")


def fixed_views(page, url, output):
    """Use the distribution's public Wasm API at fixed poses, independent of RAF timing."""
    canvas(page, url)
    lab = page.evaluate_handle("""async () => {
        const {default: init, WatercolorLab} = await import('./watercolor_lab.js');
        await init();
        const stages = await (await fetch('./shaders.json')).text();
        return WatercolorLab.attach(document.querySelector('canvas'), stages);
    }""")

    comparison = page.evaluate("async () => (await import('./watercolor_lab.js')).WatercolorLab.comparison()")

    def frame(name, view=0, pbr=False, *, overlap=False):
        data = lab.evaluate("""async (lab, [view, pbr, overlap, comparison]) => {
            // Keep both submissions in the same task. No completion callback
            // can run before we test the bound and sample the newest pose.
            if (overlap) {
                lab.view(0, comparison);
                lab.pose(1.25, 0.04, 0.215, 7.88);
                if (!lab.draw()) throw Error("first pose was not accepted");
                lab.pose(4, 0.04, 0.215, 7.88);
            }
            lab.view(view, pbr);
            if (!lab.draw()) throw Error("display pose was not accepted");
            if (overlap && (lab.ready() || lab.draw())) throw Error("expected two occupied slots");
            // Snapshot before yielding to the compositor. capture() subsequently
            // re-renders via readback, independently of the Canvas display pass.
            const canvas = document.querySelector("canvas");
            const {width, height} = canvas;
            const ctx = new OffscreenCanvas(width, height).getContext("2d", {willReadFrequently: true});
            const pixels = image => {
                ctx.globalCompositeOperation = "copy";
                ctx.drawImage(image, 0, 0);
                return ctx.getImageData(0, 0, width, height).data;
            };
            const shown = pixels(canvas);
            const png = await lab.capture();
            if (!lab.ready()) throw Error("capture did not retire outstanding frames");
            const bitmap = await createImageBitmap(new Blob([png], {type: "image/png"}));
            const expected = pixels(bitmap);
            bitmap.close();
            for (let i = 0; i < shown.length; ++i) {
                if (shown[i] !== expected[i])
                    throw Error("Canvas differs from capture at byte " + i + " in view " + view);
            }
            return await new Promise((resolve, reject) => {
                const reader = new FileReader();
                reader.onload = () => resolve(reader.result.split(",")[1]);
                reader.onerror = () => reject(reader.error);
                reader.readAsDataURL(new Blob([png]));
            });
        }""", [view, pbr, overlap, comparison])
        png = base64.b64decode(data, validate=True)
        (output / (name + ".png")).write_bytes(png)
        return png

    try:
        lab.evaluate("lab => lab.configure(1920, 1080, true)")
        baseline = frame("flowers")
        if comparison:
            if baseline == frame("flowers-pbr", pbr=True):
                raise RuntimeError("PBR must have a distinct image")
        if frame("loop", overlap=True) != baseline:
            raise RuntimeError("loop or pipeline switch drifted")
        lab.evaluate("""async lab => {
            if (!lab.draw() || !lab.draw()) throw Error("could not fill slots before resize");
            await lab.configure(801, 451, false);
            if (!lab.ready()) throw Error("resize did not drain the previous scene");
        }""")
        still = frame("odd")
        lab.evaluate((Path(__file__).with_name("web") / "external.js").read_text(encoding="utf-8"))
        print("BrowserHost external clock, rejection, retry and retirement passed", flush=True)
        lab.evaluate("lab => lab.pose(1.25, 0.04, 0.215, 7.88)")
        if frame("animated") == still:
            raise RuntimeError("skinned flowers did not move")
        lab.evaluate("lab => lab.pose(1.25, 0.17, 0.23, 7.5)")
        views = ("painting", "wash", "controls", "depth", "bleed", "edges", "paper", "shadows")
        if len({frame("orbit-" + name, i) for i, name in enumerate(views)}) != len(views):
            raise RuntimeError("diagnostic views are not distinct")
        lab.evaluate("lab => lab.pose(0, 0.04, 0.215, 7.88)")
        lab.evaluate("lab => lab.effect(5, 0)")
        if frame("dry") == still:
            raise RuntimeError("bleeding control had no effect")
        lab.evaluate("lab => lab.effect(5, 1)")
        lab.evaluate("lab => lab.configure(801, 451, false, new Uint8Array())")
        if frame("neutral") == still:
            raise RuntimeError("control maps had no effect")
        for width, height in ((1, 1), (1, 127), (127, 1)):
            lab.evaluate("async (lab, [w,h]) => lab.configure(w, h, false)", [width, height])
            png = frame(f"thin-{width}x{height}")
            if struct.unpack(">II", png[16:24]) != (width, height):
                raise RuntimeError("single-pixel dimension was not preserved")
        lab.evaluate("""lab => {
            if (!lab.draw() || !lab.draw()) throw Error("could not fill slots before release");
        }""")
        if lab.evaluate("lab => typeof lab.verify_pixels === 'function'"):
            lab.evaluate("lab => lab.verify_pixels()")
            print("WebGPU linear pixel checks passed", flush=True)
    finally:
        lab.evaluate("lab => lab.close()")
        lab.dispose()


def check_memory(report):
    n = report["frames"]
    expected = {"GPUCanvasContext.getCurrentTexture": n, "canvasView": n,
                "GPUDevice.createCommandEncoder": n, "GPUQueue.submit": n}
    if report["resources"] != expected:
        raise RuntimeError(f"unexpected WebGPU calls in steady state: {report['resources']}")
    heap = report["heap"]
    for part in ("acquire", "graph", "retire"):
        if any(heap[part]):
            raise RuntimeError(f"Rust heap operations during {part}: {heap[part]}")
    if report["wasm_bytes"][0] != report["wasm_bytes"][1]:
        raise RuntimeError("WebAssembly memory grew during measurement")
    if not report["rust_heap_free"]:
        print(f"Rust zero-heap target unmet (includes wgpu and callbacks): {heap['total']}", flush=True)


def verify(url: str, channel: str, output: Path, frames=None, warmup=120, standalone=None, *, playback=False):
    output.mkdir(parents=True, exist_ok=True)
    failures = []
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(channel=channel, args=["--enable-gpu"])
        try:
            print(f"Testing {channel} {browser.version}", flush=True)
            page = browser.new_page(viewport={"width": 1440, "height": 960}, reduced_motion="reduce")
            page.set_default_timeout(45000)
            page.on("pageerror", lambda e: failures.append(str(e)))
            page.on("console", lambda m: failures.append(m.text) if m.type == "error" else None)
            page.on("console", lambda m: print(m.text, flush=True) if m.text.startswith("WebGPU watercolor ") else None)
            observe(page)
            report = {"channel": channel, "version": browser.version}
            if frames:
                if playback:
                    if standalone:
                        page.context.set_offline(True)
                    page.goto(standalone.as_uri() if standalone else url)
                    report["source"] = "single-file" if standalone else "site"
                    painted(page)
                    page.locator("#size").select_option(label="1920 × 1080")
                    painted(page)
                else:
                    canvas(page, url)
                script = Path(__file__).with_name("web") / ("playback.js" if playback else "measure.js")
                report.update(page.evaluate(script.read_text(encoding="utf-8"), [frames, warmup]))
                report["adapter"] = hardware(page)
                if not playback and report["heap"] is not None:
                    report["rust_heap_free"] = not any(report["heap"]["total"])
                print(json.dumps(report), flush=True)
                name = "playback.json" if playback else "measurement.json"
            else:
                report["adapter"] = ui(page, url, output)
                if standalone:
                    offline = output / "offline"
                    offline.mkdir(exist_ok=True)
                    comparison = page.locator("#pbr").is_visible()
                    page.context.set_offline(True)
                    report["offline_adapter"] = ui(page, standalone.as_uri(), offline)
                    page.context.set_offline(False)
                    if page.locator("#pbr").is_visible() != comparison:
                        raise RuntimeError("offline UI has different pipeline options")
                    files = ["initial.png", "depth.png", "resized.png"]
                    if comparison:
                        files.extend(["reference.png", "returned.png"])
                    for name in files:
                        if (output / name).read_bytes() != (offline / name).read_bytes():
                            raise RuntimeError(f"offline UI produced a different {name}")
                    print("Standalone Lab passed offline", flush=True)
                fixed_views(page, url, output)
                hardware(page)
                name = "report.json"
            if failures:
                raise RuntimeError("\n".join(failures))
            (output / name).write_text(json.dumps(report, indent=2), encoding="utf-8")
            if frames:
                if not playback and report["heap"] is not None:
                    check_memory(report)
                print(f"Watercolor Lab measurement recorded on {channel}", flush=True)
            else:
                print(f"Watercolor Lab passed on {channel}", flush=True)
        finally:
            browser.close()
