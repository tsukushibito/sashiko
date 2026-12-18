"""Cook the selected procedural PBR profiles and verify independent SHA-256 pins."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/sashiko-cli/python"))
import material_package as materials


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--project", choices=["all", *materials.PROJECTS], default="all")
    parser.add_argument("--backend", choices=["native", *materials.NATIVE], default="native")
    parser.add_argument("--sdk", type=Path)
    parser.add_argument("--verify", action="store_true", help="Check the plan and existing files without DXC")
    args = parser.parse_args()
    projects = materials.PROJECTS if args.project == "all" else [args.project]
    backends = materials.NATIVE if args.backend == "native" else [args.backend]
    command = ["cargo", "run", "--quiet", "--locked", "-p", "sashiko-asset-cook", "--", "shader"]
    for project in projects:
        profile, root = materials.PROJECTS[project]
        for backend in backends:
            flags = ["--profile", profile, "--backend", backend]
            if not args.verify:
                sdk = ["--sdk", args.sdk] if args.sdk else []
                subprocess.run([*command, "material", *flags, "--output", root, *sdk],
                               cwd=materials.ROOT, check=True)
            plan = subprocess.check_output([*command, "material-plan", *flags], cwd=materials.ROOT)
            modules = materials.verify(root, backend, materials.pin(project, backend))
            if modules != json.loads(plan).keys():
                raise ValueError(f"{project} {backend} material stages differ from the profile")
            print(f"Verified {len(modules)} {backend} stages for {project}.", flush=True)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"material cook: {error}")
