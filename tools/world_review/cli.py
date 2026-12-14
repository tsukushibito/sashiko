"""Machine-readable desktop handoff. Mutations require the last observed review revision."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

from . import render
from .publication import finalize
from .review import Review, encode


def document(path):
    data = sys.stdin.buffer.read() if str(path) == "-" else path.read_bytes()
    return json.loads(data.decode("utf-8-sig"))


def parser():
    app = argparse.ArgumentParser(description=__doc__)
    commands = app.add_subparsers(dest="action", required=True)
    gui = commands.add_parser("gui", help="ワールドレビューを開く")
    gui.add_argument("--assets", type=Path)
    gui.add_argument("--review", type=Path)
    create = commands.add_parser("create", help="基準版を固定して指示ボックスを作成")
    create.add_argument("--assets", type=Path, required=True)
    create.add_argument("--title", required=True)
    for sub in [gui, create]:
        sub.add_argument("--inbox", type=Path, help="既定は素材ディレクトリの隣の reviews")

    def command(name, help_text, change=True):
        sub = commands.add_parser(name, help=help_text)
        sub.add_argument("review", type=Path, help="review.json")
        if change:
            sub.add_argument("--revision", type=int, required=True, help="show で得た revision")
        return sub

    command("show", "指示・候補・採否と版を参照", False)
    command("prompt", "Codex に渡す依頼文を表示", False)
    capture = command("capture", "保存視点で撮影。--live で自由カメラ")
    capture.add_argument("--backend", choices=["d3d12", "vulkan"], default="d3d12")
    capture.add_argument("--live", action="store_true")
    view = capture.add_mutually_exclusive_group()
    view.add_argument("--viewpoint", type=Path, help="視点 JSON")
    view.add_argument("--frame", help="保存済みの視点 ID")
    note = command("annotate", "画像にピン・経路・ペイント・指示文を保存")
    note.add_argument("--frame", required=True)
    note.add_argument("--text", required=True)
    note.add_argument("--strokes", type=Path, required=True, help="JSON 配列のファイル、標準入力は -")
    note.add_argument("--mode", choices=["auto", "image", "manual", "terrain"], default="auto")
    note.add_argument("--placement")
    note.add_argument("--replace", help="補正する既存の指示 ID")
    proposal = command("propose", "指示に対応する操作を基準版から検査")
    proposal.add_argument("--id", required=True)
    proposal.add_argument("--summary", required=True)
    proposal.add_argument("--ops", type=Path, required=True, help="JSON 配列のファイル、標準入力は -")
    proposal.add_argument("--requires", action="append", default=[])
    proposal.add_argument("--reason", default="")
    decision = command("decide", "指示ごとの判断をまとめて保存")
    for flag in ("accept", "reject", "pending"):
        decision.add_argument("--"+flag, action="append", default=[], metavar="ID")
    decision.add_argument("--rework", nargs=2, action="append", default=[], metavar=("ID", "FEEDBACK"))
    command("preview", "採用した操作だけを再構成し、差分と確認用トークンを返す")
    compare = command("compare", "保存視点の静止画、または Tab で切り替える 3D 比較")
    compare.add_argument("--frame", help="視点 ID。静止画は既定で対象の全視点")
    compare.add_argument("--scope", choices=["candidate", "preview"], default="candidate")
    compare.add_argument("--live", action="store_true")
    confirm = command("finalize", "確認済みのプレビューを一括確定、または中断から復旧")
    confirm.add_argument("--token", required=True)
    return app


def decisions(args):
    result = {}
    actions = [(key, state, "") for flag, state in (("accept", "accepted"), ("reject", "rejected"),
                                                     ("pending", "pending")) for key in getattr(args, flag)]
    actions.extend((key, "rework", text) for key, text in args.rework)
    for key, outcome, feedback in actions:
        if key in result:
            raise ValueError(f"duplicate decision for {key}")
        result[key] = {"decision": outcome, "feedback": feedback}
    return result


def run(project, args):
    action = args.action
    if action == "gui":
        from .desktop import launch
        launch(project, args)
        return None
    if action == "create":
        inbox = args.inbox or args.assets.resolve().parent / "reviews"
        review = Review.create(project, inbox, args.assets, args.title)
    else:
        review = Review(project, args.review)
    if action == "show":
        return review.show()
    if action == "prompt":
        return {"prompt": review.prompt()}
    extra = {}
    if action == "capture":
        view = document(args.viewpoint) if args.viewpoint else (
            review.frame(args.frame).view if args.frame else None)
        extra["last_frame"] = render.capture(review, args.revision, args.backend, view, args.live)
    elif action == "annotate":
        extra["instruction"] = review.annotate(args.revision, args.frame, args.text, document(args.strokes),
                                               args.mode, args.placement, args.replace)
    elif action == "propose":
        review.propose(args.revision, args.id, document(args.ops), args.summary, args.requires, args.reason)
    elif action == "decide":
        review.decide(args.revision, decisions(args))
    elif action == "preview":
        review.preview(args.revision)
    elif action == "compare":
        chosen = review.data[args.scope]
        if not chosen:
            raise ValueError(f"no {args.scope} to compare")
        keys = [args.frame] if args.frame else review.comparison_frames(args.scope)
        binary = None
        pairs = {}
        for key in keys[:1] if args.live else keys:
            if args.live or not render.comparison(review, key, args.scope):
                binary = binary or render.executable(project)
            result = render.compare(review, args.revision, key, args.scope, args.live, binary)
            if result:
                pairs[key] = str(result)
        extra["comparisons"] = pairs
    elif action == "finalize":
        finalize(review, args.revision, args.token)
    return {"path": str(review.path), "revision": review.data["revision"], "base": review.data["base"],
            "candidate": review.data["candidate"], "preview": review.data["preview"],
            "published": review.data["published"], **extra}


def main(project):
    args = parser().parse_args()
    try:
        result = run(project, args)
    except (ValueError, TypeError, OSError, KeyError, subprocess.SubprocessError) as e:
        sys.stdout.buffer.write(encode({"error": str(e), "action": args.action}))
        return 1
    if result is not None:
        sys.stdout.buffer.write(encode(result))
    return 0
