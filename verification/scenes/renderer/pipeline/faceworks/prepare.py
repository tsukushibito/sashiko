"""Verify the locally acquired media, then run the normal Sashiko project cook."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

from reference import checkout

SCRIPTS = Path(__file__).resolve().parent


def checksum(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def prepare(work, cook, output):
    work.mkdir(parents=True, exist_ok=True)
    media = checkout(work) / "samples/media"
    pins = json.loads((SCRIPTS / "assets.json").read_bytes())
    files = {}
    for name, expected in pins.items():
        path = media / name
        data = path.read_bytes()
        if path.suffix == ".obj":
            data = data.replace(b"\r\n", b"\n")
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"Wrong FaceWorks input: {name}")
        files[name] = path
    files.update({name: SCRIPTS / name for name in ("cook.py", "shots.py", "optics.py")})
    # The project store verifies the exact working-tree bytes (including local
    # line endings) when copying the source snapshot into its scratch space.
    project = work / "faces.toml"
    spec = [
        "version = 1",
        "[steps.heads]",
        'command = ["{python}", "{input}/cook.py", "{out}/heads"]',
        'toolchain = ["{python}", "-c", "import sys, PIL, cv2, numpy; print(sys.version, PIL.__version__, cv2.__version__, numpy.__version__)"]',
        'outputs = ["heads"]',
        "[steps.heads.external]",
    ]
    for name, path in files.items():
        spec.append(f'{json.dumps(name)} = {{path = {json.dumps(path.as_posix())}, sha256 = "{checksum(path)}"}}')
    spec += ["[targets.faces]", 'files = { "." = "heads:heads" }']
    project.write_text("\n".join(spec) + "\n", encoding="utf8")
    subprocess.run([cook, "export", "--project", project, "--target", "faces",
                    "--output", output or work / "assets"], check=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("work", type=Path)
    cli.add_argument("--cook", default="sashiko-asset-cook")
    cli.add_argument("--output", type=Path)
    args = cli.parse_args()
    prepare(args.work.resolve(), args.cook, args.output)
