"""Take one decision per Valley observation. Standard I/O only, no files by default.

A player receives the game picture, sound and input clock. Pass --qa to also
receive named events and end-of-turn state. --auto exercises the latter mode.
"""
import argparse
import base64
import hashlib
import io
import json
import math
import sys
import wave
from fractions import Fraction
from pathlib import Path

import av
import numpy as np

from media import HZ, MAX_TICKS, RATE, SIZE, MediaSession, export
from valley import InspectorError, Valley

ACTIONS = frozenset("left right up down run jump dodge echo use guide lock pause confirm back".split())
MAX_TURNS = 128
MAX_EVENTS = 4096
MAX_REPORT = 2 * 1024 * 1024


def data_url(mime, data):
    return f"data:{mime};base64," + base64.b64encode(data).decode("ascii")


def jpeg(frame):
    encoder = av.CodecContext.create("mjpeg", "w")
    encoder.width, encoder.height = SIZE
    encoder.pix_fmt = "yuvj444p"
    encoder.time_base = Fraction(1, 1)
    frame = frame.reformat(format=encoder.pix_fmt)
    frame.pts = 0
    return data_url("image/jpeg", bytes(encoder.encode(frame)[0]))


def present(clip, view, pictures):
    """Return only data the recipient can consume. Never stage raw frames on disk."""
    if not clip.count:
        pixels = np.frombuffer(clip.samples[0].rgb, np.uint8).reshape(SIZE[1], SIZE[0], 3)
        return {"image": jpeg(av.VideoFrame.from_ndarray(pixels, format="rgb24"))}
    movie = clip.encode()
    if view == "mp4":
        return {"video": data_url("video/mp4", movie)}
    selected = {clip.count - 1} if pictures == 1 else {
        round(i * (clip.count - 1) / (pictures - 1)) for i in range(pictures)
    }
    with av.open(io.BytesIO(movie)) as source:
        frames = [dict(tick=clip.start + (i + 1) * HZ // clip.fps, image=jpeg(frame))
                  for i, frame in enumerate(source.decode(video=0)) if i in selected]
    buf = io.BytesIO()
    with wave.open(buf, "wb") as audio:
        audio.setparams((2, 2, RATE, 0, "NONE", ""))
        for sample in clip.samples:
            audio.writeframesraw(sample.pcm)
    return {"pictures": frames, "sound": data_url("audio/wav", buf.getvalue())}


class BadChoice(ValueError):
    pass


def check(condition, message):
    if not condition:
        raise BadChoice(message)


def sentence(value):
    check(isinstance(value, str) and 0 < len(value.strip()) <= 512, "expected 1..512 characters")
    return value.strip()


def actions(values):
    check(isinstance(values, list) and all(isinstance(a, str) and a in ACTIONS for a in values)
          and len(values) == len(set(values)), "unknown or duplicate action")
    return set(values)


def plan(command, held):
    """Validate the complete choice before sending any commands to the game."""
    check(command.keys() <= {"op", "ticks", "fps", "tap", "hold", "look", "reason"},
          "unexpected decision field")
    ticks, fps = command.get("ticks", 24), command.get("fps", 15)
    check(type(ticks) is int and type(fps) is int and fps in (15, 30)
          and 0 < ticks <= MAX_TICKS and ticks % (HZ // fps) == 0, "invalid duration or rate")
    taps, new = actions(command.get("tap", [])), actions(command.get("hold", []))
    check(taps.isdisjoint(held | new), "release held actions before tapping them")
    look = command.get("look", [0, 0])
    check(isinstance(look, list) and len(look) == 2
          and all(type(v) in (float, int) and -4096 <= v <= 4096 for v in look), "invalid look")
    reason = sentence(command["reason"]) if "reason" in command else None
    events = [(a, False) for a in sorted(held - new)] + [(a, True) for a in sorted(new - held)]
    events.extend((a, down) for a in sorted(taps) for down in (True, False))
    return ticks, fps, new, events, look, reason


def describe(clip):
    return dict(start=clip.start, end=clip.end, fps=clip.fps, frames=clip.count,
                audio=clip.levels())


class Play:
    """Bound the decision trail separately from the five seconds of game media."""

    def __init__(self, game, goal, qa):
        self.game = game
        self.goal = sentence(goal)
        self.qa = qa
        self.held = set()
        self.turns = []
        self.event_count = 0
        game.connect(inspect=qa)
        game.call("input.record")

    def observe(self):
        clip = self.game.capture()
        info = describe(clip)
        if self.qa:
            info["state"] = self.game.read()
        return info, clip

    def act(self, command):
        ticks, fps, new, buttons, look, reason = plan(command, self.held)
        count = self.event_count + len(buttons) + bool(any(look))
        check(len(self.turns) < MAX_TURNS and count <= MAX_EVENTS, "session limit reached, finish")
        for action, down in buttons:
            self.game.call("input.action", action=action, down=down)
        if any(look):
            self.game.call("input.motion", delta=look)
        self.held = new
        self.event_count = count
        clip = self.game.capture(ticks, fps)
        info = describe(clip)
        info.update(hold=sorted(new), tap=command.get("tap", []), look=look, reason=reason)
        if self.qa:
            info["state"] = self.game.read()
            trace = self.game.call("media.clip", start=clip.start, end=clip.end, trace=True)
            info["events"] = trace["events"]
        self.turns.append(info)
        return info, clip

    def rewind(self, command):
        check(command.keys() <= {"op", "start", "end"}, "unexpected rewind field")
        start, end = command.get("start"), command.get("end", self.game.tick)
        check(type(start) is int and type(end) is int and 0 <= start < end <= self.game.tick,
              "expected past input ticks")
        clip, metadata = self.game.rewind(start, end, trace=self.qa)
        info = describe(clip)
        if self.qa:
            info.update(events=metadata["events"], inputs=metadata["inputs"])
        return info, clip

    def finish(self, command):
        check(command.keys() <= {"op", "verdict", "summary", "start", "end"},
              "unexpected report field")
        verdict = command.get("verdict")
        check(verdict in ("pass", "fail", "inconclusive"), "invalid verdict")
        summary = sentence(command.get("summary"))
        start, end = command.get("start", 0), command.get("end", self.game.tick)
        check(type(start) is int and type(end) is int and 0 <= start <= end <= self.game.tick,
              "invalid evidence interval")
        check(self.turns or verdict != "pass", "no actions have been tested")
        tape = self.game.call("input.stop")
        if tape["ticks"] != self.game.tick or len(tape["events"]) != self.event_count:
            raise RuntimeError("incomplete recording")
        return dict(version=1, mode="qa" if self.qa else "player", goal=self.goal,
                    verdict=verdict, summary=summary, evidence=dict(start=start, end=end),
                    turns=self.turns, tape=tape)


def replay(binary, report):
    """Check the recorded inputs in a new process. Only QA reads internal state."""
    qa = report["mode"] == "qa"
    checks = 0
    with Valley(binary) as other:
        other.connect(inspect=qa)
        other.replay(report["tape"])
        for turn in report["turns"]:
            if other.tick != turn["start"] or not 0 < turn["end"] - other.tick <= MAX_TICKS:
                raise ValueError("invalid replay interval")
            other.step(turn["end"] - other.tick)
            if qa:
                state = other.read()
                if state != turn["state"]:
                    return dict(ok=False, tick=other.tick, actual=state, matched=checks)
                checks += 1
        if other.tick != report["tape"]["ticks"] or other.call("input.devices")["playing_until"] is not None:
            raise RuntimeError("incomplete replay")
    return dict(ok=True, ticks=other.tick, matched=checks)


def automatic(play):
    """Bounded feedback test. Choose an action from the latest observed state."""
    state = play.game.read()
    origin = None
    rolled = False
    paused = None
    previous_distance = 0.
    blocked = 0
    sound = False
    for _ in range(24):
        page = state["page"]
        if page == "title" and not play.turns:
            decision = dict(tap=["confirm"], ticks=12, reason="Start a fresh journey")
        elif page == "pause":
            if paused is None:
                paused = state["clock"]
                decision = dict(ticks=12, reason="Check that the world stays paused")
            elif state["clock"] != paused:
                return "fail", "World tick advanced while paused"
            else:
                decision = dict(tap=["back"], ticks=12, reason="Resume after checking the world clock")
        elif page != "play" or state["hp"] <= 0:
            return "fail", f"Unexpected page or loss of health at tick {play.game.tick}"
        elif paused is not None:
            if state["clock"] <= paused:
                return "fail", "World tick did not advance after resuming"
            if not sound:
                return "fail", "Silent game mix throughout the test"
            return "pass", "Travelled five metres, rolled, paused and resumed with a non-silent mix"
        elif not state["grounded"]:
            decision = dict(ticks=8, reason="Wait for ground support")
        else:
            position = state["x"], state["z"]
            if origin is None:
                origin = position
            distance = math.dist(origin, position)
            if distance < 5:
                blocked = blocked + 1 if distance - previous_distance < 0.1 else 0
                previous_distance = distance
                if blocked >= 4:
                    return "fail", "No forward progress after trying a different direction"
                decision = dict(hold=["up", "run"], ticks=20,
                                look=[260, 0] if blocked >= 2 else [0, 0],
                                reason="Turn away from an obstruction" if blocked >= 2
                                else "Run until five metres from the starting position")
            elif not rolled:
                decision = dict(tap=["dodge"], hold=["up"], ticks=12, fps=30,
                                reason="Check for a dodge event on grounded input")
            elif state["rolling"]:
                decision = dict(ticks=12, reason="Wait for the roll to finish")
            else:
                decision = dict(tap=["pause"], ticks=8, reason="Open the pause menu")
        info, clip = play.act(decision)
        clip.encode()
        state = info["state"]
        sound |= info["audio"]["peak"] > 0
        if info["audio"]["clipped"]:
            return "fail", f'Clipped audio during ({info["start"]}, {info["end"]}]'
        if "dodge" in info["tap"]:
            rolled = any(e["kind"] == "dodge_started" for e in info["events"])
            if not rolled:
                return "fail", "Grounded dodge produced no dodge_started event"
        if "pause" in info["tap"] and state["page"] != "pause":
            return "fail", "Pause input did not open the menu"
    return "inconclusive", "Decision budget exhausted"


def send(payload):
    print(json.dumps(payload, separators=(",", ":"), allow_nan=False), flush=True)


def interactive(play, view, pictures):
    send(dict(ready=True, mode="qa" if play.qa else "player", goal=play.goal, actions=sorted(ACTIONS)))
    while line := sys.stdin.buffer.readline(8193):
        if len(line) > 8192:
            raise ValueError("command exceeds 8192 bytes")
        try:
            request = json.loads(line)
            check(isinstance(request, dict), "expected an object")
            op = request.get("op")
            if op == "finish":
                return play.finish(request)
            if op == "observe":
                check(len(request) == 1, "unexpected observation field")
                info, clip = play.observe()
            elif op == "act":
                info, clip = play.act(request)
            elif op == "rewind":
                try:
                    info, clip = play.rewind(request)
                except InspectorError as e:
                    send(dict(error=e.code))
                    continue
            else:
                raise BadChoice("use observe, act, rewind or finish")
        except (BadChoice, json.JSONDecodeError) as e:
            send(dict(error=str(e)))
            continue
        send(dict(**info, **present(clip, view, pictures)))
        del clip
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--qa", action="store_true", help="allow developer observations")
    parser.add_argument("--auto", action="store_true", help="run the bounded movement and pause QA scenario")
    parser.add_argument("--goal", help="goal to include in the interactive report")
    parser.add_argument("--view", choices=["mp4", "frames"], default="mp4")
    parser.add_argument("--pictures", type=int, choices=range(1, 13), default=5)
    parser.add_argument("--vulkan", action="store_true")
    parser.add_argument("--immediate", action="store_true", help="include scenery while loading")
    parser.add_argument("--report", type=Path, help="explicitly keep a new JSON report with replay inputs")
    args = parser.parse_args()
    if args.auto and (not args.qa or args.goal):
        parser.error("--auto requires --qa and has its own goal")
    if args.report and (args.report.suffix.lower() != ".json" or args.report.exists()):
        parser.error("choose an unused JSON path")
    binary = args.binary.resolve()
    goal = ("Check movement, dodge, pause, resume and game audio" if args.auto
            else args.goal or "Explore the valley")
    with MediaSession(binary, args.assets, vulkan=args.vulkan, wait_scene=not args.immediate) as game:
        play = Play(game, goal, args.qa)
        if args.auto:
            verdict, summary = automatic(play)
            report = play.finish(dict(verdict=verdict, summary=summary))
        else:
            report = interactive(play, args.view, args.pictures)
    if report is None:
        return
    with binary.open("rb") as stream:
        report["binary_sha256"] = hashlib.file_digest(stream, "sha256").hexdigest()
    report["backend"] = "vulkan" if args.vulkan else "d3d12"
    report["wait_scene"] = not args.immediate
    report["replay"] = replay(binary, report)
    if not report["replay"]["ok"]:
        report.update(verdict="fail", summary="Replay did not reproduce the observed state")
    if args.report:
        data = json.dumps(report, ensure_ascii=False, allow_nan=False).encode("utf8")
        if len(data) > MAX_REPORT:
            raise ValueError("report exceeds 2 MiB")
        export(args.report, data)
    send(dict(report=report))
    if args.auto and report["verdict"] != "pass":
        raise SystemExit(1)


if __name__ == "__main__":
    main()
