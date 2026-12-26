import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from select_checks import ALL, DUAL, LINUX, WINDOWS, changed, impact, select


class SelectionTests(unittest.TestCase):
    def test_documents_do_not_hide_fixtures(self):
        for path in ("AGENTS.md", ".agents/skills/sashiko-job-wakeup/SKILL.md",
                     "docs/design/design.pdf", "docs/design/vulkan.md",
                     "docs/development/ci.md", "docs/guides/projects.md",
                     "verification/README.md", "verification/scenes/physics/README.md",
                     "verification/scenes/animation/README.md",
                     "examples/echoes-of-the-valley/docs/play.md",
                     "verification/scenes/renderer/docs/viewer.md",
                     "docs/verification/current.md", "docs/README.md"):
            self.assertEqual(impact(path), {"docs"})
        for path in ("docs/verification/data.json", "docs/development/fixture.png",
                     "crates/example/README.md", ".agents/skills/example/tool.py"):
            self.assertEqual(impact(path), ALL)

        self.assertIn("asset", impact("verification/scenes/renderer/assets/bistro/README.md"))
        self.assertIn("rust", impact("verification/scenes/renderer/docs/fixture.json"))
        self.assertIn("rust", impact("examples/echoes-of-the-valley/profile/sugi-poses.json"))

    def test_policy_and_code_use_the_union_of_checks(self):
        policy = impact("AGENTS.md")
        result = select(policy)
        self.assertTrue(result["docs"])
        self.assertFalse(any(result[key] for key in ("rust", "workers", "webgpu", "asset",
                                                     "dependencies", "check", "backend")))
        self.assertEqual(select(policy | impact(".github/workflows/ci.yml")), select(ALL))
        result = select(policy | impact("examples/echoes-of-the-valley/inspect/play.py"))
        self.assertTrue(result["docs"] and result["cpu_release"] and result["check"])

    def test_project_and_capture_owners_select_their_contracts(self):
        for path in ("tools/sashiko-profile/frame_capture.py", "tools/sashiko-profile/tracy/controller.py",
                     "tools/sashiko-qa/visual_diff.py", "verification/scenes/renderer/pipeline/bistro/verify_lfs_assets.py"):
            self.assertIn("asset", impact(path))
        self.assertTrue({"asset", "cpu"} <= impact("tools/sashiko-profile/cpu_profile/host_policy.py"))
        for path in ("verification/scenes/audio/verify_studio.py", "verification/hosts/jobs-web/build.py"):
            self.assertIn("workers", impact(path))
        for path in ("verification/scenes/frame/src/desktop.rs", "verification/scenes/frame/qa/cut.toml"):
            self.assertEqual(impact(path), {"rust", "cpu", "asset"})
        self.assertTrue({"asset", "vulkan", "d3d12", "presentation"} <=
                        impact("verification/scenes/renderer/src/bin/scene-viewer.rs"))

    def test_offscreen_effects_select_existing_native_lanes(self):
        for source in ("post.rs", "vfx.rs", "shared/capture.rs"):
            areas = impact("verification/scenes/effects/src/bin/" + source)
            result = select(areas)
            self.assertTrue(result["rust"])
            self.assertFalse(result["asset"])
            self.assertEqual({(r["os"], r["backend"]) for r in result["check_matrix"]["include"]},
                             {(LINUX, "vulkan"), (WINDOWS, DUAL)})
            self.assertEqual(select(areas | ALL), select(ALL))
        self.assertEqual(impact("verification/scenes/effects/Cargo.toml"), ALL)

    def test_full_matrix_preserves_backend_coverage(self):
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
            (DUAL+",presentation", "diagnostics"), ("vulkan", "tracy"), (DUAL, "tracy-shipping"),
            (DUAL, "tracy-development")})
        self.assertTrue(all(result[k] for k in ("rust", "asset", "workers", "docs", "dependencies",
                                                "linux_release", "cpu_release", "webgpu", "backend", "check")))

    def test_dependency_cache_readers_have_a_single_producer_in_full_ci(self):
        full = select(ALL)
        for matrix in ("check_matrix", "backend_matrix"):
            def key(lane):
                return (lane.get("os", WINDOWS), lane.get("cache_backend", lane["backend"]),
                        lane.get("cache_suite", lane.get("suite", "")))

            writers = [key(lane) for lane in full[matrix]["include"] if "cache_backend" not in lane]
            self.assertEqual(len(writers), len(set(writers)))
            self.assertLess(len(writers), len(full[matrix]["include"]))
            for areas in (ALL, {"vulkan"}, {"d3d12"}, {"presentation"}, {"cpu"}):
                for lane in select(areas)[matrix]["include"]:
                    self.assertIn(key(lane), writers)
                    if "cache_backend" in lane:
                        self.assertEqual(lane.get("os", WINDOWS), WINDOWS)
                        self.assertTrue(lane.get("native_modes") or lane.get("configs"))

    def test_windows_release_modes_share_their_backend_checkout(self):
        # Dual presentation runs both modes in the release workspace instead.
        for areas, expected in [
            (ALL, {"vulkan", "d3d12", DUAL, "vulkan,presentation", "d3d12,presentation"}),
            ({"rust", "vulkan"}, {"vulkan", "vulkan,presentation", DUAL}),
            ({"rust", "d3d12"}, {"d3d12", "d3d12,presentation", DUAL}),
            ({"rust", "presentation"}, {"vulkan,presentation", "d3d12,presentation"}),
            ({"rust", "cpu"}, set()),
        ]:
            with self.subTest(areas=areas):
                lanes = select(areas)["check_matrix"]["include"]
                pairs = [(lane["os"], lane["backend"], mode) for lane in lanes
                         for mode in lane.get("native_modes", "").split()]
                self.assertCountEqual(pairs, [(WINDOWS, backend, mode) for backend in expected
                                              for mode in ("shipping", "development")])

    def test_representative_and_specialized_changes(self):
        ordinary = select(impact("crates/sashiko-physics/src/lib.rs"))
        self.assertTrue(ordinary["rust"] and ordinary["lint"])
        self.assertFalse(ordinary["check"] or ordinary["backend"] or ordinary["cpu_release"])
        self.assertTrue(select(impact("verification/hosts/inspector-door/verify.py"))["cpu_release"])
        dx = select(impact("crates/sashiko-renderer-core/src/backends/d3d12/queue.rs"))
        self.assertEqual({r["backend"] for r in dx["check_matrix"]["include"]},
                         {"d3d12", "d3d12,presentation", DUAL, DUAL+",presentation"})
        self.assertFalse(dx["linux_release"])
        for path, outputs in [
            ("crates/sashiko-renderer-core/src/webgpu.rs", ("rust", "webgpu")),
            ("crates/sashiko-renderer-core/src/backends/vulkan.rs", ("linux_release", "backend")),
            ("crates/sashiko-renderer-core/src/presentation/window.rs", ("backend", "check")),
            ("crates/sashiko-renderer-pbr/shaders/material/map.hlsli", ("asset", "webgpu", "backend")),
            ("crates/sashiko-physics/examples/check_replay.mjs", ("rust", "webgpu", "workers")),
            ("crates/sashiko-physics/fixtures/replay.rs", ("rust", "webgpu", "workers")),
            ("crates/sashiko-animation/src/lib.rs", ("rust", "workers")),
            ("tools/crates/sashiko-wgsl/src/lib.rs", ("rust", "asset", "webgpu")),
            ("tools/sashiko-asset-cook/src/main.rs", ("rust", "asset")),
            ("crates/sashiko-asset-renderer/src/scene/display.rs", ("cpu_release", "backend", "asset", "webgpu")),
            ("tools/crates/sashiko-lighting/src/probes.rs", ("cpu_release", "backend", "asset", "webgpu")),
            ("tools/crates/sashiko-lighting/shaders/transport/bake_transport.comp.hlsl", ("asset", "backend")),
            ("tools/crates/sashiko-lightmap-bake/src/budget.rs", ("rust", "backend", "asset")),
            ("verification/scenes/renderer/src/main.rs", ("rust", "backend", "asset")),
        ]:
            with self.subTest(path=path):
                self.assertTrue(all(select(impact(path))[k] for k in outputs))
        for path in ("Cargo.lock", ".cargo/config.toml", ".github/workflows/ci.yml",
                     "crates/sashiko-renderer-core/src/graph.rs", "tools/thing/build.rs",
                     "tools/crates/sashiko-authoring/src/lib.rs", "new/file"):
            self.assertEqual(impact(path), ALL)

    def test_physics_compute_inputs_cover_both_native_backends(self):
        for path in ("crates/sashiko-physics/shaders/rays.comp.hlsl",
                     "crates/sashiko-physics/shaders/independent.comp.dxil",
                     "crates/sashiko-physics/shaders/rays.comp.spv",
                     "crates/sashiko-physics/src/batch/gpu/transfer.rs"):
            with self.subTest(path=path):
                result = select(impact(path))
                self.assertTrue(result["rust"] and result["linux_release"])
                self.assertTrue({"vulkan", "d3d12", DUAL} <=
                                {r["backend"] for r in result["check_matrix"]["include"] if r.get("native_modes")})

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
                docs = Path("docs/design/design.pdf")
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
