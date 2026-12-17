"""Project cook graph and shared package store. Embedded in sashiko-asset-cook."""
import argparse
from contextlib import ExitStack, contextmanager
import hashlib
import json
import os
from pathlib import Path, PureWindowsPath
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib


def encoded(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode()


def key(value):
    return hashlib.sha256(encoded(value)).hexdigest()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def relative(name, allow_root=False):
    if name == "." and allow_root:
        return Path()
    if (not isinstance(name, str) or "\\" in name or ":" in name or PureWindowsPath(name).drive
            or any(part in ("", ".", "..") or part.lower() == ".git" for part in name.split("/"))):
        raise ValueError(f"invalid project path {name!r}")
    return Path(name)


def checked_hash(value):
    if not isinstance(value, str) or not re.fullmatch("[0-9a-f]{64}", value):
        raise ValueError("invalid stored SHA-256")
    return value


def publish(path, value):
    data = encoded(value)
    with tempfile.NamedTemporaryFile(dir=path.parent, prefix=".pending-", delete=False) as temp:
        try:
            temp.write(data)
            temp.flush()
            os.fsync(temp.fileno())
        except BaseException:
            temp.close()
            os.unlink(temp.name)
            raise
    try:
        os.replace(temp.name, path)
    finally:
        Path(temp.name).unlink(missing_ok=True)
    return len(data)


@contextmanager
def lock(path, shared=False, blocking=True):
    """OS releases the lock when the owning process exits, including on a crash."""
    with path.open("a+b") as stream:
        if os.name == "nt":
            import ctypes
            from ctypes import wintypes
            import msvcrt
            kernel = ctypes.WinDLL("kernel32", use_last_error=True)
            overlapped = ctypes.create_string_buffer(32)
            flags = (0 if shared else 2) | (0 if blocking else 1)
            handle = wintypes.HANDLE(msvcrt.get_osfhandle(stream.fileno()))
            if not kernel.LockFileEx(handle, flags, 0, 1, 0, overlapped):
                code = ctypes.get_last_error()
                if code == 33 and not blocking:
                    yield False
                    return
                raise ctypes.WinError(code)
        else:
            import fcntl
            mode = fcntl.LOCK_SH if shared else fcntl.LOCK_EX
            try:
                fcntl.flock(stream, mode | (0 if blocking else fcntl.LOCK_NB))
            except BlockingIOError:
                yield False
                return
        yield True


def git(root, *args):
    return subprocess.check_output(["git", *args], cwd=root,
                                   env={**os.environ, "GIT_OPTIONAL_LOCKS": "0"})


def local_snapshot(root, patterns):
    """Use file content, never Git or the mutable cache, for a standalone project."""
    files = {}
    for pattern in patterns:
        glob = relative(pattern).as_posix()
        if glob == "**" or glob.endswith("/**"):
            glob += "/*"
        for path in root.glob(glob):
            name = path.relative_to(root)
            if any(part.lower() in (".sashiko", ".git") for part in name.parts):
                continue
            if path.is_symlink() or not path.resolve().is_relative_to(root):
                raise ValueError(f"input escapes project: {name}")
            if path.is_file():
                mode = "100755" if path.stat().st_mode & 0o111 else "100644"
                files[name.as_posix()] = ("local", digest(path), mode)
    return files


def snapshot(root, patterns):
    if not patterns:
        return {}
    specs = [":(glob)" + relative(p).as_posix() for p in patterns]
    tracked = git(root, "ls-files", "--stage", "-z", "--", *specs)
    files = {}
    for entry in tracked.split(b"\0"):
        if not entry:
            continue
        info, raw = entry.split(b"\t", 1)
        mode, oid, stage = info.decode().split()
        if stage != "0" or mode not in ("100644", "100755"):
            raise ValueError(f"unresolved or unsupported input {os.fsdecode(raw)}")
        files[os.fsdecode(raw)] = ("git", oid, mode)
    local = git(root, "ls-files", "--modified", "--others", "--exclude-standard", "-z", "--", *specs)
    for raw in set(local.split(b"\0")) - {b""}:
        name = os.fsdecode(raw)
        path = root / relative(name)
        if path.is_symlink() or not path.resolve().is_relative_to(root):
            raise ValueError(f"input escapes project: {name}")
        if path.is_file():
            files[name] = ("local", digest(path), "100755" if path.stat().st_mode & 0o111 else "100644")
        else:
            files.pop(name, None)
    return files


def materialize_git_blobs(root, dest, files):
    tracked = [(name, oid) for name, (kind, oid, _) in files.items() if kind == "git"]
    if not tracked:
        return
    # Feed all requests from a file so neither of Git's pipes can block the other.
    with tempfile.TemporaryFile() as requests:
        for _, oid in tracked:
            requests.write(oid.encode("ascii") + b"\n")
        requests.seek(0)
        with subprocess.Popen(["git", "cat-file", "--batch"], cwd=root, stdin=requests,
                              stdout=subprocess.PIPE) as proc, proc.stdout as blobs:
            for name, oid in tracked:
                header = blobs.readline().split()
                if len(header) != 3 or header[:2] != [oid.encode("ascii"), b"blob"]:
                    raise ValueError(f"missing Git blob for {name}")
                remaining = int(header[2])
                target = dest / relative(name)
                target.parent.mkdir(parents=True, exist_ok=True)
                with target.open("wb") as stream:
                    while remaining > 0:
                        block = blobs.read(min(remaining, 1024 * 1024))
                        if not block:
                            raise ValueError(f"truncated Git blob for {name}")
                        stream.write(block)
                        remaining -= len(block)
                if blobs.read(1) != b"\n":
                    raise ValueError(f"invalid Git blob response for {name}")
            if proc.wait():
                raise subprocess.CalledProcessError(proc.returncode, proc.args)


def materialize(root, dest, files, stats, local):
    materialize_git_blobs(root, dest, files)
    for name, (kind, oid, mode) in files.items():
        target = dest / relative(name)
        if kind != "git":
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(root / name, target)
            if digest(target) != oid:
                raise ValueError(f"input changed during cook: {name}")
        if target.stat().st_size <= 1024:
            data = target.read_bytes()
            if data.startswith(b"version https://git-lfs.github.com/spec/v1"):
                pointer = re.fullmatch(rb"version https://git-lfs.github.com/spec/v1\r?\n"
                                       rb"oid sha256:([0-9a-f]{64})\r?\nsize (\d+)\s*", data)
                if not pointer:
                    raise ValueError(f"invalid LFS pointer: {name}")
                source = root / name
                size = int(pointer[2])
                expected = pointer[1].decode()
                verified = False
                if source.is_file() and source.stat().st_size == size:
                    shutil.copyfile(source, target)
                    verified = target.stat().st_size == size and digest(target) == expected
                if not verified and local:
                    raise ValueError(f"local project requires materialized LFS input: {name}")
                if not verified:
                    env = dict(os.environ)
                    env.pop("GIT_LFS_SKIP_SMUDGE", None)
                    with target.open("wb") as stream:
                        subprocess.run(["git", "lfs", "smudge", "--", name], cwd=root, env=env,
                                       input=data, stdout=stream, check=True)
                    if target.stat().st_size != size or digest(target) != expected:
                        raise ValueError(f"LFS materialization failed: {name}")
                stats["lfs_materializations"] += 1
        if mode == "100755":
            target.chmod(0o755)


def expand(args, variables):
    if not isinstance(args, list) or not args or not all(isinstance(v, str) for v in args):
        raise ValueError("expected a nonempty command argument array")
    pattern = r"\{(" + "|".join(variables) + r")\}"
    result = [re.sub(pattern, lambda m: str(variables[m[1]]), v) for v in args]
    # Canonicalized Windows paths use the verbatim namespace. Neither the OS
    # nor Python will then translate a recipe's forward slashes for us.
    return [arg.replace("/", "\\") if arg.startswith("\\\\?\\") else arg for arg in result]


def output_files(root, name):
    path = root / relative(name)
    if not path.resolve().is_relative_to(root) or path.is_symlink():
        raise ValueError(f"output escapes staging: {name}")
    if path.is_file():
        return {".": path}
    if not path.is_dir():
        raise ValueError(f"missing output: {name}")
    result = {}
    for child in path.rglob("*"):
        if child.is_symlink() or not child.resolve().is_relative_to(path):
            raise ValueError(f"linked output: {child}")
        if child.is_file():
            result[child.relative_to(path).as_posix()] = child
        elif not child.is_dir():
            raise ValueError(f"unsupported output: {child}")
    if not result:
        raise ValueError(f"empty output: {name}")
    return result


def mount(files, prefix, tree):
    base = relative(prefix, allow_root=True)
    for name, checksum in tree.items():
        path = (base / relative(name, allow_root=True)).as_posix()
        relative(path)
        if path in files:
            raise ValueError(f"duplicate package file: {path}")
        files[path] = checked_hash(checksum)


class Project:
    def __init__(self, manifest, cook, target, profile, store, private, prefix, local):
        self.local = local
        self.snapshot = local_snapshot if local else snapshot
        self.manifest = manifest.resolve()
        self.root = self.manifest.parent
        self.shared = Path(store)
        self.common = self.shared.parents[1]
        self.store = self.shared / "projects" / "v1"
        for name in ("objects", "steps", "packages", "leases", "scratch"):
            (self.store / name).mkdir(parents=True, exist_ok=True)
        self.selection = Path(private) / "sashiko-selections" / key([prefix + manifest.name, target, profile])
        self.cook = cook
        self.target = target
        self.profile = profile
        self.steps = {}
        self.active = set()
        self.records = set()
        self.verified = set()
        self.snapshots = []
        self.stats = dict(step_executions=0, executed_steps=[], step_hits=0, object_bytes_written=0,
                          manifest_bytes_written=0, lfs_materializations=0)

    def object(self, oid):
        path = self.store / "objects" / checked_hash(oid)
        if oid not in self.verified:
            if digest(path) != oid:
                raise ValueError(f"damaged cooked object {oid}")
            self.verified.add(oid)
        return path

    def install(self, path):
        oid = digest(path)
        dest = self.store / "objects" / oid
        if not dest.exists():
            # Equipment conversions take this same object lock. The extra link pins
            # project bytes even if an older equipment-only cooker sweeps its index.
            canonical = self.shared / "objects" / oid
            gates = self.shared / "object-locks"
            gates.mkdir(exist_ok=True)
            canonical.parent.mkdir(exist_ok=True)
            with lock(gates / oid[:2]):
                if not canonical.exists():
                    with tempfile.NamedTemporaryFile(dir=self.store / "scratch", delete=False) as temp:
                        with path.open("rb") as source:
                            shutil.copyfileobj(source, temp)
                    staged = Path(temp.name)
                    if digest(staged) != oid:
                        raise ValueError(f"output changed during publication: {path}")
                    staged.replace(canonical)
                    self.stats["object_bytes_written"] += canonical.stat().st_size
                elif digest(canonical) != oid:
                    raise ValueError(f"damaged shared object {oid}")
                os.link(canonical, dest)
            self.verified.add(oid)
        else:
            self.object(oid)
        return oid

    def files(self, mappings):
        files = {}
        for prefix, reference in mappings.items():
            name, output = reference.split(":", 1)
            mount(files, prefix, self.step(name)[output])
        return files

    def populate(self, directory, files, link):
        for name, oid in files.items():
            dest = directory / relative(name)
            dest.parent.mkdir(parents=True, exist_ok=True)
            if link:
                os.link(self.object(oid), dest)
            else:
                shutil.copyfile(self.object(oid), dest)

    def step(self, name):
        if name in self.active:
            raise ValueError(f"cyclic cook dependency: {name}")
        if name in self.steps:
            return self.steps[name]
        self.active.add(name)
        spec = self.config["steps"][name]
        unknown = spec.keys() - {"command", "inputs", "outputs", "dependencies", "toolchain", "env",
                                 "cache", "external"}
        if unknown:
            raise ValueError(f"{name}: unknown fields {sorted(unknown)}")
        args = spec["command"]
        vars = {"cook": self.cook, "python": sys.executable, "profile": self.profile}
        patterns = expand(spec["inputs"], vars) if spec.get("inputs") else []
        inputs = self.snapshot(self.root, patterns)
        self.snapshots.append((patterns, inputs))
        deps = self.files(spec.get("dependencies", {}))
        env = {k: os.environ.get(k) for k in spec.get("env", [])}
        # System variables required for starting processes. Project-specific variables are opt-in.
        system = ("PATH", "SystemRoot", "TEMP", "TMP", "TMPDIR", "HOME", "USERPROFILE",
                  "LOCALAPPDATA", "APPDATA", "COMSPEC", "PATHEXT", "LANG", "LC_ALL")
        child_env = {k: os.environ[k] for k in system if k in os.environ}
        child_env.update({k: v for k, v in env.items() if v is not None})
        child_env["PYTHONDONTWRITEBYTECODE"] = "1"
        probe = None
        if "toolchain" in spec:
            probe = subprocess.check_output(expand(spec["toolchain"], vars), cwd=self.root,
                                            env=child_env, stderr=subprocess.STDOUT)
        external = spec.get("external", {})
        for path, pin in external.items():
            relative(path)
            checked_hash(pin["sha256"])
        command = expand(args, {"profile": self.profile})
        tools = {}
        for token in ("cook", "python"):
            if any("{" + token + "}" in arg for arg in args):
                tools[token] = digest(Path(vars[token]))
        if "{" not in args[0]:
            executable = shutil.which(args[0], path=child_env.get("PATH"))
            if not executable:
                raise ValueError(f"missing tool {args[0]}")
            tools["command"] = digest(Path(executable))
        recipe = key([1, spec, command, inputs, deps, tools, probe.hex() if probe is not None else None, env,
                      platform.system(), platform.machine()])
        record = self.store / "steps" / recipe
        cacheable = spec.get("cache", True)
        if cacheable and record.is_file():
            saved = json.loads(record.read_bytes())
            result = saved["outputs"]
            if saved["checksum"] != key([recipe, result]):
                raise ValueError(f"damaged step record: {name}")
            for tree in result.values():
                for oid in tree.values():
                    self.object(oid)
            self.stats["step_hits"] += 1
        else:
            with tempfile.TemporaryDirectory(dir=self.store / "scratch") as work:
                scratch = Path(work)
                for folder in ("input", "out", "deps"):
                    vars[folder] = scratch / folder
                    vars[folder].mkdir()
                materialize(self.root, vars["input"], inputs, self.stats, self.local)
                for path, pin in external.items():
                    dest = vars["input"] / relative(path)
                    if dest.exists():
                        raise ValueError(f"duplicate external input: {path}")
                    dest.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(self.root / pin["path"], dest)
                    if digest(dest) != pin["sha256"]:
                        raise ValueError(f"external input checksum mismatch: {path}")
                self.populate(vars["deps"], deps, link=False)
                self.stats["step_executions"] += 1
                self.stats["executed_steps"].append(name)
                vars["conversion_cache"] = self.shared
                bypass = scratch / "skip-step-cache"
                child_env["SASHIKO_STEP_CACHE_BYPASS"] = str(bypass)
                if probe is not None:
                    probe_output = scratch / "toolchain-output"
                    probe_output.write_bytes(probe)
                    child_env["SASHIKO_STEP_TOOLCHAIN_OUTPUT"] = str(probe_output)
                subprocess.run(expand(args, vars), cwd=vars["input"], env=child_env, check=True)
                cacheable = cacheable and not bypass.exists()
                result = {out: {p: self.install(f) for p, f in output_files(vars["out"], out).items()}
                          for out in spec["outputs"]}
            if cacheable:
                self.stats["manifest_bytes_written"] += publish(
                    record, {"outputs": result, "checksum": key([recipe, result])})
        if cacheable:
            self.records.add(recipe)
        self.active.remove(name)
        self.steps[name] = result
        return result

    def prepare(self):
        source = self.manifest.read_bytes()
        self.config = tomllib.loads(source.decode("utf-8"))
        if self.config["version"] != 1:
            raise ValueError("unsupported asset project version")
        checkout = (self.root if self.local else
                    Path(git(self.root, "rev-parse", "--show-toplevel").decode().strip()).resolve())
        self.root = (self.root / self.config.get("input_root", ".")).resolve()
        if not self.root.is_relative_to(checkout):
            raise ValueError("input_root must be inside the project or its selected Git worktree")
        files = self.files(self.config["targets"][self.target]["files"])
        if not files:
            raise ValueError("empty asset target")
        if self.manifest.read_bytes() != source or any(self.snapshot(self.root, p) != s for p, s in self.snapshots):
            raise ValueError("asset inputs changed during preparation; retry")
        generation = key(files)
        package = self.store / "packages" / generation
        if not package.is_dir():
            with tempfile.TemporaryDirectory(dir=self.store / "scratch") as work:
                new = Path(work) / "package"
                self.populate(new / "files", files, link=True)
                self.stats["manifest_bytes_written"] += publish(new / "manifest.json", files)
                new.rename(package)
        self.verify_package(generation)
        self.selection.parent.mkdir(exist_ok=True)
        selection = {"generation": generation, "steps": sorted(self.records)}
        if not self.selection.exists() or self.selection.read_bytes() != encoded(selection):
            self.stats["manifest_bytes_written"] += publish(self.selection, selection)
        return generation

    def verify_package(self, generation):
        package = self.store / "packages" / checked_hash(generation)
        files = json.loads((package / "manifest.json").read_bytes())
        if key(files) != generation:
            raise ValueError(f"damaged package manifest: {generation}")
        view = output_files(package, "files")
        if view.keys() != files.keys():
            raise ValueError(f"damaged package layout: {generation}")
        for name, oid in files.items():
            if not view[name].samefile(self.object(oid)):
                raise ValueError(f"damaged package file: {name}")
        return files

    def gc(self):
        pins = set()
        records = set()
        objects = set()
        for private in [self.common, *(self.common / "worktrees").glob("*")]:
            for path in (private / "sashiko-selections").glob("*"):
                if path.name.startswith(".pending-"):
                    path.unlink()
                    continue
                pin = json.loads(path.read_bytes())
                pins.add(checked_hash(pin["generation"]))
                records.update(map(checked_hash, pin["steps"]))
        for package in (self.store / "packages").iterdir():
            lease = self.store / "leases" / checked_hash(package.name)
            with lock(lease, blocking=False) as unused:
                if unused and package.name not in pins:
                    shutil.rmtree(package)
                else:
                    objects.update(self.verify_package(package.name).values())
            if not package.exists():
                lease.unlink()
        for path in (self.store / "steps").iterdir():
            if path.name in records:
                record = json.loads(path.read_bytes())
                if key([path.name, record["outputs"]]) != record["checksum"]:
                    raise ValueError(f"damaged step record {path.name}")
                for tree in record["outputs"].values():
                    objects.update(tree.values())
            else:
                path.unlink()
        for path in (self.store / "objects").iterdir():
            if path.name not in objects:
                path.unlink()
        for child in (self.store / "scratch").iterdir():
            if child.is_dir():
                shutil.rmtree(child)
            else:
                child.unlink()


def main(cook, store, private, prefix, argv):
    boundary = argv.index("--") if "--" in argv else len(argv)
    child = argv[boundary + 1:]
    parser = argparse.ArgumentParser()
    parser.add_argument("operation", choices=("run", "preview", "export", "gc"))
    parser.add_argument("--project", type=Path, required=True)
    parser.add_argument("--local", action="store_true", help="use project files and .sashiko without Git")
    parser.add_argument("--target")
    parser.add_argument("--profile", default="default")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args(argv[:boundary])
    if args.operation != "gc" and not args.target:
        parser.error("--target is required")
    if bool(child) != (args.operation in ("run", "preview")):
        parser.error("run and preview require -- COMMAND [ARG ...]")
    if bool(args.output) != (args.operation == "export"):
        parser.error("export requires --output")
    project = Project(args.project, cook, args.target, args.profile, store, private, prefix, args.local)
    with ExitStack() as running:
        with lock(project.store / "write.lock"), lock(project.shared / "build.lock", shared=True):
            if args.operation == "gc":
                project.gc()
                return 0
            try:
                generation = project.prepare()
            except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError) as error:
                if args.operation != "preview" or not project.selection.is_file():
                    raise
                generation = json.loads(project.selection.read_bytes())["generation"]
                project.verify_package(generation)
                print(f"preview using previous generation {generation}: {error}", file=sys.stderr)
            lease = project.store / "leases" / generation
            running.enter_context(lock(lease, shared=True))
        package = project.store / "packages" / generation / "files"
        print(json.dumps({"generation": generation, **project.stats}), file=sys.stderr, flush=True)
        if args.operation == "export":
            output = args.output.absolute()
            if output.exists() or output.resolve().is_relative_to(project.store):
                raise ValueError(f"expected a new export directory outside the store: {output}")
            output.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryDirectory(dir=output.parent) as work:
                export = Path(work) / "package"
                shutil.copytree(package, export)
                export.rename(output)
            return 0
        return subprocess.run(child, env={**os.environ, "SASHIKO_ASSET_PACKAGE": str(package),
                                          "SASHIKO_ASSET_LEASE": str(lease)}).returncode


if __name__ == "__main__":
    try:
        sys.exit(main(*sys.argv[1:5], sys.argv[5:]))
    except (KeyError, ValueError, TypeError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"asset project: {error}")
