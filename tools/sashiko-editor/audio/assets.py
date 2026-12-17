"""Cooked library, optimistic loop edits and atomic publication of mixer settings."""
from dataclasses import dataclass
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from .client import ROOT


@dataclass(frozen=True)
class Document:
    path: Path
    stamp: int
    original: bytes
    meta: dict

    @classmethod
    def open(cls, path):
        stamp = path.stat().st_mtime_ns
        original = path.read_bytes()
        return cls(path, stamp, original, json.loads(original))

    def set_loop(self, a, b):
        from scene import edit_lock
        if not 0 <= a < b <= self.meta["frames"]:
            raise ValueError("Invalid loop")
        with edit_lock(self.path):
            if self.path.read_bytes() != self.original:
                raise ValueError("Reload the changed asset")
            publish(self.path, dict(self.meta, region=[a, b], generation=self.meta["generation"] + 1))


def manifests(folder, search):
    query = search.casefold()
    for path in sorted(folder.glob("*.json")):
        if query not in path.stem.casefold():
            continue
        try:
            metadata = json.loads(path.read_bytes())
        except (OSError, ValueError):
            continue
        if isinstance(metadata, dict) and "packets" in metadata:
            yield path


def cook(source, folder):
    name = Path(source).stem.replace(" ", "_")
    path = folder / (name + ".json")
    if path.exists():
        raise ValueError("Choose a unique clip name")
    result = subprocess.run([sys.executable, "-B", str(ROOT / "tools/sashiko-audio-studio/cook.py"),
                             source, str(folder), name], capture_output=True, text=True)
    if result.returncode:
        raise ValueError(result.stderr)
    return path


def load_mix(folder):
    path = folder / "mix.sashiko"
    return json.loads(path.read_bytes()) if path.exists() else None


def publish(path, data):
    content = json.dumps(data, indent=2).encode()
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as file:
        temp = Path(file.name)
        file.write(content)
    try:
        os.replace(temp, path)
    finally:
        temp.unlink(missing_ok=True)
