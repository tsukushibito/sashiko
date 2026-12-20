"""Immutable graph worker. Runs in the declared input view."""

from pathlib import Path
import shutil
import subprocess
import sys

step, out, deps, source = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3]), sys.argv[4]
if step == 'shaders':
    shutil.copytree(step, out / step)
elif step == 'ground':
    import terrain_pack as pack

    if Path('surface/library.json').is_file():
        pack.cook(Path('surface'), out / step)
    else:
        pack.fallback(out / step)
elif step == 'plants':
    import vegetation

    vegetation.cook(Path('plant-source'), out / step)
else:
    subprocess.run(
        [Path('terrain-editor.exe').resolve(), '--source', source, 'stage', step, out, deps], check=True
    )
