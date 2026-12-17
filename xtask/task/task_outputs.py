"""Inspect one issue's scratch space. Only the integrator applies cleanup after closure."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys


def main_checkout():
    root = Path(__file__).resolve().parents[2]
    common = Path(subprocess.check_output(
        ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"],
        cwd=root, text=True, encoding="utf-8",
    ).strip()).resolve(strict=True)
    if common.name != ".git" or not (common.parent / ".beads").is_dir():
        raise ValueError("expected a Sashiko main checkout with Beads")
    return common.parent


def check_directory(path):
    info = path.lstat()
    if (not stat.S_ISDIR(info.st_mode)
            or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
            or path.resolve(strict=True) != path or os.path.ismount(path)):
        raise ValueError(f"unsafe directory: {path}")


def size(path):
    total = 0
    with os.scandir(path) as entries:
        for entry in entries:
            info = entry.stat(follow_symlinks=False)
            if (entry.name.lower() in {".git", ".beads"}
                    or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT):
                raise ValueError(f"review nested repository or link: {entry.path}")
            if stat.S_ISREG(info.st_mode):
                total += info.st_size
            elif stat.S_ISDIR(info.st_mode):
                if os.path.ismount(entry.path):
                    raise ValueError(f"mounted directory: {entry.path}")
                total += size(entry.path)
            else:
                raise ValueError(f"unexpected file type: {entry.path}")
    return total


def targets(root, issue):
    if not re.fullmatch(r"sashiko-[a-z0-9]+(?:\.[0-9]+)*", issue):
        raise ValueError("expected one exact Sashiko issue ID")
    for parts in [("task-runs", issue), ("target", "isolated", issue)]:
        path = root
        for part in parts:
            path = path / part
            try:
                check_directory(path)
            except FileNotFoundError:
                break
        else:
            yield path


def check_closed(root, issue):
    def read(*args):
        return json.loads(subprocess.check_output(
            ["bd", *args, "--readonly", "--json"], cwd=root,
        ))

    rows = read("show", issue)
    if len(rows) != 1 or rows[0]["id"] != issue or rows[0]["status"] != "closed":
        raise ValueError(f"expected a closed issue: {issue}")
    # Older open issues may still have live paths in their notes.
    reference = re.compile(r"(?:task-runs|target/isolated)/" + re.escape(issue)
                           + r"(?![a-z0-9-]|\.\d)", re.IGNORECASE)
    for row in read("list", "--flat", "--limit", "0", "--status", "open,in_progress,blocked,deferred"):
        if reference.search(re.sub(r"[\\/]+", "/", json.dumps(row, ensure_ascii=False))):
            raise ValueError(f"check outstanding reference in {row['id']}")


def cleanup(root, issue, apply):
    paths = list(targets(root, issue))
    for path in paths:
        print(f"{size(path):>14,} bytes  {path}")
    if not paths:
        print("No task outputs found.")
    elif apply:
        check_closed(root, issue)
        if list(targets(root, issue)) != paths:
            raise ValueError("output directories changed during inspection")
        for path in paths:
            shutil.rmtree(path)
            print(f"Removed {path}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("issue")
    parser.add_argument("--apply", action="store_true",
                        help="delete after confirming delivery and stopping all jobs and readers")
    args = parser.parse_args()
    try:
        cleanup(main_checkout(), args.issue, args.apply)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"Cleanup stopped: {error}")
