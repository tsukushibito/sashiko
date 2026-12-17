"""Exercise the shipped CLI and runtime in a repository with its own converter."""
import concurrent.futures
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time


COOK, READER = sys.argv[1:]
GAME = [READER, "--exact", "package_reader"]
PROJECT = r'''
version = 1
[steps.dialogue]
command = ["{python}", "{input}/convert.py", "{out}/dialogue.bin"]
inputs = ["convert.py", "dialogue/**", "binary-input"]
toolchain = ["{python}", "-c", "print(open('version.txt').read())"]
outputs = ["dialogue.bin"]
[steps.theme]
command = ["{python}", "-c", "import pathlib,sys; pathlib.Path(sys.argv[1]).write_text(sys.argv[2])", "{out}/theme", "{profile}"]
outputs = ["theme"]
[targets.game]
files = { "text/dialogue.bin" = "dialogue:dialogue.bin", "theme" = "theme:theme" }
'''
CONVERT = r'''
from pathlib import Path
import os, sys
out = Path(sys.argv[1])
assert Path("binary-input").read_bytes() == bytes(range(256)) * 4097
text = "".join(p.read_text() for p in sorted(Path("dialogue").glob("*")))
out.write_text(text)
if "crash" in text:
    os._exit(9)
if "missing" in text:
    out.unlink()
if "bypass" in text:
    Path(os.environ["SASHIKO_STEP_CACHE_BYPASS"]).touch()
'''


def git(cwd, *args):
    subprocess.run(["git", *args], cwd=cwd, check=True)


def invoke(cwd, operation="run", *, text="hello", profile="cpu", command=None, output=None,
           success=True, local=False):
    args = [COOK, operation, "--project", "app/sashiko-assets.toml"]
    if local:
        args.append("--local")
    if operation != "gc":
        args += ["--target", "game", "--profile", profile]
    if operation in ("run", "preview"):
        args += ["--", *(command or GAME)]
    if output:
        args += ["--output", output]
    child = subprocess.Popen(args, cwd=cwd, env={**os.environ, "SASHIKO_TEST_TEXT": text},
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    stdout, stderr = child.communicate(timeout=90)
    assert (child.returncode == 0) == success, (args, stdout, stderr)
    if not success or operation == "gc":
        return None
    if operation == "preview":
        assert "previous generation" in stderr, stderr
    return next(json.loads(line) for line in stderr.splitlines() if line.startswith('{"generation"'))


def scenario(tmp, local=False):
    repo, linked = tmp / "main", tmp / "linked"
    app = repo / "app"
    (app / "dialogue").mkdir(parents=True)
    (app / "dialogue/a").write_text("hello")
    (app / "dialogue/empty").write_bytes(b"")
    (app / "binary-input").write_bytes(bytes(range(256)) * 4097)
    (app / "convert.py").write_text(CONVERT)
    (app / "version.txt").write_text("1")
    (app / "sashiko-assets.toml").write_text(PROJECT)
    if local:
        assert invoke(repo, local=True)["step_executions"] == 2
        assert invoke(repo, local=True)["step_executions"] == 0
        (app / "dialogue/b").write_text("!")
        assert invoke(repo, local=True, text="hello!")["step_executions"] == 1
        invoke(repo, "export", local=True, output=tmp / "export")
        assert (tmp / "export/text/dialogue.bin").read_text() == "hello!"
        invoke(repo, "gc", local=True)
        (app / "sashiko-assets.toml").write_text('input_root = ".."\n' + PROJECT)
        invoke(repo, local=True, success=False)
        return
    git(repo, "init", "-q")
    git(repo, "config", "core.hooksPath", ".unused-hooks")
    git(repo, "add", "app")
    git(repo, "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
        "-c", "commit.gpgsign=false", "commit", "-qm", "external game")
    git(repo, "worktree", "add", "-q", "--detach", str(linked))

    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        first, second = list(pool.map(invoke, (repo, linked)))
    assert first["generation"] == second["generation"]
    assert sorted([first["step_executions"], second["step_executions"]]) == [0, 2]
    assert min(first["object_bytes_written"], second["object_bytes_written"]) == 0
    store = repo / ".git/renderer-assets/v1/projects/v1"
    def package(report):
        return store / "packages" / report["generation"] / "files"
    old = package(first)
    # Keep the initial package live after both worktrees select newer generations.
    signal = tmp / "started"
    # The launcher exits while the Rust game is still running. Its AssetPackage
    # must independently keep the old files alive until the last read completes.
    release = signal.with_suffix(".finish")
    hold = ("import os,pathlib,sys,time,subprocess; "
            "p=pathlib.Path(sys.argv[1]); "
            "child=subprocess.Popen(sys.argv[2:],env={**os.environ,'SASHIKO_TEST_HOLD':str(p)},"
            "stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL);\n"
            "while not p.exists(): assert child.poll() is None; time.sleep(.05)")
    invoke(linked, command=[sys.executable, "-c", hold, signal, *GAME])
    try:
        (app / "dialogue/a").write_text("edited")
        changed = invoke(repo, text="edited")
        assert changed["step_executions"] == changed["step_hits"] == 1
        assert (old / "theme").samefile(package(changed) / "theme")
        assert invoke(linked)["generation"] == first["generation"]
        (linked / "app/dialogue/a").rename(linked / "app/dialogue/b")
        (linked / "app/dialogue/c").write_text("!")
        assert invoke(linked, text="hello!")["step_executions"] == 1
        invoke(repo, "gc")
        assert old.exists()
    finally:
        release.touch()
        deadline = time.monotonic() + 30
        while not signal.with_suffix(".done").exists():
            assert time.monotonic() < deadline, "orphan game failed to read its package"
            time.sleep(.05)
    invoke(repo, "gc")
    assert not old.exists()
    (app / "version.txt").write_text("2")
    version = invoke(repo, text="edited")
    assert version["step_executions"] == 1 and version["object_bytes_written"] == 0
    other = invoke(repo, profile="console", text="edited")
    assert other["step_executions"] == other["step_hits"] == 1
    for bad in ("crash", "missing"):
        (app / "dialogue/a").write_text(bad)
        invoke(repo, success=False)
        invoke(repo, "export", output=tmp / "bad", success=False)
        assert not (tmp / "bad").exists()
        assert invoke(repo, "preview", text="edited")["generation"] == version["generation"]
    (app / "dialogue/a").write_text("bypass")
    for _ in range(2):
        assert invoke(repo, text="bypass")["step_executions"] == 1
    (app / "dialogue/a").write_text("edited")
    distribution = tmp / "export"
    invoke(repo, "export", output=distribution)
    assert not (distribution / "theme").samefile(package(version) / "theme")
    # Damage through a hard link, including a same-size edit. Fail before starting the game.
    (package(version) / "text/dialogue.bin").write_text("broken")
    invoke(repo, text="broken", success=False)
    # With Git, the cache and all sources unavailable, the exported package still opens.
    repo.rename(tmp / "offline")
    subprocess.run(GAME, cwd=distribution, check=True,
                   env={**os.environ, "PATH": "", "SASHIKO_TEST_TEXT": "edited",
                        "SASHIKO_TEST_EXPORT": str(distribution)})


def scene_cache(tmp):
    # The project runner materializes a different input and output tree for each edit.
    app = tmp / "app"
    app.mkdir()
    fixture = Path(__file__).resolve().parents[1] / "equipment/source"
    for name in ("narrow.gltf", "narrow.bin", "paint.png"):
        shutil.copyfile(fixture / name, app / name)
    recipe = dict(views={"front": dict(position=[0, 0, 5], forward=[0, 0, -1], up=[0, 1, 0],
                                       vertical_fov_degrees=60, mirror_x=False)},
                  sun_direction=[0, 1, 0], sun_color=[1, 1, 1], sun_lux=100000,
                  sky_color=[1, 1, 1], shadow_resolution=16, shadow_distance=10)
    (app / "recipe.json").write_text(json.dumps(recipe))
    (app / "sashiko-assets.toml").write_text('''
version = 1
[steps.scene]
command = ["{cook}", "scene", "{input}/narrow.gltf", "{input}/recipe.json", "{out}/scene", "--cache", "{conversion_cache}", "--timings", "{out}/times.json"]
inputs = ["narrow.gltf", "narrow.bin", "paint.png", "recipe.json"]
outputs = ["times.json", "scene/scene.json"]
[targets.game]
files = { "times.json" = "scene:times.json", "scene.json" = "scene:scene/scene.json" }
''')
    git(tmp, "init", "-q")
    git(tmp, "add", "app")
    for label, lux in (("first", 100000), ("relit", 50000)):
        recipe["sun_lux"] = lux
        (app / "recipe.json").write_text(json.dumps(recipe))
        dest = tmp / label
        result = invoke(tmp, "export", output=dest)
        assert result["step_executions"] == 1
        times = json.loads((dest / "times.json").read_bytes())
        for counts in times["conversions"].values():
            assert counts["built" if label == "first" else "reused"] == 1, times
        assert json.loads((dest / "scene.json").read_bytes())["settings"]["sun_lux"] == lux

    # A device can disappear after the toolchain probe. Publish the usable
    # package without pinning the fallback output to the probed device.
    manifest = app / "sashiko-assets.toml"
    manifest.write_text(manifest.read_text().replace("[steps.scene]", """[steps.scene]
toolchain = ["{python}", "-c", "print('scene-texture-encoder=missing-device')"]"""))
    for index in range(2):
        assert invoke(tmp, "export", output=tmp / f"fallback-{index}")["step_executions"] == 1


with tempfile.TemporaryDirectory() as temp:
    scenario(Path(temp))
with tempfile.TemporaryDirectory() as temp:
    scenario(Path(temp), local=True)
with tempfile.TemporaryDirectory() as temp:
    scene_cache(Path(temp))
