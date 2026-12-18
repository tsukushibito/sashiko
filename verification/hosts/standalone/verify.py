"""Build a separate game with just the runtime sources and Cargo compatibility patch."""

import argparse
import os
from pathlib import Path
import shutil
import subprocess

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]


def runtime_manifest(text):
    """Omit development-only tables from the copied engine manifests."""
    lines = []
    skip = False
    for line in text.splitlines(keepends=True):
        header = line.strip()
        if header.startswith("["):
            skip = header in {
                "[[bench]]", "[[test]]", "[[example]]", "[dev-dependencies]"
            } or header.endswith(".dev-dependencies]")
        if not skip:
            lines.append(line)
    return "".join(lines)


def stage(engine, game):
    workspace = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    header = '[workspace]\nmembers = ["crates/*"]\nresolver = "3"\n\n'
    (engine / "Cargo.toml").write_text(
        header + workspace[workspace.index("[workspace.package]"):], encoding="utf-8"
    )
    paths = subprocess.check_output(
        ["git", "ls-files", "-z", "--", "crates", "compat/fontdb"], cwd=ROOT
    ).decode("utf-8")
    for entry in paths.rstrip("\0").split("\0"):
        path = Path(entry)
        if len(path.parts) > 2 and path.parts[2] in {"tests", "examples", "benches"}:
            continue
        target = engine / path
        target.parent.mkdir(parents=True, exist_ok=True)
        if path.name == "Cargo.toml":
            text = (ROOT / path).read_text(encoding="utf-8")
            target.write_text(runtime_manifest(text), encoding="utf-8")
        else:
            shutil.copyfile(ROOT / path, target)
    (game / "src").mkdir(parents=True)
    shutil.copyfile(HERE / "main.rs", game / "src/main.rs")
    shutil.copyfile(HERE / "game.toml", game / "Cargo.toml")
    for root in (engine, game):
        # Seed both independent lockfiles with the versions tested by the repository.
        shutil.copyfile(ROOT / "Cargo.lock", root / "Cargo.lock")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory under this issue's scratch")
    args = parser.parse_args()
    args.output.mkdir(parents=True)
    engine = args.output / "engine"
    game = args.output / "game"
    engine.mkdir()
    stage(engine, game)
    os.environ.setdefault("CARGO_TARGET_DIR", str(ROOT / "target"))
    subprocess.run(["cargo", "check", "--offline", "--workspace"], cwd=engine, check=True)
    subprocess.run(["cargo", "run", "--offline"], cwd=game, check=True)
    subprocess.run(["cargo", "check", "--frozen", "--features", "desktop"], cwd=game, check=True)


if __name__ == "__main__":
    main()
