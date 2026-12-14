"""Validation of the player interface without a desktop or a sound device."""
import base64
import io
import unittest
import wave

from media import Clip, SIZE, Sample
from play import BadChoice, plan, present


class PlayTest(unittest.TestCase):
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
