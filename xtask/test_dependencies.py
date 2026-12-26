"""Regression checks for checkout-free engine builds."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from check_dependencies import violations


class Boundaries(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.engine = self.root / "crates/render"
        (self.engine / "src").mkdir(parents=True)
        self.package = {"manifest_path": str(self.engine / "Cargo.toml"), "dependencies": []}
        self.metadata = {"workspace_root": str(self.root), "packages": [self.package]}

    def test_engine_can_use_dev_helpers_but_not_optional_or_build_tools(self):
        dep = {"name": "cook", "kind": "dev", "path": str(self.root / "tools/cook")}
        self.package["dependencies"].append(dep)
        self.assertFalse(list(violations(self.metadata)))
        for kind in (None, "build"):
            dep.update(kind=kind, optional=True)
            self.assertTrue(list(violations(self.metadata)))

    def test_build_and_embedded_inputs(self):
        (self.engine / "src/lib.rs").write_text(
            'const FONT: &[u8] = include_bytes!("../../../examples/app/font");')
        (self.engine / "build.rs").write_text('fn main() { load("../../tools/private/map"); }')
        self.assertEqual(len(list(violations(self.metadata))), 2)

    def test_manifest_and_windows_paths_cannot_embed_production_tools(self):
        (self.engine / "src/lib.rs").write_text(
            'const D: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), '
            '"/../../tools/crates/cook/data"));\n'
            r'const E: &str = include_str!(r"..\..\..\tools\app\file");')
        self.assertEqual(len(list(violations(self.metadata))), 2)

    def test_multiline_includes_check_both_source_and_manifest_paths(self):
        source = self.engine / "src/nested"
        source.mkdir()
        (source / "asset.rs").write_text(
            'const A: &[u8] = include_bytes!(\n    "../../../../tools/app/a"\n);\n'
            'const B: &str = include_str!(concat!(\n    env!("CARGO_MANIFEST_DIR"),\n'
            '    "/../../verification/fixtures/b"\n));\n'
            'const C: &str = include_str!("../../shaders/local");\n')
        self.assertEqual(len(list(violations(self.metadata))), 2)

    def test_cpu_library_cannot_pull_renderer_through_a_shared_helper(self):
        crates = self.root / "crates"
        edge = {"name": "gpu", "path": str(crates / "sashiko-renderer-core"),
                "kind": "dev", "optional": True}
        self.package["manifest_path"] = str(crates / "sashiko-asset/Cargo.toml")
        self.package["dependencies"] = [
            {"name": "helper", "kind": None, "path": str(crates / "helper")}]
        self.metadata["packages"].append({
            "manifest_path": str(crates / "helper/Cargo.toml"), "dependencies": [edge]})
        self.assertFalse(list(violations(self.metadata)))
        for kind in ("build", None):
            edge["kind"] = kind
            self.assertIn("sashiko-asset -> helper -> sashiko-renderer-core",
                          next(violations(self.metadata)))
        self.package["manifest_path"] = str(crates / "sashiko-asset-renderer/Cargo.toml")
        self.assertFalse(list(violations(self.metadata)))

    def test_view_driver_cannot_pull_in_standard_renderer_through_helpers(self):
        crates = self.root / "crates"
        shared = crates / "sashiko-renderer"
        pbr = crates / "sashiko-renderer-pbr"
        core = crates / "sashiko-renderer-core"
        self.package.update(manifest_path=str(shared / "Cargo.toml"), dependencies=[
            {"name": "helper", "kind": None, "path": str(crates / "helper")}])
        edge = {"name": "alias", "kind": "build", "optional": True, "path": str(core)}
        self.metadata["packages"].append({
            "manifest_path": str(crates / "helper/Cargo.toml"), "dependencies": [edge]})
        self.assertFalse(list(violations(self.metadata)))
        for target in (pbr, crates / "sashiko-material"):
            edge["path"] = str(target)
            self.assertIn(f"sashiko-renderer -> helper -> {target.name}",
                          next(violations(self.metadata)))
        # Example targets also build the root's dev-dependencies.
        self.package["dependencies"][0]["kind"] = "dev"
        self.assertIn("sashiko-renderer -> helper -> sashiko-material",
                      next(violations(self.metadata)))
        edge["kind"] = "dev"
        self.assertFalse(list(violations(self.metadata)))
        self.package["manifest_path"] = str(core / "Cargo.toml")
        self.package["dependencies"][0]["kind"] = None
        edge.update(kind=None, path=str(shared))
        self.assertIn("sashiko-renderer-core -> helper -> sashiko-renderer",
                      next(violations(self.metadata)))

    def test_watercolor_is_independent_even_with_example_helpers(self):
        crates = self.root / "crates"
        wc = crates / "sashiko-renderer-watercolor"
        self.package["manifest_path"] = str(wc / "Cargo.toml")
        edge = {"name": "helper", "kind": "dev", "path": str(crates / "helper")}
        self.package["dependencies"].append(edge)
        inner = {"kind": None, "name": "palette", "path": str(crates / "sashiko-material")}
        self.metadata["packages"].append({
            "manifest_path": str(crates / "helper/Cargo.toml"),
            "dependencies": [inner],
        })
        self.assertIn("watercolor -> helper -> sashiko-material", next(violations(self.metadata)))
        inner["path"] = str(crates / "sashiko-renderer-pbr")
        self.assertIn("helper -> sashiko-renderer-pbr", next(violations(self.metadata)))
        inner["path"] = str(crates / "sashiko-renderer")
        self.assertFalse(list(violations(self.metadata)))
        edge.update(kind=None, path=str(crates / "sashiko-renderer-core"))
        self.assertIn("shared renderer", next(violations(self.metadata)))

    def test_standard_renderer_uses_the_shared_core_api(self):
        crates = self.root / "crates"
        self.package["manifest_path"] = str(crates / "sashiko-renderer-pbr/Cargo.toml")
        edge = {"name": "core", "kind": None, "path": str(crates / "sashiko-renderer-core")}
        self.package["dependencies"].append(edge)
        self.assertIn("shared renderer", next(violations(self.metadata)))
        edge["kind"] = "dev"
        self.assertFalse(list(violations(self.metadata)))

    def test_game_cannot_rename_backend_to_bypass_checks(self):
        self.package["manifest_path"] = str(self.root / "examples/app/Cargo.toml")
        self.package["dependencies"] = [{"name": "glam", "rename": "math"}]
        self.assertTrue(list(violations(self.metadata)))

    def test_libraries_and_apps_cannot_depend_on_games_or_apps(self):
        dep = {"name": "shared", "kind": None}
        self.package["dependencies"] = [dep]
        for owner in ("tools/crates/review", "tools/editor"):
            self.package["manifest_path"] = str(self.root / owner / "Cargo.toml")
            for path in ("crates/world", "tools/crates/common"):
                dep["path"] = str(self.root / path)
                self.assertFalse(list(violations(self.metadata)))
            for path in ("examples/game", "tools/ui", "verification/hosts/a"):
                dep["path"] = str(self.root / path)
                self.assertTrue(list(violations(self.metadata)))

    def test_production_features_must_not_enable_even_renamed_optional_tools(self):
        dep = {"name": "review", "rename": "ui", "path": str(self.root / "tools/review"),
               "kind": None, "optional": True}
        self.package.update(
            manifest_path=str(self.root / "examples/game/Cargo.toml"),
            dependencies=[dep],
            metadata={"sashiko": {"development-features": ["editor"]}},
            features={"editor": ["dep:ui"], "desktop": ["ui?/gl"], "default": ["desktop"]})
        self.assertFalse(list(violations(self.metadata)))
        for feature in ("ui/gl", "dep:ui", "editor"):
            self.package["features"]["desktop"] = [feature]
            self.assertTrue(list(violations(self.metadata)))
        self.package["features"]["desktop"] = []
        dep.update(optional=False)
        self.assertTrue(list(violations(self.metadata)))
