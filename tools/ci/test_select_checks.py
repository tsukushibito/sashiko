import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from select_checks import ALL, DUAL, LINUX, WINDOWS, changed, impact, select


class SelectionTests(unittest.TestCase):
    def test_documents_do_not_hide_fixtures(self):
        for path in ("docs/tmp/design.pdf", "docs/design/vulkan.md", "docs/guides/ci.md",
                     "docs/verification/current.md", "docs/README.md"):
            self.assertEqual(impact(path), {"docs"})
        for path in ("docs/verification/data.json", "docs/verification/bistro-preview.png"):
            self.assertEqual(impact(path), ALL)

    def test_full_matrix_preserves_every_existing_lane(self):
        result = select(ALL)
        self.assertEqual({(v["os"], v["backend"]) for v in result["check_matrix"]["include"]},
                         {(LINUX, "cpu"), (LINUX, "vulkan")} |
                         {(WINDOWS, api) for api in ("cpu", "presentation", "vulkan", "d3d12",
                          DUAL, "vulkan,presentation", "d3d12,presentation", DUAL+",presentation")})
        suites = result["backend_matrix"]["include"]
        diagnostics = [feature for lane in suites if lane["backend"] == DUAL
                       for feature in lane.get("diagnostics", "").split()]
        self.assertCountEqual(diagnostics, ["vulkan-diagnostics", "d3d12-diagnostics",
                                            "graph-diagnostics", "development-validation"])
        self.assertEqual({(s["backend"], s["suite"]) for s in suites}, {
            (DUAL+",presentation", "diagnostics"), ("vulkan", "release"), ("d3d12", "release"),
            (DUAL, "release"), ("vulkan", "tracy"), (DUAL, "tracy-shipping"),
            (DUAL, "tracy-development")})
        self.assertTrue(all(result[k] for k in ("rust", "asset", "workers", "docs", "dependencies",
                                                "linux_release", "cpu_release", "webgpu", "backend", "check")))

    def test_representative_and_specialized_changes(self):
        ordinary = select(impact("crates/sashiko-physics/src/lib.rs"))
        self.assertTrue(ordinary["rust"] and ordinary["lint"])
        self.assertFalse(ordinary["check"] or ordinary["backend"] or ordinary["cpu_release"])
        self.assertTrue(select(impact("tools/inspect/verify.py"))["cpu_release"])
        dx = select(impact("crates/sashiko-renderer-core/src/backends/d3d12/queue.rs"))
        self.assertEqual({r["backend"] for r in dx["check_matrix"]["include"]},
                         {"d3d12", "d3d12,presentation", DUAL, DUAL+",presentation"})
        self.assertFalse(dx["linux_release"])
        for path, outputs in [
            ("crates/sashiko-renderer-core/src/webgpu.rs", ("rust", "webgpu")),
            ("crates/sashiko-renderer-core/src/backends/vulkan.rs", ("linux_release", "backend")),
            ("crates/sashiko-renderer-core/src/presentation/window.rs", ("backend", "check")),
            ("crates/sashiko-renderer/shaders/material/map.hlsli", ("asset", "webgpu", "backend")),
            ("crates/sashiko-physics/examples/check_replay.mjs", ("rust", "webgpu", "workers")),
            ("crates/sashiko-physics/fixtures/replay.rs", ("rust", "webgpu", "workers")),
            ("crates/sashiko-animation/src/lib.rs", ("rust", "workers")),
            ("tools/sashiko-asset-cook/src/main.rs", ("rust", "asset")),
            ("crates/sashiko-lighting/src/probes.rs", ("cpu_release", "backend", "asset", "webgpu")),
            ("crates/sashiko-lighting/shaders/transport/bake_transport.comp.hlsl", ("asset", "backend")),
            ("crates/sashiko-lightmap-bake/src/budget.rs", ("rust", "backend", "asset")),
            ("examples/renderer-scenes/src/main.rs", ("rust", "backend", "asset")),
        ]:
            with self.subTest(path=path):
                self.assertTrue(all(select(impact(path))[k] for k in outputs))
        for path in ("Cargo.lock", ".cargo/config.toml", ".github/workflows/ci.yml",
                     "crates/sashiko-renderer-core/src/graph.rs", "tools/thing/build.rs", "new/file"):
            self.assertEqual(impact(path), ALL)

    def test_physics_compute_inputs_cover_both_native_backends(self):
        for path in ("crates/sashiko-physics/shaders/rays.comp.hlsl",
                     "crates/sashiko-physics/shaders/independent.comp.dxil",
                     "crates/sashiko-physics/shaders/rays.comp.spv",
                     "crates/sashiko-physics/src/backend/batch/gpu/transfer.rs"):
            with self.subTest(path=path):
                result = select(impact(path))
                self.assertTrue(result["rust"] and result["linux_release"])
                self.assertTrue({"vulkan", "d3d12", DUAL} <=
                                {r["backend"] for r in result["backend_matrix"]["include"]})

    def test_git_diff_includes_deletions_renames_and_platform_code(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, {
                "GIT_AUTHOR_NAME": "CI", "GIT_COMMITTER_NAME": "CI",
                "GIT_AUTHOR_EMAIL": "ci@example.invalid", "GIT_COMMITTER_EMAIL": "ci@example.invalid"}):
            old = Path.cwd()
            os.chdir(tmp)
            try:
                subprocess.run(["git", "init", "-q"], check=True)
                src = Path("crates/sashiko-physics/src/portable.rs")
                src.parent.mkdir(parents=True)
                src.write_text("fn example() {}", encoding="utf8")
                docs = Path("docs/tmp/design.pdf")
                docs.parent.mkdir(parents=True)
                subprocess.run(["git", "add", "."], check=True)
                subprocess.run(["git", "commit", "-qm", "base"], check=True)
                src.rename(docs)
                subprocess.run(["git", "add", "-A"], check=True)
                subprocess.run(["git", "commit", "-qm", "rename"], check=True)
                self.assertEqual(changed("HEAD^")[0], {"docs", "rust"})
                docs.unlink()
                src.write_text("#[cfg(target_os = \"linux\")] fn test() {}", encoding="utf8")
                subprocess.run(["git", "add", "-A"], check=True)
                subprocess.run(["git", "commit", "-qm", "linux"], check=True)
                self.assertEqual(changed("HEAD^")[0], ALL)
                self.assertEqual(changed("0" * 40)[0], ALL)
            finally:
                os.chdir(old)
