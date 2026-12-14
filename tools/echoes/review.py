"""残響の谷向けの Sashiko ワールドレビュー。"""
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
from world_review.cli import main
from world_review.review import Project


PROJECT = Project(
    root=ROOT, game=ROOT / "examples/echoes-of-the-valley",
    tool="valley-world", entry=Path(__file__).resolve(),
    viewpoint={"eye": [39.0, 11.0, 209.0], "yaw": 0.26, "pitch": -0.25,
               "extent": [1280, 720], "fov_y": 58.0, "tick": 240, "terrain_only": False},
    kinds=("tree", "boulder", "bush"),
    title="残響の谷", masked_kinds=("tree", "bush"),
)


if __name__ == "__main__":
    sys.exit(main(PROJECT))
