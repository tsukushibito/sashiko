"""Bundle hash-addressed Sashiko audio. The game only sees ordinary cook.py outputs."""
from pathlib import Path
import tempfile
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED, ZIP_STORED

from cook import cook


def bank(path, sources, loops):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        folder = Path(tmp)
        for name, source in sorted(sources.items()):
            cook(source, folder, name, "resident",
                 [0, loops[name]] if name in loops else None, generation=1)
        with ZipFile(folder / "bank.tmp", "w") as z:
            for entry in sorted(folder.iterdir()):
                if entry.suffix in (".json", ".flac"):
                    info = ZipInfo(entry.name)
                    info.create_system = 0
                    info.compress_type = ZIP_DEFLATED if entry.suffix == ".json" else ZIP_STORED
                    z.writestr(info, entry.read_bytes())
        (folder / "bank.tmp").replace(path)
