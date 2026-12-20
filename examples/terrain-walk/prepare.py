"""Cook from a project-owned library or the portable fallback."""
from pathlib import Path
import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[2]/"tools/sashiko-asset-cook/python"))
import terrain_project
terrain_project.main(Path(__file__).resolve().parent)
