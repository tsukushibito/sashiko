"""Decision protocol fixture for the player interface tests."""
from media import MAX_TICKS, valid_interval

ACTIONS = frozenset("left right up down run jump dodge use pause confirm back".split())
MAX_TURNS = 128
MAX_EVENTS = 4096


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
    check(valid_interval(ticks, fps), "invalid duration or rate")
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
