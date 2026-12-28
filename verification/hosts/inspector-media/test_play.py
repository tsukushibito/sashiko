"""Validation of the player interface without a desktop or a sound device."""
import base64
import io
import queue
import unittest
import wave
from unittest.mock import patch

from media import Clip, MediaSession, SIZE, Sample, present
from play import BadChoice, Play, plan
from transport import Session


class PlayTest(unittest.TestCase):
    def test_only_window_startup_allows_a_slow_reply(self):
        def delayed(timeout):
            if timeout < 75:
                raise queue.Empty
            return '{"id":"1","ok":true,"result":{"ready":true}}'

        with patch("transport.subprocess.Popen") as launch:
            launch.return_value.stdout = io.StringIO()
            launch.return_value.wait.return_value = 0
            with Session("game", ["--small"]) as game, patch.object(game.responses, "get", delayed):
                self.assertTrue(game.call("hello")["ready"])
                with self.assertRaisesRegex(TimeoutError, "step"):
                    game.call("step", ticks=1)
            launch.return_value.stdout = io.StringIO()
            with Session("game") as game, patch.object(game.responses, "get", delayed):
                with self.assertRaisesRegex(TimeoutError, "hello"):
                    game.call("hello")

    def test_hold_transitions_do_not_retrigger_keys(self):
        command = dict(hold=["up", "run"], tap=["jump"], look=[-30, 4], ticks=8)
        ticks, fps, held, events, look, _ = plan(command, {"up", "left"})
        self.assertEqual((ticks, fps, look), (8, 15, [-30, 4]))
        self.assertEqual(events, [("left", False), ("run", True), ("jump", True), ("jump", False)])
        self.assertEqual(plan(dict(hold=["up", "run"]), held)[3], [])
        self.assertEqual(plan({}, held)[3], [("run", False), ("up", False)])

    def test_reject_an_entire_invalid_decision(self):
        for invalid in [dict(ticks=301), dict(ticks=True), dict(ticks=3), dict(fps=0),
                        dict(hold=["sideways"]), dict(tap=["jump", "jump"]), dict(tap=["run"]),
                        dict(tap=["dodge"], hold=["dodge"]), dict(look=[1, float("nan")]),
                        dict(look=[1, 5000]), dict(op="act", trace=True), dict(hold="up")]:
            with self.subTest(invalid=invalid), self.assertRaises(BadChoice):
                plan(invalid, {"run"})

    def test_player_uses_no_state_or_trace_requests(self):
        class PlayerTransport(MediaSession):
            # Replace only the inspector transport. Any accidental state
            # lookup or trace request must fail this test.
            def __init__(self):
                self.tick = 0
                self.expect_window = True

            def call(self, op, **params):
                if op == "hello":
                    return {"state": {"paused": True}, "operations": ["input.devices", "capture",
                            "media.read", "media.history", "media.clip", "media.clear"]}
                if op == "input.record":
                    return {"state": "recording"}
                if op == "capture":
                    return {"job": "j", "requested_tick": "0"}
                if op == "job":
                    return {"state": "recorded", "first_frame": "4", "frames": 1, "fps": 15,
                            "end_tick": "4"}
                if op == "media.clip" and params["trace"] is False:
                    return {"frames": ["4"], "start": "0", "end": "4", "fps": 15}
                if op == "input.stop":
                    return {"ticks": 4, "events": []}
                raise AssertionError((op, params))

            def frame(self, index):
                return Sample(4, index, bytes(SIZE[0] * SIZE[1] * 3), bytes(12800), 0)

        play = Play(PlayerTransport(), "Listen", False)
        decision, clip = play.act(dict(ticks=4))
        again, rewind = play.rewind(dict(start=0))
        self.assertEqual(clip, rewind)
        for result in [decision, again]:
            self.assertFalse(result.keys() & {"state", "events", "inputs"})
        report = play.finish(dict(verdict="inconclusive", summary="A short turn"))
        self.assertNotIn("pictures", report["turns"][0])
        self.assertNotIn("video", report["turns"][0])

    def test_one_image_and_audio_or_movie_are_decodable_without_writing_files(self):
        rgb = bytes(SIZE[0] * SIZE[1] * 3)
        clip = Clip(12, 15, tuple(Sample(12 + 4*i, i, rgb, bytes(4 * 3200), 0)
                                  for i in range(1, 4)))
        preview = present(clip, "frames", 2)
        self.assertEqual([p["tick"] for p in preview["pictures"]], [16, 24])
        self.assertEqual(set(preview), {"pictures", "sound"})
        self.assertNotIn("state", preview)
        with wave.open(io.BytesIO(base64.b64decode(preview["sound"].split(",")[1]))) as wav:
            self.assertEqual((wav.getframerate(), wav.getnchannels(), wav.getnframes()), (48000, 2, 9600))
        self.assertTrue(present(clip, "mp4", 1)["video"].startswith("data:video/mp4;base64,"))
        still = Clip(12, 15, (Sample(12, 2, rgb, b"", 0),))
        self.assertTrue(present(still, "frames", 3)["image"].startswith("data:image/jpeg;base64,"))


if __name__ == "__main__":
    unittest.main()
