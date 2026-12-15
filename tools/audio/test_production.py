"""Offline tests. Run with the optional production requirements."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from xml.etree import ElementTree
from zipfile import ZipFile

import mido
import numpy as np
import soundfile as sf

from produce import excerpt
from production.audit import delivery, levels
from production.banks import bank
from production.dsp import RATE, add, edges, reverb, stereo, time
from production.notation import midi_file, sheet
from production.render import analyze, write
from production.score import PPQ, Song, melody


class ScoreTest(unittest.TestCase):
    def test_retrograde_and_augmentation_preserve_shared_attacks(self):
        phrase = melody("D4+F#4:1/2@85 -:1/2 E4:3")
        self.assertEqual(phrase.length, 4*PPQ)
        notes = phrase.reverse().stretch(2).transpose(-12).notes
        self.assertEqual([(n.key, n.tick, n.length) for n in notes],
                         [(52, 0, 6*PPQ), (54, 7*PPQ, PPQ), (50, 7*PPQ, PPQ)])
        with self.assertRaises(ValueError):
            melody("C4 G4 | C4:4")
        with self.assertRaises(ValueError):
            melody("D4:1/7")

    def test_daw_markers_and_ties_survive_bar_lines(self):
        s = Song("line", "橋", 2, 100, 0, sections={2: "岸"})
        p = s.part("Flute", "air", "voice")
        p.play(1, "C5+E5:2", beat=3)
        p.play(2, "D5:1", beat=.5)
        s.check()
        with TemporaryDirectory() as tmp:
            path = Path(tmp)
            midi_file(s, path/"line.mid")
            sheet(s, path/"line.musicxml")
            f = mido.MidiFile(path/"line.mid", charset="utf-8")
            self.assertAlmostEqual(f.length, 4.8)
            self.assertEqual([(m.text, m.time) for m in f.tracks[0] if m.type == "marker"],
                             [("岸", 4*PPQ)])
            bars = ElementTree.parse(path/"line.musicxml").findall("part/measure")
            self.assertEqual(len(bars), 2)
            self.assertEqual(len(bars[0].findall("note/tie[@type='start']")), 2)
            self.assertEqual(len(bars[1].findall("note/tie[@type='stop']")), 2)
            self.assertEqual(bars[1].findtext("backup/duration"), str(PPQ*4))
        p.add(2, 3, "D5", 2)
        with self.assertRaises(ValueError):
            s.check()


class ProductionTest(unittest.TestCase):
    def test_preroll_and_full_decay_are_folded_back(self):
        audio = np.zeros(4)
        add(audio, np.arange(1, 11), -1, loop=True)
        np.testing.assert_equal(audio, [18, 10, 12, 15])
        pulse = np.zeros((RATE, 2), np.float32)
        pulse[-1] = 1
        wet = reverb(pulse, .25, loop=True)
        self.assertGreater(np.linalg.norm(wet[:RATE//2]), .1)
        self.assertLess(np.linalg.norm(wet[RATE//2:]), 1e-4)
        np.testing.assert_array_equal(wet, reverb(pulse, .25, loop=True))

    def test_invalid_levels_and_unfaded_prints_fail(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp)/"x.flac"
            for sample in [1., np.nan, np.inf]:
                with self.assertRaises(ValueError):
                    write(path, np.full((4, 2), sample))
            x = stereo(.25*np.cos(time(1)*440*2*np.pi))
            write(path, x)
            with self.assertRaisesRegex(ValueError, "unfaded"):
                levels(path, RATE, False)
            write(path, edges(x))
            levels(path, RATE, False)

    def test_loop_bank_matches_its_quantized_print(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp)
            sample = path/"test.flac"
            write(sample, stereo(.1*np.sin(time(1)*440*2*np.pi)))
            x, _ = levels(sample, RATE, True)
            for filename in ["a.zip", "b.zip"]:
                bank(path/filename, {"loop": sample}, {"loop": RATE})
            self.assertEqual((path/"a.zip").read_bytes(), (path/"b.zip").read_bytes())
            with ZipFile(path/"a.zip") as archive:
                delivery(archive, "loop", x, True)
                with self.assertRaises(ValueError):
                    delivery(archive, "loop", x, False)

    def test_bar_selection_and_matched_reference(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp)
            song = dict(bars=2, bpm=120, beats=4, file="mix.flac",
                        tracks=[dict(label="Keys", file="keys.flac")])
            x = stereo(.1*np.sin(time(4)*440*2*np.pi))
            x[:RATE*2] = 0
            write(path/"keys.flac", x)
            write(path/"mix.flac", x*.25)
            excerpt(path, song, "2:2", ["Keys", "Keys"], path/"mix.flac")
            a, b = (sf.read(path/name, dtype="float32")[0] for name in ["A.wav", "B.wav"])
            self.assertEqual(len(a), RATE*2)
            self.assertAlmostEqual(float(a.max()), .1, places=5)
            self.assertEqual(analyze(a)["lufs"], analyze(b)["lufs"])
            with self.assertRaises(ValueError):
                excerpt(path, song, "1:1", None, path/"mix.flac")


if __name__ == "__main__":
    unittest.main()
