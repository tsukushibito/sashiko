"""Install the pinned Windows x64 lightmappers inside the workspace .tools directory."""
import hashlib
import shutil
import tempfile
import urllib.request
import zipfile
from pathlib import Path

TOOLS = Path(__file__).resolve().parents[2] / ".tools"
PACKAGES = (
    ("https://github.com/z3y/glim/releases/download/v0.15.1/io.github.z3y.glim-0.15.1.zip",
     "a84fb86cbdc1917076ac14af0b90b47f6d33250d40dfe106b3985888d132632f",
     "Editor/glim.dll", "glim-binary-0.15.1", "97a2e9a1e97e51d28da161b253052523c0976038336fb3b453a92be053ef9568"),
    ("https://github.com/godotengine/godot-builds/releases/download/4.6.3-stable/Godot_v4.6.3-stable_win64.exe.zip",
     "e39986a178d585ce7ac198fb8de6ea436366dc0cc00e594810c2e3e104c04b90",
     "Godot_v4.6.3-stable_win64.exe", "godot-4.6.3", "ef90e929ba1a6a4322860285d97f40f4aa349c90329a91b0e8b55b8df0f4cb00"),
)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def install(url, archive_hash, member, directory, binary_hash):
    target = TOOLS / directory / member
    if target.exists():
        if digest(target) != binary_hash:
            raise ValueError(f"unexpected existing binary: {target}")
        return
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target.parent) as tmp:
        archive = Path(tmp) / "download.zip"
        cached = TOOLS / url.rsplit("/", 1)[1]
        if cached.exists():
            archive = cached
        else:
            with urllib.request.urlopen(url, timeout=120) as source, archive.open("wb") as dst:
                shutil.copyfileobj(source, dst)
        if digest(archive) != archive_hash:
            raise ValueError(f"unexpected package digest: {url}")
        binary = Path(tmp) / "binary"
        with zipfile.ZipFile(archive) as package, package.open(member) as src, binary.open("wb") as dst:
            shutil.copyfileobj(src, dst)
        if digest(binary) != binary_hash:
            raise ValueError(f"unexpected binary in {url}")
        binary.replace(target)


if __name__ == "__main__":
    for package in PACKAGES:
        install(*package)
        print("Verified", package[3])
