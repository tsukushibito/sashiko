"""The game package must follow the active sound index and no other files."""
from hashlib import sha256
import json
import unittest

import sound


def fixture(name, frames, region):
    data = b"cooked"
    digest = sha256(data).hexdigest()
    entry = dict(version=1, id=name, mode="resident", sha256=digest, file=digest+".flac",
                 rate=48000, channels=2, bits=24, frames=frames, region=region)
    return entry, data


class DeliveryTest(unittest.TestCase):
    def test_obsolete_audio_and_unpublished_indexes_stay_out_of_package(self):
        files = {"audio/private.json": b"{}", "audio/obsolete.flac": b"unused"}
        for names in sound.BANKS.values():
            for name in names:
                frames = sound.LOOPS.get(name, 10)
                entry, data = fixture(name, frames, [0, frames] if name in sound.LOOPS else None)
                files["audio/"+name+".json"] = json.dumps(entry).encode()
                files["audio/"+entry["file"]] = data
        included = sound.files(files.__getitem__)
        self.assertIn("audio/hearth.json", included)
        self.assertNotIn("audio/private.json", included)
        self.assertNotIn("audio/obsolete.flac", included)

    def test_misaligned_stem_or_unsafe_filename_fails_before_payload_read(self):
        frames = sound.LOOPS["petals"]
        item, _ = fixture("petals", frames, [0, frames])
        for edit in [dict(frames=frames-1), dict(region=[5, frames]), dict(file="../raw.flac"),
                     dict(mode="stream"), dict(id="home"), dict(rate=44100)]:
            index = {"petals.json": json.dumps(dict(item, **edit)).encode()}
            with self.subTest(edit), self.assertRaises(ValueError):
                list(sound.clips(["petals"], index.__getitem__))

    def test_damaged_one_shot_is_rejected(self):
        item, _ = fixture("strike", 2000, None)
        files = {"strike.json": json.dumps(item).encode(), item["file"]: b"changed"}
        with self.assertRaisesRegex(ValueError, "damaged audio"):
            list(sound.clips(["strike"], files.__getitem__))


if __name__ == "__main__":
    unittest.main()
