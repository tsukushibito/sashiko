"""Limit supplemental CI feature checks to their workspace consumers.

The baseline Clippy jobs still lint every target. For the extra combinations
keep every workspace package providing any requested feature, plus reverse
dependencies, including optional, dev, build and target-specific edges.
"""
import argparse
import json
import subprocess


def affected(packages, features):
    selected = set()
    for feature in features.split(","):
        owners = {p["name"] for p in packages if feature in p["features"]}
        if not owners:
            raise ValueError(f"Unknown workspace feature: {feature}")
        selected.update(owners)
    while True:
        users = {p["name"] for p in packages
                 if any(d["name"] in selected for d in p["dependencies"])}
        if users <= selected:
            return sorted(selected)
        selected.update(users)


def diagnostic_configs(backend, subset):
    diagnostics = subset.split() if subset else [
        "graph-diagnostics", "development-validation",
        *(f"{api}-diagnostics" for api in backend.split(",") if api in {"vulkan", "d3d12"}),
    ]
    return [f"{backend},{flag}" for flag in diagnostics]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=("diagnostics", "clippy"))
    parser.add_argument("features")
    parser.add_argument("subset", nargs="?")
    args = parser.parse_args()
    lint = args.mode == "clippy"
    configs = args.features.split() if lint else diagnostic_configs(args.features, args.subset)
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]))
    for features in configs:
        names = affected(metadata["packages"], features)
        command = ["cargo", "clippy" if lint else "check", "--locked", "--all-targets",
                   "--no-default-features", "--features", features]
        for name in names:
            command.extend(["--package", name])
        if lint:
            command.extend(["--", "-D", "warnings"])
        print(" ".join(command), flush=True)
        subprocess.run(command, check=True)


if __name__ == "__main__":
    main()
