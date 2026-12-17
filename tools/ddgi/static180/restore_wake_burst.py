"""Restore the Sponza response experiment in a fresh task-runs directory."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import zipfile


ROOT = Path(__file__).resolve().parents[3]
ARCHIVE = ROOT / "docs/verification/lighting/ddgi/sponza-ddgi-wake-burst-evidence.zip"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", required=True, help="new child of task-runs in the baseline checkout")
    parser.add_argument("--fixture", required=True, type=Path, help="regenerated Sponza input directory")
    args = parser.parse_args()
    name = args.directory
    parent = (ROOT / "task-runs").resolve()
    dest = (parent / name).resolve()
    if (not re.fullmatch(r"sashiko-[a-z0-9]+(?:\.[0-9]+)*", name)
            or dest != parent / name or dest.exists()):
        parser.error("choose the current issue ID with a new directory directly inside task-runs")
    with zipfile.ZipFile(ARCHIVE) as archive:
        manifest = json.loads(archive.read("restore.json"))
        sources = {}
        for target, (source, digest) in manifest["copies"].items():
            # Only the suffix below the old fixture root identifies a file in the new input.
            relative = Path(source)
            if relative.parts[:1] == ("task-runs",):
                path = args.fixture / relative.relative_to("task-runs/sashiko-xc2n/sponza")
            else:
                path = ROOT / relative
            if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
                raise ValueError(f"restore from the documented baseline with its fixture: {source}")
            sources[target] = path
        for entry in archive.namelist():
            if entry == "restore.json":
                continue
            target = (dest / entry).resolve()
            if not target.is_relative_to(dest):
                raise ValueError(entry)
            archive.extract(entry, dest)
        for target, source in sources.items():
            path = (dest / target).resolve()
            if not path.is_relative_to(dest):
                raise ValueError(target)
            path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, path)
    for path in (dest / "near-distance").rglob("Cargo.toml"):
        contents = path.read_text(encoding="utf-8")
        contents = contents.replace("@TASK_ROOT@", dest.as_posix()).replace("@REPO_ROOT@", ROOT.as_posix())
        path.write_text(contents, encoding="utf-8")
    print(dest / "wake-burst")


if __name__ == "__main__":
    main()
