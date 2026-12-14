"""Shared, revision-checked inbox for the desktop and command line."""
from contextlib import contextmanager
from dataclasses import dataclass
from datetime import datetime, timezone
from functools import cached_property
from hashlib import sha256
import json
from pathlib import Path
import re
import tempfile
from uuid import uuid4

from .annotations import Frame, fingerprint
from .cook import atomic_write, build_adapter, compile_world, exclusive, rename, verify


def encode(value):
    return (json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True, allow_nan=False) + "\n").encode()


def read(path):
    return json.loads(path.read_bytes())


def sources(root):
    if root.is_symlink() or not (root / "world.json").is_file():
        raise ValueError(f"missing world source {root}")
    result = {}
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise ValueError(f"linked world source {path}")
        if path.is_dir():
            continue
        key = path.relative_to(root).as_posix()
        result[key] = sha256(path.read_bytes()).hexdigest()
    return result


def changes(a, b):
    return sorted(k for k in a.keys() | b.keys() if a.get(k) != b.get(k))


def required(text):
    if not isinstance(text, str) or not text.strip():
        raise ValueError("expected non-empty text")
    return text.strip()


def digest(value):
    if not re.fullmatch("[a-f0-9]{64}", value):
        raise ValueError("invalid revision hash")
    return value


@dataclass(frozen=True)
class Project:
    """Bound by a game's launcher, never an executable selected by an inbox file."""
    root: Path
    game: Path
    tool: str
    entry: Path
    viewpoint: dict
    kinds: tuple
    title: str = ""
    masked_kinds: tuple = ()

    @property
    def source(self):
        return self.game / "world"

    @property
    def transaction(self):
        return self.game / ".world-transaction"

    @cached_property
    def adapter(self):
        return build_adapter(self.root, self.game, self.tool)


class Review:
    @classmethod
    def create(cls, project, inbox, assets, title):
        if project.transaction.exists():
            raise ValueError("finish the interrupted world publication first")
        inbox, assets = inbox.resolve(), assets.resolve()
        if inbox.is_relative_to(project.source) or inbox.is_relative_to(assets):
            raise ValueError("keep the review inbox outside authored and packaged files")
        inbox.mkdir(parents=True, exist_ok=True)
        stamp = datetime.now(timezone.utc).strftime("%Y%m%d-%H%M%S")
        name = f"{stamp}-{uuid4().hex[:8]}"
        original = sources(project.source)
        with tempfile.TemporaryDirectory(dir=inbox) as tmp:
            folder = Path(tmp) / name
            folder.mkdir()
            report = compile_world(project.adapter, project.source, folder / "base", [])
            if report["revision"] != verify(assets / "world") or sources(project.source) != original:
                raise ValueError("source and active world differ; prepare the intended assets first")
            data = {
                "format": 1, "id": name, "title": required(title), "revision": 1,
                "project": project.game.name, "worktree": str(project.root),
                "source": str(project.source), "assets": str(assets),
                "original": original, "base": report["revision"],
                "snapshot": sources(folder / "base/source"),
                "frames": {}, "instructions": {}, "candidate": None, "preview": None,
                "published": None,
            }
            atomic_write(folder / "review.json", encode(data))
            rename(folder, inbox / name)
        return cls(project, inbox / name / "review.json")

    def __init__(self, project, path):
        self.project = project
        self.path = path.resolve()
        self.folder = self.path.parent
        self.data = self.load()
        self.assets = Path(self.data["assets"])

    def load(self):
        data = read(self.path)
        if (data["format"] != 1 or self.path.name != "review.json"
                or data["id"] != self.folder.name or data["project"] != self.project.game.name):
            raise ValueError("wrong project or review format")
        return data

    def check(self, data, expected):
        if data["revision"] != expected:
            raise ValueError(f"stale review r{expected}; reload r{data['revision']}")
        if (Path(data["worktree"]) != self.project.root or Path(data["source"]) != self.project.source
                or Path(data["assets"]) != self.assets):
            raise ValueError("review belongs to another worktree, project or asset folder")
        if data["published"]:
            raise ValueError("already published; start a fresh review")
        if self.project.transaction.exists():
            raise ValueError("interrupted publication; retry finalize with its original preview token")
        changed = changes(data["original"], sources(self.project.source))
        if changed:
            raise ValueError(f"source changed since capture: {', '.join(changed)}")
        if sources(self.folder / "base/source") != data["snapshot"]:
            raise ValueError("base snapshot changed")
        if verify(self.folder / "base/world") != data["base"] or verify(self.assets / "world") != data["base"]:
            raise ValueError("active or captured world changed; start a fresh review")

    @contextmanager
    def change(self, expected):
        with exclusive(self.folder / ".lock"):
            data = self.load()
            self.check(data, expected)
            data["preview"] = None
            yield data
            self.check(data, expected)
            data["revision"] += 1
            atomic_write(self.path, encode(data))
            self.data = data

    def version(self, key):
        if key == self.data["base"]:
            return self.folder / "base"
        return self.folder / "versions" / digest(key)

    def frame(self, key, data=None):
        data = data or self.data
        if not re.fullmatch("F[0-9]+", key) or key not in data["frames"]:
            raise ValueError(f"unknown frame {key}")
        return Frame(self.folder / "frames" / key, data["base"], data["frames"][key]["hashes"],
                     self.project.masked_kinds)

    def capture(self, expected, paths):
        """Only immutable original shots can become instruction targets."""
        if not paths:
            raise ValueError("no snapshots were captured")
        with self.change(expected) as data:
            for path in paths:
                shot = Frame(path, data["base"])
                if shot.info["after"] or shot.info["grid"]["world"] != data["project"]:
                    raise ValueError("not an original project frame")
                key = f"F{len(data['frames'])+1:03d}"
                dest = self.folder / "frames" / key
                dest.parent.mkdir(exist_ok=True)
                while dest.exists():  # orphan left by an interrupted import
                    key = f"F{int(key[1:])+1:03d}"
                    dest = dest.parent / key
                hashes = fingerprint(path)
                rename(path, dest)
                data["frames"][key] = {"hashes": hashes, "viewpoint": shot.view,
                                       "backend": shot.info["backend"],
                                       "image": f"frames/{key}/color.png",
                                       "metadata": f"frames/{key}/frame.json"}
        return key

    def annotate(self, expected, frame, text, strokes, mode="auto", placement=None, replace=None):
        with self.change(expected) as data:
            target, image = self.frame(frame, data).select(strokes, mode, placement)
            items = data["instructions"]
            if replace is not None and replace not in items:
                raise ValueError(f"unknown instruction {replace}")
            key = replace or f"I{len(items)+1:03d}"
            name = f"notes/{key}-r{expected+1}.png"
            path = self.folder / name
            path.parent.mkdir(exist_ok=True)
            image.save(path)
            items[key] = {"frame": frame, "text": required(text), "strokes": strokes,
                          "target": target, "image": name,
                          "proposal": None, "decision": "waiting", "feedback": ""}
            if replace:
                self.rebuild(data)
        return key

    def prompt(self):
        args = f'python -B "{self.project.entry}" show "{self.path}"'
        return (f"「{self.data['title']}」のワールドレビュー（コピー時 r{self.data['revision']}）を確認してください。\n"
                f"{args}\n"
                "最新の指示と採否を読み、未提案（waiting）と再修正（rework）について、"
                "元画像・注釈・対象と修正理由を照合してください。"
                "地形と手置き配置に限って propose で案を作り、compare で比較して結果を報告してください。"
                "自動生成物は編集対象外です。ほかの案と判断を保持し、"
                "採否の変更と一括確定は私が明示したときに行ってください。")

    def show(self):
        data = self.data
        result = {**data, "path": str(self.path), "directory": str(self.folder),
                  "kinds": self.project.kinds,
                  "base_source": str(self.folder / "base/source")}
        if not data["published"]:
            try:
                self.check(data, data["revision"])
            except (ValueError, OSError) as e:
                result["warning"] = str(e)
        for field in ("candidate", "preview"):
            if data[field]:
                result[field] = {**data[field], "directory": str(self.version(data[field]["revision"]))}
        return result

    def propose(self, expected, key, operations, summary, requires=(), reason=""):
        if not isinstance(operations, list) or not operations:
            raise ValueError("provide a nonempty JSON array of world operations")
        for op in operations:
            if not isinstance(op, dict) or not isinstance(op.get("item", {}), dict):
                raise ValueError("each operation and placement must be a JSON object")
        with self.change(expected) as data:
            item = data["instructions"][key]
            self.frame(item["frame"], data)
            if requires:
                required(reason)
            item["proposal"] = {"operations": operations, "summary": required(summary),
                                "requires": sorted(set(requires)), "reason": reason}
            item["decision"] = "pending"
            self.rebuild(data)

    def decide(self, expected, decisions):
        if not decisions:
            raise ValueError("no decisions specified")
        with self.change(expected) as data:
            for key, change in decisions.items():
                item = data["instructions"][key]
                outcome = change["decision"]
                if not item["proposal"] or outcome not in ("accepted", "rejected", "rework", "pending"):
                    raise ValueError(f"{key} has no proposal or decision is invalid")
                if item["decision"] == "rework" and outcome != "rework":
                    raise ValueError(f"{key} needs a new proposal first")
                item["feedback"] = required(change.get("feedback")) if outcome == "rework" else ""
                item["decision"] = outcome
            self.rebuild(data)

    @staticmethod
    def ordered(data, states):
        items = data["instructions"]
        selected = {k for k, v in items.items() if v["decision"] in states}
        ordered, visiting = [], set()

        def include(key):
            if key in visiting:
                raise ValueError(f"circular dependency at {key}")
            if key in ordered:
                return
            visiting.add(key)
            proposal = items[key]["proposal"]
            for dep in proposal["requires"]:
                if dep not in selected:
                    raise ValueError(f"{key} requires {dep}: {proposal['reason']}")
                include(dep)
            visiting.remove(key)
            ordered.append(key)

        for key in sorted(selected):
            include(key)
        owners = {}
        ancestors = {}
        for key in ordered:
            proposal = items[key]["proposal"]
            ancestors[key] = set(proposal["requires"])
            for dep in proposal["requires"]:
                ancestors[key].update(ancestors[dep])
            for op in proposal["operations"]:
                placement = op.get("id") or op.get("item", {}).get("id")
                if placement is None:
                    continue
                if not isinstance(placement, str):
                    raise ValueError(f"{key} needs a string placement ID")
                earlier = owners.get(placement)
                if earlier and earlier != key and earlier not in ancestors[key]:
                    raise ValueError(f"{key} and {earlier} both edit {placement}; specify a dependency")
                owners[placement] = key
        return ordered

    def build(self, data, keys):
        """Compile exactly this choice from the immutable base, never the last draft."""
        ops = [op for key in keys for op in data["instructions"][key]["proposal"]["operations"]]
        with tempfile.TemporaryDirectory(dir=self.folder) as tmp:
            prepared = Path(tmp) / "candidate"
            try:
                report = compile_world(self.project.adapter, self.folder / "base/source", prepared, ops)
            except ValueError as error:
                raise ValueError(f"conflict in {', '.join(keys)}: {error}") from error
            revision = digest(report["revision"])
            if revision == data["base"]:
                raise ValueError(f"no net change in {', '.join(keys)}")
            folder = self.version(revision)
            manifest = sources(prepared / "source")
            if folder.exists():
                if verify(folder / "world") != revision or sources(folder / "source") != manifest:
                    raise ValueError(f"damaged candidate {revision}")
            else:
                folder.parent.mkdir(exist_ok=True)
                rename(prepared, folder)
        return {"revision": revision, "instructions": keys, "files": manifest,
                "changed": changes(data["snapshot"], manifest), "positions": report["positions"],
                "placements": report["placements"], "samples": report["samples"]}

    def rebuild(self, data):
        accepted = self.ordered(data, ("accepted",))
        proposed = self.ordered(data, ("accepted", "pending"))
        if accepted and accepted != proposed:
            self.build(data, accepted)
        data["candidate"] = self.build(data, proposed) if proposed else None

    def preview(self, expected):
        with self.change(expected) as data:
            selected = self.ordered(data, ("accepted",))
            if not selected:
                raise ValueError("accept at least one proposal before previewing")
            for key in selected:
                self.frame(data["instructions"][key]["frame"], data)
            data["preview"] = self.build(data, selected)
            data["preview"]["token"] = token({**data, "revision": expected+1})

    def comparison_frames(self, scope):
        return list(dict.fromkeys(self.data["instructions"][k]["frame"]
                                  for k in self.data[scope]["instructions"]))


def token(data):
    view = {**data, "preview": {k: v for k, v in data["preview"].items() if k != "token"}}
    return sha256(encode(view)).hexdigest()
