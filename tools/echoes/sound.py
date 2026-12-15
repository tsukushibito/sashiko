"""Stage just the mastered clips. Building a game never downloads raw audio."""
from hashlib import sha256
import json
from pathlib import Path
import re
from zipfile import ZipFile, is_zipfile

RATE = 48000
BAR = RATE * 12 // 5  # four beats at 100 BPM
LOOPS = {"hearth": 56*BAR, "petals": 56*BAR, "guardian": 20*BAR, "home": 24*BAR, "wind": 38*RATE}
BANKS = {
    "meadow": ["hearth", "petals"],
    "guardian": ["guardian"],
    "home": ["home"],
    "effects": [
        *(f"{kind}{i}" for kind in ("grass", "grit", "rock") for i in range(6)),
        *(f"{kind}{i}" for kind in ("dodge", "stone") for i in range(3)),
        "leap", "land", "warning", "strike", "hurt", "passage", "echo0", "echo1",
        "award", "seal", "release", "relic", "finale", "miss", "move", "enter", "back", "wind",
    ],
}


def clips(names, read):
    """Validate logical names, durations and bytes at the package boundary."""
    for name in names:
        index = name + ".json"
        data = read(index)
        item = json.loads(data)
        digest = item["sha256"]
        if (item["version"] != 1 or not re.fullmatch("[0-9a-f]{64}", digest)
                or item["file"] != digest+".flac"
                or (item["id"], item["mode"], item["rate"], item["bits"], item["channels"])
                != (name, "resident", RATE, 24, 2)):
            raise ValueError(f"invalid audio index {name}")
        frames = item["frames"]
        if type(frames) is not int:
            raise ValueError(f"invalid frame count {name}")
        if name in LOOPS:
            if frames != LOOPS[name] or item["region"] != [0, frames]:
                raise ValueError(f"invalid loop {name}")
        elif not 0 < frames <= 8*RATE or item["region"] is not None:
            raise ValueError(f"invalid one-shot {name}")
        audio = read(item["file"])
        if sha256(audio).hexdigest() != digest:
            raise ValueError(f"damaged audio {name}")
        yield item["file"], audio
        yield index, data


def prepare(banks, out):
    folder = Path(out) / "audio"
    folder.mkdir(parents=True, exist_ok=True)
    for bank, names in BANKS.items():
        path = Path(banks) / f"{bank}.zip"
        if not is_zipfile(path):
            raise ValueError(f"missing {path}, run git lfs pull --include='examples/echoes-of-the-valley/sound/banks/**'")
        with ZipFile(path) as archive:
            for name, content in clips(names, archive.read):
                (folder / name).write_bytes(content)


def files(read):
    names = [n for group in BANKS.values() for n in group]
    return sorted({"audio/"+file for file, _ in clips(names, lambda key: read("audio/"+key))})
