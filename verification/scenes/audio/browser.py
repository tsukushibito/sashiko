"""Build, serve, or exercise the audio worklet over localhost with COOP and COEP."""
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import argparse
import json
import os
import re
import shutil
import subprocess
import threading
from demo import generate

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]


def build(site, codecs):
    subprocess.run(["cargo", "build", "--release", "--locked", "-p", "sashiko-audio-demo",
                    "--target", "wasm32-unknown-unknown", "--lib"], cwd=ROOT, check=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT/"target"))
    wasm = target / "wasm32-unknown-unknown/release/sashiko_audio_demo.wasm"
    subprocess.run(["wasm-bindgen", "--target", "web", "--out-dir", site,
                    "--out-name", "engine", wasm], check=True)
    shutil.copytree(HERE/"web", site, dirs_exist_ok=True)
    shutil.copytree(ROOT/"crates/sashiko-audio/web", site, dirs_exist_ok=True)
    shutil.copyfile(ROOT/"crates/sashiko-audio/NOTICE", site/"NOTICE.txt")
    generate(site/"audio", codecs)


class Handler(SimpleHTTPRequestHandler):
    extensions_map = {**SimpleHTTPRequestHandler.extensions_map,
                      ".js": "text/javascript", ".wasm": "application/wasm"}

    def log_message(self, *args):
        pass

    def end_headers(self):
        self.send_header("Cross-Origin-Opener-Policy", "same-origin")
        self.send_header("Cross-Origin-Embedder-Policy", "require-corp")
        super().end_headers()

    def do_GET(self):
        request = re.fullmatch(r"bytes=(\d+)-(\d+)", self.headers.get("Range", ""))
        if not request or not self.path.endswith(".flac"):
            return super().do_GET()
        file = Path(self.translate_path(self.path))
        a, b = map(int, request.groups())
        if not file.is_file() or not 0 <= a <= b < file.stat().st_size:
            return self.send_error(416)
        self.send_response(206)
        self.send_header("Content-Range", f"bytes {a}-{b}/{file.stat().st_size}")
        self.send_header("Content-Length", str(b-a+1))
        self.end_headers()
        with file.open("rb") as f:
            f.seek(a)
            self.wfile.write(f.read(b-a+1))


def verify(server, channel):
    from playwright.sync_api import sync_playwright, expect
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    try:
        with sync_playwright() as pw:
            executable = os.environ.get("AUDIO_BROWSER")
            browser = pw.chromium.launch(executable_path=executable) if executable else pw.chromium.launch(channel=channel)
            page = browser.new_page()
            page.on("pageerror", lambda e: print("page error", e))
            page.goto(f"http://127.0.0.1:{server.server_port}/")
            page.locator("#play").click()
            report = page.locator("#report")
            expect(report).to_contain_text("frames", timeout=15000)
            for _ in range(90):
                stats = json.loads(report.text_content())
                if _ % 10 == 0:
                    print(stats)
                if stats["frames"] > 310000:
                    break
                page.wait_for_timeout(125)
            print(stats)
            assert stats["frames"] > 310000 and stats["peak"] > 0 and not stats.get("error")
            assert stats["decodeMisses"] == 0
            assert stats["missing"] == 0, stats
            page.locator("#pause").click()
            expect(report).to_contain_text("suspended")
            page.locator("#pause").click()
            expect(report).to_contain_text("running")
            page.locator("#stop").click()
            expect(report).to_have_text("Stopped")
            browser.close()
    finally:
        server.shutdown()
        thread.join()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("site", type=Path)
    parser.add_argument("--serve", action="store_true")
    parser.add_argument("--codecs", action="store_true")
    parser.add_argument("--channel", default="chromium")
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build(args.site, args.codecs)
    with ThreadingHTTPServer(("127.0.0.1", 8081 if args.serve else 0),
                             partial(Handler, directory=args.site)) as server:
        if args.serve:
            print("http://127.0.0.1:8081/")
            server.serve_forever()
        else:
            verify(server, args.channel)
