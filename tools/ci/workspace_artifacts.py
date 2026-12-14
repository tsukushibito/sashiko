"""Reuse Windows Cargo release outputs, including linked test executables.

The immutable snapshot key covers Git inputs except known prose and the
explicitly listed portable crate sources. If a portable crate changes,
discard its products and all reverse dependents before reusing the build.
Cargo still discovers, links when necessary, and executes the original suite.
"""

import argparse
import hashlib
import json
import os
import subprocess
from pathlib import Path, PurePosixPath

from select_checks import is_prose


PORTABLE = {"sashiko-math", "sashiko-physics", "sashiko-animation-character"}
RECORD = Path("target/ci-workspace-inputs.json")


def inventory(entries):
    fixed = hashlib.sha256()
    sources = {name: hashlib.sha256() for name in PORTABLE}
    tracked = []
    for entry in entries.split(b"\0"):
        if not entry:
            continue
        _, raw = entry.split(b"\t", 1)
        path = PurePosixPath(os.fsdecode(raw))
        # Keep excluded files at their real checkout time. Only verified
        # inputs may receive an old mtime when preparing a linked cache hit.
        if is_prose(path):
            continue
        tracked.append(path)
        parts = path.parts
        if (len(parts) >= 4 and parts[0] == "crates" and parts[1] in PORTABLE
                and parts[2] in {"src", "tests"} and path.suffix == ".rs"):
            digest = sources[parts[1]]
        else:
            digest = fixed
        digest.update(entry + b"\0")
    return fixed.hexdigest(), {name: h.hexdigest() for name, h in sources.items()}, tracked


def dependents(metadata, changed):
    packages = {p["id"]: p["name"] for p in metadata["packages"]}
    dirty = {key for key, name in packages.items() if name in changed}
    while True:
        new = {n["id"] for n in metadata["resolve"]["nodes"] if dirty.intersection(n["dependencies"])}
        if new <= dirty:
            return sorted({packages[key] for key in dirty})
        dirty.update(new)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["key", "prepare"])
    parser.add_argument("--hit", action="store_true")
    args = parser.parse_args()
    fixed, sources, tracked = inventory(subprocess.check_output(["git", "ls-tree", "-rz", "HEAD"]))
    context = [fixed, hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
               str(Path.cwd().resolve()), subprocess.check_output(["rustc", "-vV"]).decode(),
               *[os.environ.get(k) for k in ("ImageOS", "ImageVersion", "FEATURES", "RUSTFLAGS",
                                              "CARGO_ENCODED_RUSTFLAGS", "CARGO_INCREMENTAL",
                                              "CARGO_HOME", "RUSTUP_HOME")]]
    key = hashlib.sha256(json.dumps(context).encode()).hexdigest()
    if args.mode == "key":
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf8") as output:
            print("digest=" + key, file=output)
        return
    if args.hit:
        saved = json.loads(RECORD.read_text(encoding="utf8"))
        if saved["key"] != key:
            raise ValueError("Restored Cargo build inputs do not match the snapshot key")
        changed = {name for name, digest in sources.items() if saved["sources"].get(name) != digest}
        if changed:
            metadata = json.loads(subprocess.check_output([
                "cargo", "metadata", "--locked", "--format-version", "1",
                "--no-default-features", "--features", os.environ["FEATURES"]]))
            packages = dependents(metadata, changed)
            print("Rebuilding changed crates and their consumers:", ", ".join(packages), flush=True)
            subprocess.run(["cargo", "clean", "--release", *[arg for name in packages
                           for arg in ("--package", name)]], check=True)
        # A fresh checkout timestamps every source as newer than the archive.
        # Only backdate verified identical blobs; changed/deleted package
        # outputs were explicitly invalidated above, including consumers.
        for rel in tracked:
            if len(rel.parts) >= 2 and rel.parts[0] == "crates" and rel.parts[1] in changed:
                continue
            path = Path(rel)
            if not path.is_symlink() and path.is_file():
                os.utime(path, (946684800, 946684800))
    RECORD.parent.mkdir(exist_ok=True)
    RECORD.write_text(json.dumps({"key": key, "sources": sources}), encoding="utf8")


if __name__ == "__main__":
    main()
