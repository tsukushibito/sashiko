"""Inspector transport used by the offline protocol tests."""
import json
import queue
import subprocess
import threading
import time


class InspectorError(RuntimeError):
    def __init__(self, operation, code):
        self.code = code
        super().__init__(f"{operation} failed: {code}")


class Session:
    """One paused session. The inspector owns stdout until stdin is closed."""

    def __init__(self, binary, window=None, *, assets=None):
        args = ["--headless"] if window is None else window
        if assets is not None:
            args = [*args, "--assets", assets]
        self.expect_window = window is not None
        self.process = subprocess.Popen(
            [binary, "--inspect-stdio", *args], stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, encoding="utf-8",
        )
        # The controller issues one request at a time, plus at most one wait.
        self.responses = queue.Queue(maxsize=4)
        self.overflow = threading.Event()
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()
        self.counter = 0
        self.tick = 0

    def _queue(self, line):
        try:
            self.responses.put_nowait(line)
        except queue.Full:
            self.overflow.set()

    def _read(self):
        try:
            for line in self.process.stdout:
                self._queue(line)
        finally:
            self._queue(None)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        try:
            self.process.stdin.close()
        except BrokenPipeError:
            pass
        try:
            code = self.process.wait(timeout=30)
            if code and not exc[0]:
                raise subprocess.CalledProcessError(code, self.process.args)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
            if not exc[0]:
                raise
        finally:
            self.reader.join(timeout=2)
            self.process.stdout.close()

    def call(self, op, **params):
        self.counter += 1
        ident = str(self.counter)
        request = json.dumps(dict(id=ident, op=op, **params), separators=(",", ":"))
        self.process.stdin.write(request + "\n")
        self.process.stdin.flush()
        return self.receive(ident, op)

    def receive(self, ident, op):
        if self.overflow.is_set():
            raise RuntimeError("inspector exceeded the response limit")
        # The window prepares the renderer and scene before reading stdin.
        startup = self.expect_window and op == "hello" and self.counter == 1
        timeout = 180 if startup else 60
        try:
            line = self.responses.get(timeout=timeout)
        except queue.Empty:
            raise TimeoutError(f"no inspector reply to {op} within {timeout}s") from None
        if line is None:
            raise RuntimeError(f"unexpected EOF waiting for {op}")
        message = json.loads(line)
        if message.get("id") != ident:
            raise RuntimeError(f"unexpected response waiting for {op}")
        if not message.get("ok"):
            raise InspectorError(op, message["error"]["code"])
        return message["result"]

    def connect(self, *, inspect=True):
        hello = self.call("hello")
        if not hello["state"]["paused"] or "input.devices" not in hello["operations"]:
            raise RuntimeError("expected paused virtual devices")
        self.desktop = "capture" in hello["operations"]
        if self.desktop != self.expect_window:
            raise RuntimeError("expected a capture-enabled window" if self.expect_window else "expected headless QA")
        if not inspect:
            return
        self.player = self.call("find", kind="Player")["objects"][0]["id"]
        self.fields = [f["id"] for f in self.call("schema", kind="Player")["fields"]]

    def read(self):
        result = self.call("read", object=self.player, fields=self.fields)
        if int(result["tick"]) != self.tick:
            raise RuntimeError("read from a different tick")
        return result["values"]

    def capture_job(self, request, terminal, timeout):
        ticket = self.call("capture", request=request)
        if int(ticket["requested_tick"]) != self.tick:
            raise RuntimeError("unexpected capture start")
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            job = self.call("job", job=ticket["job"])
            if job["state"] == terminal:
                return job
            if job["state"] not in ("queued", "running"):
                raise RuntimeError(job)
            time.sleep(0.04)
        raise TimeoutError(ticket)
