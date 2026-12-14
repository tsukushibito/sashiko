"""Project adapters compile to private snapshots. Publish one complete generation at a time."""
from contextlib import contextmanager
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


def atomic_write(path, data):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as file:
        tmp = Path(file.name)
        try:
            file.write(data)
            file.flush()
            os.fsync(file.fileno())
        except BaseException:
            file.close()
            tmp.unlink(missing_ok=True)
            raise
    try:
        os.replace(tmp, path)
    finally:
        tmp.unlink(missing_ok=True)


@contextmanager
def exclusive(path):
    """Process lifetime lock. A crash releases the lock, including on Windows."""
    with path.open("a+b") as f:
        f.seek(0)
        if os.name == "nt":
            import msvcrt
            msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(f.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield


def generation(read):
    """Validate and list only the active files in a directory or package."""
    revision = read("current").decode("ascii").strip()
    if not re.fullmatch("[a-f0-9]{64}", revision):
        raise ValueError("invalid world revision")
    index = revision + "/index.json"
    raw = read(index)
    if sha256(raw).hexdigest() != revision:
        raise ValueError("damaged world index")
    manifest = json.loads(raw)
    if manifest["version"] != 1:
        raise ValueError("unsupported world version")
    files = ["current", index]
    for chunk in manifest["chunks"]:
        x, z = chunk["cell"]
        layer = chunk["layer"]
        if (layer not in ("terrain", "placements")
                or not all(type(v) is int and 0 <= v <= 65535 for v in (x, z))):
            raise ValueError("invalid chunk address")
        name = f"{revision}/{x}-{z}-{layer}.bin"
        data = read(name)
        if (name in files or not data or len(data) != chunk["bytes"]
                or sha256(data).hexdigest() != chunk["hash"]):
            raise ValueError(f"invalid world chunk {name}")
        files.append(name)
    return revision, files


def verify(root):
    return generation(lambda name: (root / name).read_bytes())[0]


def publish(snapshot, root, expected=None):
    """Copy into the destination volume before a single pointer replacement."""
    revision, files = generation(lambda name: (snapshot / name).read_bytes())
    root.mkdir(parents=True, exist_ok=True)
    with exclusive(root / ".publish.lock"):
        if expected is not None and verify(root) != expected:
            raise ValueError("active world changed since preview")
        dest = root / revision
        if not dest.exists():
            with tempfile.TemporaryDirectory(dir=root) as folder:
                staging = Path(folder)
                (staging / revision).mkdir()
                for name in files:
                    shutil.copyfile(snapshot / name, staging / name)
                if verify(staging) != revision:
                    raise ValueError("staged world revision changed")
                (staging / revision).rename(dest)
        pointer = (revision + "\n").encode("ascii")
        generation(lambda name: pointer if name == "current" else (root / name).read_bytes())
        atomic_write(root / "current", pointer)
    return revision


def compile_world(adapter, source, output, operations):
    result = subprocess.run([adapter, source, output], input=json.dumps(operations).encode(),
                            capture_output=True, check=False)
    if result.returncode:
        raise ValueError(result.stderr.decode("utf-8", "replace").strip())
    report = json.loads(result.stdout)
    if verify(output / "world") != report["revision"]:
        raise ValueError("compiler revision mismatch")
    return report


def build_adapter(root, game, name, offline=False):
    cmd = ["cargo", "build", "--locked", "-p", game.name, "--features", "world-tools",
           "--bin", name, "--target-dir", str(root / "target")]
    if offline:
        cmd.append("--offline")
    subprocess.run(cmd, cwd=root, check=True)
    return root / "target/debug" / (name + (".exe" if os.name == "nt" else ""))


def prepare_world(root, game, name, assets, offline):
    adapter = build_adapter(root, game, name, offline)
    with exclusive(game / ".world.sashiko-edit.lock"), tempfile.TemporaryDirectory(dir=assets) as tmp:
        if (game / ".world-transaction").exists():
            raise ValueError("finish the interrupted world review publication first")
        output = Path(tmp) / "build"
        compile_world(adapter, game / "world", output, [])
        publish(output / "world", assets / "world")
