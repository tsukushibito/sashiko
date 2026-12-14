"""Recoverable multi-file publication. Only the active pointer is visible to a game."""
from pathlib import Path
import shutil
import tempfile

from .cook import atomic_write, compile_world, exclusive, publish, verify
from .review import changes, encode, read, sources, token


def prepare(review, data, owner):
    project = review.project
    preview = data["preview"]
    base = review.folder / "base/source"
    proposed = review.version(preview["revision"]) / "source"
    if sources(proposed) != preview["files"]:
        raise ValueError("preview source changed; preview again")
    if changes(sources(base), sources(proposed)) != preview["changed"]:
        raise ValueError("preview file list differs")
    # Sibling staging is on the same volume even when the inbox is elsewhere.
    # Keep original formatting and line endings outside changed layers.
    with tempfile.TemporaryDirectory(dir=project.game, prefix=".world-stage-") as tmp:
        stage = Path(tmp) / "transaction"
        stage.mkdir()
        new = stage / "new"
        shutil.copytree(project.source, new)
        if sources(new) != data["original"]:
            raise ValueError("original changed during staging")
        for name in preview["changed"]:
            path = new / name
            if (proposed / name).is_file():
                path.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(proposed / name, path)
            else:
                path.unlink()
                if not any(path.parent.iterdir()):
                    path.parent.rmdir()
        # Persist enough information to resume a stopped directory exchange
        # even if the application was interrupted between the two renames.
        owner["new"] = sources(new)
        atomic_write(stage / "owner.json", encode(owner))
        stage.rename(project.transaction)


def install(source, txn, original, approved):
    old = txn / "original"
    staged = txn / "new"
    if not old.exists():
        changed = changes(original, sources(source))
        if changed:
            raise ValueError(f"source changed during publication: {changed}")
        source.rename(old)
    if not source.exists():
        try:
            if sources(old) != original or sources(staged) != approved:
                raise ValueError("source changed during directory exchange")
            staged.rename(source)
        except BaseException:
            if not source.exists():
                old.rename(source)
            raise
    if sources(source) != approved or sources(old) != original:
        raise ValueError("files changed after exchange; preserve both directories and inspect the transaction")


def resume_world(review, data, owner):
    current = review.assets / "world"
    new = data["preview"]["revision"]
    if verify(current) == new:
        return
    prepared = review.version(new) / "world"
    try:
        valid = verify(prepared) == new
    except (OSError, ValueError, KeyError):
        valid = False
    with tempfile.TemporaryDirectory(dir=review.folder) as tmp:
        if not valid:
            rebuilt = Path(tmp) / "retry"
            report = compile_world(review.project.adapter, review.project.source, rebuilt, [])
            if report["revision"] != new:
                raise ValueError("recook differs from the reviewed generation")
            prepared = rebuilt / "world"
        if sources(review.project.source) != owner["new"]:
            raise ValueError("source changed before activating the generation")
        publish(prepared, current, expected=data["base"])


def finalize(review, expected, confirmed):
    project = review.project
    txn = project.transaction
    with exclusive(review.folder / ".lock"), exclusive(project.game / ".world.sashiko-edit.lock"):
        data = review.load()
        if Path(data["source"]) != project.source or Path(data["worktree"]) != project.root:
            raise ValueError("cannot publish from a different worktree")
        if Path(data["assets"]) != review.assets:
            raise ValueError("asset directory changed")
        owner = {"review": str(review.path), "token": confirmed, "revision": expected}
        if txn.exists():
            record = read(txn / "owner.json")
            if any(record.get(k) != v for k, v in owner.items()):
                raise ValueError(f"finish the interrupted review first: {record['review']}")
            owner = record
        if data["published"]:
            if (data["published"]["token"] != confirmed or data["revision"] != expected+1
                    or verify(review.assets / "world") != data["published"]["revision"]):
                raise ValueError("review already published")
        else:
            preview = data["preview"]
            if (data["revision"] != expected or not preview or preview["token"] != confirmed
                    or token(data) != confirmed
                    or review.ordered(data, ("accepted",)) != preview["instructions"]):
                raise ValueError("review or selection changed; preview the accepted instructions again")
            if not txn.exists():
                review.check(data, expected)
                for key in preview["instructions"]:
                    review.frame(data["instructions"][key]["frame"], data)
                # Validate the cooked preview before touching originals.
                if verify(review.version(preview["revision"]) / "world") != preview["revision"]:
                    raise ValueError("preview world changed")
                prepare(review, data, owner)
            install(project.source, txn, data["original"], owner["new"])
            try:
                resume_world(review, data, owner)
            except (OSError, ValueError, KeyError) as e:
                raise ValueError("source saved; activation pending. Retry finalize with the same token. "
                                 f"Active pointer was not replaced by this attempt: {e}") from e
            data["published"] = {"revision": preview["revision"], "token": confirmed,
                                 "instructions": preview["instructions"], "changed": preview["changed"]}
            data["revision"] += 1
            atomic_write(review.path, encode(data))
        review.data = data
        if txn.exists():
            # Retain the exact former originals with the review for audit.
            # An interrupted cleanup is safe to retry with the same token.
            archive = review.folder / "publication"
            if archive.exists():
                raise ValueError(f"publication complete; inspect retained backup {txn}")
            shutil.move(txn, archive)
