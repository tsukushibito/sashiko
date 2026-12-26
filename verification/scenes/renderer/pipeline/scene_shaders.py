"""Cook scene shader packages and report each inventory for independent review."""
import hashlib
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[4]


def prepare(tool, scene, profile, backends):
    output = scene / "shaders"
    for backend in dict.fromkeys(backends):
        options = ["--profile", profile, "--backend", backend, "--output", output]
        subprocess.run([*tool, "shader", "package", *options,
                        "--source", ROOT / "crates/sashiko-renderer-pbr/standard-shaders"],
                       cwd=ROOT, check=True)
        subprocess.run([*tool, "shader", "material", *options, "--scene", scene],
                       cwd=ROOT, check=True)
        review = output / f"materials-{backend}.review"
        pin = hashlib.sha256(review.read_bytes()).hexdigest()
        print(f"After reviewing {review}, build scene-viewer with SASHIKO_MATERIALS_{backend.upper()}_SHA256={pin}")
