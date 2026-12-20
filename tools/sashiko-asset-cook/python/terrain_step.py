"""Hermetic graph worker. All inputs are staged by the project adapter."""
from pathlib import Path
import shutil
import subprocess
import sys

step, out = sys.argv[1], Path(sys.argv[2])
if step == 'terrain':
    case = out / "case"
    subprocess.run([str(Path('terrain-lab.exe').resolve()), '--source', 'source.json',
                    '--workspace', case, 'review', 'publish', '--maps', Path(sys.argv[3])/'ground'],
                   check=True)
    shutil.copytree(case/'world',out/'terrain',ignore=shutil.ignore_patterns('*.lock'))
else:
    shutil.copytree(step,out/step)
