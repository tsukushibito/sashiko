"""Build the save host and exercise real IndexedDB transactions in fresh profiles."""
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread

from playwright.sync_api import expect, sync_playwright

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
TARGET = "wasm32-unknown-unknown"


class Handler(SimpleHTTPRequestHandler):
    def end_headers(self):
        # Allow the opaque-origin frame to load the same Wasm module.
        self.send_header("Access-Control-Allow-Origin", "*")
        super().end_headers()

    def log_message(self, *args):
        pass


def build(site):
    subprocess.run(["cargo", "build", "--locked", "--target", TARGET, "-p", "sashiko-save-web"],
                   cwd=ROOT, check=True)
    target = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
    subprocess.run(["wasm-bindgen", "--target", "web", "--no-typescript", "--out-name", "save",
                    "--out-dir", site, target / TARGET / "debug/sashiko_save_web.wasm"], check=True)
    shutil.copy(HERE / "index.html", site)


def verify(context, url):
    errors = []
    context.on("weberror", lambda error: errors.append(str(error.error)))

    def visit():
        page = context.new_page()
        page.goto(url)
        expect(page.locator("output")).to_have_text("Ready")
        return page

    page = visit()
    assert page.evaluate("read()") is None
    page.evaluate("write(7)")
    assert page.evaluate("read()") == 7
    page.close()
    page = visit()
    assert page.evaluate("read()") == 7

    page.evaluate("""async () => {
        const writer = await Writer.open();
        writer.submit(8);
        await Promise.resolve();
        for (let n = 9; n <= 100; ++n) writer.submit(n);
        await writer.close();
    }""")
    assert page.evaluate("read()") == 100

    # Alter only the payload, leaving valid JSON with a stale checksum.
    for change, reason in [("corrupt", "checksum"), ("future", "newer application")]:
        page.evaluate("""change => new Promise((resolve, reject) => {
            const request = indexedDB.open("sashiko-save");
            request.onerror = () => reject(request.error);
            request.onsuccess = () => {
                const db = request.result;
                const tx = db.transaction("slots", "readwrite");
                const store = tx.objectStore("slots");
                const get = store.get("test");
                get.onsuccess = () => {
                    const record = JSON.parse(get.result);
                    record.data++;
                    store.put(JSON.stringify(change === "corrupt" ? record :
                        {version: 2, data: 1}), "test");
                };
                tx.oncomplete = () => { db.close(); resolve(); };
                tx.onabort = () => reject(tx.error);
            };
        })""", change)
        message = page.evaluate("read().then(() => 'unexpected success', String)")
        assert message.startswith("InvalidData:") and reason in message, message

    page.evaluate("write(12)")
    # A real opaque origin denies access to IndexedDB.
    page.evaluate("""() => {
        const frame = document.createElement("iframe");
        frame.sandbox = "allow-scripts";
        frame.src = location.href;
        document.body.append(frame);
    }""")
    frame = page.frame_locator("iframe")
    expect(frame.locator("output")).to_have_text("Ready")
    message = frame.locator("output").evaluate("() => read().catch(String)")
    assert "IndexedDB" in message and "SecurityError" in message, message

    # Inject quota failure and an abort after put success at the storage boundary.
    for fault in ("quota", "abort"):
        message = page.evaluate("""async fault => {
            const original = IDBObjectStore.prototype.put;
            IDBObjectStore.prototype.put = function(...args) {
                if (fault === "quota") throw new DOMException("full", "QuotaExceededError");
                const request = original.apply(this, args);
                request.onsuccess = () => this.transaction.abort();
                return request;
            };
            try {
                return await write(13).then(() => "unexpected success", String);
            } finally {
                IDBObjectStore.prototype.put = original;
            }
        }""", fault)
        assert "IndexedDB" in message, message
        assert page.evaluate("read()") == 12

    # The hide handler must issue put before returning, even with a write pending.
    assert page.evaluate("""async () => {
        const writer = await Writer.open();
        writer.submit(14);
        await Promise.resolve();
        writer.submit(15);
        const put = IDBObjectStore.prototype.put;
        let started = false;
        IDBObjectStore.prototype.put = function(...args) {
            started = true;
            return put.apply(this, args);
        };
        addEventListener("pagehide", () => writer.hide(16), {once: true});
        dispatchEvent(new PageTransitionEvent("pagehide"));
        IDBObjectStore.prototype.put = put;
        await writer.close();
        return started;
    }""")
    assert page.evaluate("read()") == 16

    # Hold a real transaction open with requests after put succeeds. Destroy
    # its owning page before commit, then inspect the same origin in another tab.
    page.evaluate("""() => {
        const put = IDBObjectStore.prototype.put;
        IDBObjectStore.prototype.put = function(...args) {
            const request = put.apply(this, args);
            const hold = () => { this.get("test").onsuccess = hold; };
            request.onsuccess = () => { hold(); window.uncommitted = true; };
            return request;
        };
        window.writing = write(17);
    }""")
    page.wait_for_function("window.uncommitted")
    page.close()
    page = visit()
    assert page.evaluate("read()") == 16
    assert not errors, errors


def main():
    with TemporaryDirectory() as site:
        build(site)
        with ThreadingHTTPServer(("127.0.0.1", 0), partial(Handler, directory=site)) as server:
            thread = Thread(target=server.serve_forever)
            thread.start()
            try:
                with sync_playwright() as pw:
                    for channel in ("chrome", "msedge"):
                        browser = pw.chromium.launch(channel=channel, headless=True, args=["--disable-gpu"])
                        try:
                            verify(browser.new_context(), f"http://127.0.0.1:{server.server_port}/")
                            print(channel, browser.version, "PASS", flush=True)
                        finally:
                            browser.close()
            finally:
                server.shutdown()
                thread.join()


if __name__ == "__main__":
    main()
