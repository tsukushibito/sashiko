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

    def test_game_cannot_rename_backend_to_bypass_checks(self):
        self.package["manifest_path"] = str(self.root / "examples/app/Cargo.toml")
        self.package["dependencies"] = [{"name": "glam", "rename": "math"}]
        self.assertTrue(list(violations(self.metadata)))
