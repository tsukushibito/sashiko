"""Run the Valley input acceptance scenario and replay it in a fresh CPU process."""
import argparse
import json
import queue
import subprocess
import threading
import time
from pathlib import Path


class InspectorError(RuntimeError):
    def __init__(self, operation, code):
        self.code = code
        super().__init__(f"{operation} failed: {code}")


class Valley:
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

    def step(self, ticks):
        while ticks > 0:
            count = min(600, ticks)
            state = self.call("step", ticks=count)
            self.tick += count
            if int(state["tick"]) != self.tick or not state["paused"]:
                raise RuntimeError(f"unexpected tick after step: {state}")
            ticks -= count

    def step_until(self, event, limit, fields):
        """Stop at the first matching tick and return its end-of-tick snapshot."""
        wait = self.call("wait", event=event, object=self.player, pause=True,
                         capture={"self": fields})
        state = self.call("step", ticks=limit)
        tick = int(state["tick"])
        assert state["paused"] and self.tick < tick <= self.tick + limit, state
        self.tick = tick
        result = self.receive(wait["subscription"], event)
        assert result["event"]["tick"] == result["snapshot"]["tick"] == state["tick"]
        return result["snapshot"]["id"]

    def replay(self, tape):
        # Even 32 full pad snapshots fit the 16 KiB request boundary.
        events = tape["events"]
        for offset in range(0, max(1, len(events)), 32):
            more = offset + 32 < len(events)
            part = dict(tape, events=events[offset:offset + 32])
            ack = self.call("input.replay", tape=part, offset=offset, more=more)
            if ((more and ack["offset"] != offset + 32)
                    or (not more and int(ack["end_tick"]) != self.tick + tape["ticks"])):
                raise RuntimeError("inconsistent input replay acknowledgement")

    def read(self):
        result = self.call("read", object=self.player, fields=self.fields)
        if int(result["tick"]) != self.tick:
            raise RuntimeError("read from a different tick")
        return result["values"]

    def tap(self, action):
        for down in (True, False):
            self.call("input.action", action=action, down=down)
        self.step(1)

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

    def capture(self):
        job = self.capture_job({"action": "screenshot"}, "complete", 135)
        path = Path(job["artifact"])
        with path.open("rb") as f:
            if f.read(8) != b"\x89PNG\r\n\x1a\n":
                raise ValueError("invalid screenshot")
        return path.name


def exercise(game, output):
    checks = []
    shots = []

    def checkpoint(phase, page="play", capture=False):
        state = game.read()
        assert state["page"] == page, (phase, state)
        checks.append({"phase": phase, "tick": game.tick, "values": state})
        if capture and game.desktop:
            shots.append(game.capture())
        print(f"{phase}: input={game.tick}, world={int(state['clock'])}, page={page}", flush=True)
        return state

    game.connect()
    assert game.call("input.devices")["source"] == "virtual"
    assert [{"key": 26}, "up"] in game.call("input.bindings")["buttons"]
    game.call("input.record")
    checkpoint("title", "title", True)
    for down in (True, False):
        game.call("input.key", key="Enter", down=down)
    game.step(13)
    spawn = checkpoint("spawn")
    game.call("input.key", key="W", down=True)
    game.call("input.key", key=26, down=False, tick=game.tick + 31)
    game.call("input.motion", delta=[96, -18])
    game.step(31)
    moved = checkpoint("walk")
    assert moved["z"] < spawn["z"] and moved["yaw"] != spawn["yaw"], moved
    game.tap("jump")
    game.step(7)
    air = checkpoint("jump", capture=True)
    assert not air["grounded"] and air["y"] > moved["y"], air
    game.step(72)
    assert game.read()["grounded"]
    game.call("input.gamepad", state=dict(
        buttons=2, left=[0, -1], right=[0.7, 0], triggers=[0, 0],
    ))
    # The wait must interrupt the batch after just one input tick.
    previous = game.tick
    snapshot = game.step_until("dodge_started", 2, ["rolling"])
    assert game.tick == previous + 1
    game.step(1)
    roll = checkpoint("dodge")
    first = game.call("read", snapshot=snapshot, object=game.player, fields=["rolling"])
    assert first["values"]["rolling"] == roll["rolling"] + 1
    assert roll["rolling"] > 0 and roll["pad"] and roll["yaw"] != air["yaw"], roll
    game.call("input.gamepad", state=None)
    game.tap("pause")
    paused = checkpoint("paused", "pause")
    game.tap("down")
    game.tap("down")
    game.tap("confirm")
    game.tap("right")
    settings = checkpoint("volume", "options", True)
    assert settings["volume"] == paused["volume"] + 1
    assert settings["clock"] == paused["clock"]
    game.tap("back")
    game.tap("back")
    game.step(40)
    resumed = checkpoint("resumed", capture=True)
    assert resumed["clock"] == paused["clock"] + 40
    tape = game.call("input.stop")
    assert tape["ticks"] == game.tick
    (output / "tape.json").write_text(json.dumps(tape, indent=2), encoding="utf-8")
    (output / "checks.json").write_text(
        json.dumps({"checks": checks, "screenshots": shots}, indent=2, ensure_ascii=False),
        encoding="utf-8",
    )


def replay(binary, output, assets=None):
    tape = json.loads((output / "tape.json").read_text(encoding="utf-8"))
    checks = json.loads((output / "checks.json").read_text(encoding="utf-8"))["checks"]
    with Valley(binary, assets=assets) as game:
        game.connect()
        game.replay(tape)
        for check in checks:
            game.step(check["tick"] - game.tick)
            actual = game.read()
            if actual != check["values"]:
                raise AssertionError((check["phase"], actual, check["values"]))
        assert game.call("input.devices")["playing_until"] is None
    print(f"Replayed {len(tape['events'])} events, {tape['ticks']} ticks, {len(checks)} matching states.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--assets", type=Path, help="Use desktop capture with this cooked asset directory")
    parser.add_argument("--vulkan", action="store_true")
    parser.add_argument("--replay-only", action="store_true")
    args = parser.parse_args()
    if args.vulkan and not args.assets:
        parser.error("--vulkan requires --assets")
    if not args.replay_only:
        args.output.mkdir(parents=True, exist_ok=False)
        window = None
        if args.assets:
            window = ["--assets", args.assets, "--small", "--mute", "--qa-wait-scene", "--qa-dir", args.output / "window"]
            if args.vulkan:
                window.append("--vulkan")
        with Valley(args.binary.resolve(), window) as session:
            exercise(session, args.output)
    replay(args.binary.resolve(), args.output, args.assets)
