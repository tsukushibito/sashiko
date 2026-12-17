"""CPU-only media contract tests. No game, window or audio device needed."""
import dataclasses
import io
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import av
import numpy as np

from media import Clip, HZ, RATE, SIZE, Sample, export


class MediaTest(unittest.TestCase):
    def make_clip(self, fps=15, count=3):
        rgb = bytes(SIZE[0] * SIZE[1] * 3)
        pcm = np.zeros((RATE // fps, 2), dtype="<i2")
        pcm[0] = [-32768, 32767]
        pcm[-1] = [100, -200]
        return Clip(17, fps, tuple(Sample(17 + (i + 1) * (HZ // fps), i + 31, rgb,
                                          pcm.tobytes(), 0) for i in range(count)))

    def test_exact_stereo_across_packet_boundaries(self):
        for fps in (15, 30):
            with self.subTest(fps=fps):
                clip = self.make_clip(fps)
                data = clip.encode()
                with av.open(io.BytesIO(data)) as source:
                    self.assertEqual(source.streams.video[0].frames, 3)
                    samples = np.concatenate([f.to_ndarray() for f in source.decode(audio=0)], axis=1)
                self.assertEqual(samples.shape, (2, 3 * RATE // fps))
                self.assertEqual(samples[:, 0].tolist(), [-32768, 32767])
                self.assertEqual(samples[:, -1].tolist(), [100, -200])
                self.assertEqual(clip.levels()["peak"], 1.0)

    def test_gap_short_audio_and_still_are_not_valid_movies(self):
        clip = self.make_clip()
        frame = clip.samples[0]
        for change in (dict(tick=21 + 1), dict(pcm=frame.pcm[:-4]), dict(tick=17, pcm=b"")):
            with self.assertRaises(ValueError):
                Clip(17, 15, (dataclasses.replace(frame, **change),)).encode()

    def test_rate_change_holds_the_image_but_does_not_repeat_audio(self):
        slow = self.make_clip(15, 1).samples[0]
        fast = dataclasses.replace(self.make_clip(30, 1).samples[0], tick=23, frame=35)
        clip = Clip(17, 30, (slow, fast))
        with av.open(io.BytesIO(clip.encode())) as source:
            self.assertEqual(source.streams.video[0].frames, 3)
            self.assertEqual(sum(f.samples for f in source.decode(audio=0)), 4800)

    def test_failed_export_leaves_no_partial_media(self):
        with TemporaryDirectory() as directory:
            target = Path(directory) / "clip.mp4"
            handle = target.open("xb")
            with patch.object(Path, "open", return_value=handle), \
                    patch.object(handle, "write", side_effect=OSError("disk full")), \
                    self.assertRaises(OSError):
                export(target, b"clip")
            self.assertTrue(handle.closed)
            self.assertEqual(list(Path(directory).iterdir()), [])

    def test_exports_never_overwrite(self):
        with TemporaryDirectory() as directory:
            target = Path(directory) / "clip.mp4"
            export(target, b"original")
            with self.assertRaises(FileExistsError):
                export(target, b"replacement")
            self.assertEqual(target.read_bytes(), b"original")


if __name__ == "__main__":
    unittest.main()
