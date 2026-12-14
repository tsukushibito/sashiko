import unittest
from workspace_artifacts import dependents, inventory


def entry(path, revision="a"):
    return f"100644 blob {revision * 40}\t{path}".encode() + b"\0"


class LinkedArtifactsTests(unittest.TestCase):
    def test_rebuild_boundary_includes_renames_and_deleted_sources(self):
        shared = entry("Cargo.lock") + entry("crates/sashiko-renderer/src/light.rs")
        src = "crates/sashiko-physics/src/backend.rs"
        fixed, sources, _ = inventory(shared + entry(src))
        for files in (b"", entry(src, "b"), entry(src + ".rs")):
            new_fixed, new_sources, _ = inventory(shared + files)
            self.assertEqual(fixed, new_fixed)
            self.assertNotEqual(sources["sashiko-physics"], new_sources["sashiko-physics"])
        for path in ("crates/sashiko-physics/build.rs", "crates/sashiko-physics/Cargo.toml",
                     "crates/sashiko-physics/tests/input.bin", ".cargo/config.toml"):
            self.assertNotEqual(fixed, inventory(shared + entry(src) + entry(path))[0])

    def test_prose_neither_invalidates_artifacts_nor_gets_backdated(self):
        code = entry("crates/sashiko/src/lib.rs")
        snapshot = inventory(code)
        for path in ("AGENTS.md", "docs/guides/development.md", "docs/verification/current.md"):
            self.assertEqual(inventory(code + entry(path)), snapshot)
        for path in ("docs/verification/fixture.png", "crates/sashiko/README.md",
                     ".github/workflows/ci.yml", "tools/ci/select_checks.py"):
            self.assertNotEqual(inventory(code + entry(path))[0], snapshot[0])

    def test_invalidate_transitive_consumers_including_test_cycles(self):
        deps = {"math": [], "physics": ["math"], "game": ["physics", "fixture"],
                "fixture": ["game"], "renderer": []}
        metadata = {"packages": [{"id": k, "name": k} for k in deps],
                    "resolve": {"nodes": [{"id": k, "dependencies": v} for k, v in deps.items()]}}
        self.assertEqual(dependents(metadata, {"math"}), ["fixture", "game", "math", "physics"])
