"""Check the selected fixture's signal in an existing run. Preserve the QA verdict."""
import argparse
import json
from pathlib import Path


def check(folder):
    def read(name):
        return json.loads((folder / name).read_bytes())

    scenario = read("run.json")["scenario"]
    summary = read("summary.json")
    rows = [json.loads(line) for line in (folder / "samples.ndjson").read_bytes().splitlines()]
    if (scenario["game"] != "frame-scene" or scenario["warmup"] or scenario["frames"] != 8
            or [r["info"]["frame"] for r in rows] != list(range(1, 9))
            or summary["checked"] != 8 or summary["missing"]
            or summary["verdict"] not in ("PASS", "REVIEW")):
        raise ValueError("expected a complete eight-frame QA run of one fixture")
    route = scenario["route"]
    measurements = [r["metrics"] for r in rows]
    for row, m in zip(rows, measurements):
        info = row["info"]
        w, h = info["display"]
        if not m["covered"] or m["black_pixels"] == w * h or m["white_pixels"] == w * h:
            raise ValueError(f"empty render at frame {info['frame']}")
    if route == "cut":
        # The two views overlap. The cut must invalidate even their shared pixels.
        if rows[3]["info"]["eye"] == rows[4]["info"]["eye"]:
            raise ValueError("camera did not move")
        for row, m in zip(rows, measurements):
            info = row["info"]
            previous = info["frame"] not in (1, 5)
            if info["has_previous"] != previous or bool(m["reused_history"]) != previous:
                raise ValueError(f"unexpected history at frame {info['frame']}")
        signal = {"reused_history": [m["reused_history"] for m in measurements]}
    else:
        key = {"motion": "max_motion_px", "lod": "lod_changes", "shadow": "mean_sun_change"}[route]
        peak = max(m[key] for m in measurements[1:])
        if peak <= (1 if route == "motion" else 0):
            raise ValueError(f"missing {route} signal on the GPU")
        signal = {"peak": {key: peak}}
    return dict(route=route, verdict=summary["verdict"], reviews=summary["reviews"], **signal)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    try:
        print(json.dumps(check(parser.parse_args().run)))
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))
