"""Offline score and sound-design workstation. Run 'fetch' once, then 'render'."""
import argparse
import json
from pathlib import Path
import sys

import numpy as np
import soundfile as sf

from production.banks import bank
from production.dsp import RATE, add, db, edges, frames, peak
from production.library import Library
from production.notation import midi_file, sheet
from production.render import analyze, loudness, mix, write
from production.score import PPQ


def save_json(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, allow_nan=False,
                               separators=(",", ":")), encoding="utf-8")


def export_music(out, library, song, target):
    parts = mix(song, library, target)
    total = sum(parts.values())
    stats = analyze(total)
    write(out / f"{song.name}.flac", total)
    midi_file(song, out / f"{song.name}.mid")
    sheet(song, out / f"{song.name}.musicxml")
    print(song.name, stats, flush=True)
    stems = {}
    for name in sorted({part.stem for part in song.parts}):
        pcm = sum(parts[p.name] for p in song.parts if p.stem == name)
        stems[name] = out / "stems" / f"{name}.flac"
        write(stems[name], pcm)
    bank(out / "banks" / f"{song.name}.zip", stems, {k: len(total) for k in stems})
    tracks = []
    for i, p in enumerate(song.parts):
        path = f"parts/{song.name}-{i+1:02}.flac"
        write(out / path, parts[p.name])
        tracks.append(dict(label=p.name, stem=p.stem, file=path,
                           notes=[[n.tick, n.length, n.key, n.velocity] for n in p.notes]))
    return dict(id=song.name, title=song.title, file=song.name+".flac", bpm=song.bpm,
                beats=song.beats, ppq=PPQ, bars=song.bars, sections=song.sections,
                tracks=tracks, stats=stats)


def export_fx(out, library, project):
    clips, loops, stats = {}, {}, {}
    for name, pcm in project.effects(library):
        if name in clips or not name.isidentifier():
            raise ValueError(f"duplicate or invalid sound name: {name}")
        file = out / "effects" / f"{name}.flac"
        write(file, pcm)
        clips[name] = file
        stats[name] = analyze(pcm)
        if name in project.AMBIENCE:
            loops[name] = len(pcm)
    bank(out / "banks/effects.zip", clips, loops)
    print("effects", len(clips), "clips", flush=True)
    duration = max(frames(t)+stats[key]["frames"] for t, key in project.REEL)
    reel = np.zeros((duration, 2), np.float32)
    for t, name in project.REEL:
        add(reel, read(clips[name]), frames(t))
    write(out / "effects.flac", edges(reel, .08, 2.6))
    return dict(id="effects", title="音の標本", file="effects.flac", stats=analyze(reel),
                cues=project.REEL, clips=stats)


def read(file):
    data, sr = sf.read(file, dtype="float32", always_2d=True)
    if sr != RATE or data.shape[1] != 2:
        raise ValueError("expected a stereo 48 kHz bounce")
    return data


def excerpt(out, song, bars, solo, reference=None):
    start, end = map(int, bars.split(":"))
    if not 1 <= start <= end <= song["bars"]:
        raise ValueError("bars must be a 1-based inclusive range within the song")
    step = RATE*60*song["beats"]/song["bpm"]
    window = slice(round(step*(start-1)), round(step*end))
    if solo:
        tracks = {p["label"]: p for p in song["tracks"]}
        unknown = sorted(set(solo) - tracks.keys())
        if unknown:
            raise ValueError(f"unknown parts: {unknown}. Available: {', '.join(tracks)}")
        x = sum(read(out / tracks[k]["file"])[window] for k in dict.fromkeys(solo))
    else:
        x = read(out / song["file"])[window]
    if reference:
        y = read(reference)[window]
        lx, ly = loudness(x), loudness(y)
        if len(y) != len(x) or not np.isfinite([lx, ly]).all():
            raise ValueError("need two audible mixes covering the same bars")
        y *= db(lx-ly)
        scale = min(1, .93/max(peak(x), peak(y)))
        x *= scale
        write(out / "B.wav", edges(y*scale))
    write(out / "A.wav", edges(x))


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--project", type=Path, help="trusted directory with project.py (required for fetch and production)")
    cli.add_argument("--work", type=Path, required=True, help="shared task output directory")
    sub = cli.add_subparsers(dest="action", required=True)
    sub.add_parser("fetch", help="download and check the pinned source recordings")
    render = sub.add_parser("render", help="write masters, parts, sheet music and game banks")
    render.add_argument("--only", help="refresh one song or effects in an existing session")
    sub.add_parser("studio", help="regenerate the offline review page")
    check = sub.add_parser("verify", help="check the session, stems, joins and decoded game audio")
    check.add_argument("--banks", type=Path, help="compare to delivery archives in this directory")
    cut = sub.add_parser("cut", help="write A.wav and optionally a level-matched B.wav")
    cut.add_argument("song")
    cut.add_argument("--bars", required=True, help="first:last, inclusive, 1-based")
    cut.add_argument("--solo", action="append")
    cut.add_argument("--reference", type=Path)
    inspect = sub.add_parser("analyze")
    inspect.add_argument("file", type=Path)
    args = cli.parse_args()
    out = args.work / "audio"
    session = out / "session.json"
    if args.action == "analyze":
        print(json.dumps(analyze(read(args.file)), allow_nan=False))
        return
    if args.action == "cut":
        data = json.loads(session.read_bytes())
        song = next((x for x in data["songs"] if x["id"] == args.song), None)
        if song is None:
            cli.error(f"unknown song: {args.song}")
        excerpt(out, song, args.bars, args.solo, args.reference)
        return
    if args.action == "studio":
        from production.studio import build
        build(out)
        return
    if args.action == "verify":
        from production.audit import verify
        verify(out, args.banks or out / "banks")
        return
    if args.project is None:
        cli.error("this action requires --project DIR with project.py and recordings.json")
    library = Library(args.project / "recordings.json", args.work / "source/instruments")
    if args.action == "fetch":
        library.fetch()
        return
    sys.path.insert(0, str(args.project.resolve()))
    import project
    out.mkdir(parents=True, exist_ok=True)
    old = {}
    if args.only:
        data = json.loads(session.read_bytes())
        old = {s["id"]: s for s in data["songs"]}
        if args.only not in old and args.only != "effects":
            cli.error("unrecognized selection")
    songs = []
    for builder, target in project.SONGS:
        song = builder()
        if song.name == "effects" or any(s["id"] == song.name for s in songs):
            raise ValueError(f"duplicate or reserved song name: {song.name}")
        used = {t["stem"] for s in songs for t in s["tracks"]}
        if conflict := used.intersection(p.stem for p in song.parts):
            raise ValueError(f"stems shared between songs: {sorted(conflict)}")
        if args.only and song.name != args.only:
            songs.append(old[song.name])
        else:
            songs.append(export_music(out, library, song, target))
    fx = (data["fx"] if args.only and args.only != "effects"
          else export_fx(out, library, project))
    for item in [*songs, fx]:
        item["role"] = getattr(project, "ROLES", {}).get(item["id"], item["id"])
        item["presets"] = getattr(project, "PRESETS", {}).get(item["id"], {})
    fx["labels"] = getattr(project, "LABELS", {})
    fx["loops"] = project.AMBIENCE
    save_json(session, dict(title=project.TITLE, songs=songs, fx=fx))
    if (out / "index.html").is_file():
        from production.studio import build
        build(out)


if __name__ == "__main__":
    main()
