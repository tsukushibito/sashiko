"""Stage the shared stages and the approved two-sided material. Geometry and motion are procedural."""
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools/sashiko-cli/python"))
from desktop_package import shaders


if __name__ == "__main__":
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=False)
    shaders(output, "frame")
