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


def ui(page, url, output):
    page.goto(url)
    painted(page)
    adapter = page.evaluate("window.labAdapter")
    if not adapter or adapter["fallback"] or not adapter["vendor"]:
        raise RuntimeError(f"expected a hardware adapter, got {adapter}")
    print("WebGPU", adapter, flush=True)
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
    page.locator("#reset").click()
    painted(page)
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


def fixed_views(page, url, output):
    """Use the distribution's public Wasm API at fixed poses, independent of RAF timing."""
    page.route(url + "checks", lambda route: route.fulfill(
        content_type="text/html", body='<link rel="icon" href="data:,"><canvas></canvas>'))
    page.goto(url + "checks")
    lab = page.evaluate_handle("""async () => {
        const {default: init, WatercolorLab} = await import('./watercolor_lab.js');
        await init();
        const stages = await (await fetch('./shaders.json')).text();
        return WatercolorLab.attach(document.querySelector('canvas'), stages);
    }""")

    def frame(name, view=0, pbr=False):
        data = lab.evaluate("""async (lab, [view, pbr]) => {
            lab.view(view, pbr);
            if (!lab.draw()) throw Error("previous frame not retired");
            const png = await lab.capture();
            return await new Promise((resolve, reject) => {
                const reader = new FileReader();
                reader.onload = () => resolve(reader.result.split(",")[1]);
                reader.onerror = () => reject(reader.error);
                reader.readAsDataURL(new Blob([png]));
            });
        }""", [view, pbr])
        png = base64.b64decode(data, validate=True)
        (output / (name + ".png")).write_bytes(png)
        return png

    try:
        lab.evaluate("lab => lab.configure(1920, 1080, true)")
        baseline = frame("flowers")
        if page.evaluate("async () => (await import('./watercolor_lab.js')).WatercolorLab.comparison()"):
            if baseline == frame("flowers-pbr", pbr=True):
                raise RuntimeError("PBR must have a distinct image")
        lab.evaluate("lab => lab.pose(4, 0.04, 0.215, 7.88)")
        if frame("loop") != baseline:
            raise RuntimeError("loop or pipeline switch drifted")
        lab.evaluate("lab => lab.configure(801, 451, false)")
        still = frame("odd")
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
    finally:
        lab.evaluate("lab => lab.close()")
        lab.dispose()


def verify(url: str, channel: str, output: Path):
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
            observe(page)
            adapter = ui(page, url, output)
            fixed_views(page, url, output)
            if failures:
                raise RuntimeError("\n".join(failures))
            report = {"channel": channel, "version": browser.version, "adapter": adapter}
            (output / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
            print(f"Watercolor Lab passed on {channel}", flush=True)
        finally:
            browser.close()
