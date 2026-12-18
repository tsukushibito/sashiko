"""Build the workspace WGSL bridge once before dispatching parallel jobs."""
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
CRATE = ROOT / "tools/crates/sashiko-wgsl"


def build():
    result = subprocess.run(
        ["cargo", "build", "--locked", "-p", "sashiko-wgsl", "--message-format=json-render-diagnostics"],
        cwd=ROOT, stdout=subprocess.PIPE, check=True,
    )
    for line in result.stdout.splitlines():
        artifact = json.loads(line)
        if artifact.get("executable") and artifact["target"]["name"] == "sashiko-wgsl":
            return Path(artifact["executable"])
    raise RuntimeError("missing sashiko-wgsl binary")


def generate(tool, native, out, work, validator="spirv-val", mode="standard"):
    subprocess.run([tool, mode, native, out, validator, work], check=True)
    return out.read_bytes()


def validate(tool, native, source):
    subprocess.run([tool, "validate", native, source], check=True)
