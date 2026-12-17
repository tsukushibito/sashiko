"""Convert verified Bistro capture reports to a portable visual report."""
import argparse
import hashlib
import json
from pathlib import Path, PureWindowsPath

from PIL import Image

from compare_runtime import load_capture


def write(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False), encoding="utf-8")


def bistro(output, reports):
    output.mkdir(parents=True, exist_ok=False)
    manifest = dict(
        version=1,
        session="bistro",
        world="bistro",
        job="import",
        build="source reports",
        assets={},
        settings={
            "source": "Bistro capture reports",
            "clock": "route ticks at 60 Hz; fixed views at tick zero",
        },
        requested_tick="0",
        frames=[],
        gaps=[],
        files={},
        outcome={"state": "recording"},
    )
    write(output / "manifest.json", manifest)
    try:
        for i, source in enumerate(reports):
            r = json.loads(source.read_bytes())
            saved = PureWindowsPath(r["captures"]["sdr"]["path"])
            if (
                saved.is_absolute()
                and saved.name == "sdr.bin"
                and (source.parent / "sdr.bin").is_file()
            ):
                # Relocated native runs keep their original absolute path. Read only
                # the adjacent named plane and require its original size and digest.
                r["captures"]["sdr"]["path"] = "sdr.bin"
            data, meta = load_capture(source, r, "sdr")
            identity = r["identity"]
            view = identity["view"]
            tick = identity.get("route_frame", 0)
            role = f"frame_{i:06d}"
            path = role + ".png"
            Image.fromarray(data).save(output / path)
            manifest["files"][role] = path
            metadata = role + "-source.json"
            write(
                output / metadata,
                {
                    "identity": identity,
                    "capture": meta,
                    "report_sha256": hashlib.sha256(source.read_bytes()).hexdigest(),
                },
            )
            manifest["files"][role + "_source"] = metadata
            manifest["frames"].append(
                dict(
                    frame=str(i),
                    tick=str(tick),
                    view=view,
                    stage="sdr",
                    extent=[meta["width"], meta["height"]],
                    elapsed_ns=str(tick * 1_000_000_000 // 60),
                    interpolation=None,
                )
            )
        identity_hash = hashlib.sha256()
        for source in reports:
            identity_hash.update(hashlib.sha256(source.read_bytes()).digest())
        manifest["session"] = "bistro-" + identity_hash.hexdigest()[:16]
        manifest["outcome"] = {"state": "complete"}
    except Exception as error:
        manifest["outcome"] = {"state": "failed", "reason": str(error)}
        raise
    finally:
        write(output / "manifest.json", manifest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("reports", nargs="+", type=Path)
    args = parser.parse_args()
    bistro(args.output, args.reports)
