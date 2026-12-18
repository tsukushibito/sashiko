"""Packaging accepts only the independently reviewed stage set."""
import hashlib
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/sashiko-cli/python"))
import material_package


class MaterialPackage(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.dest = self.root / "stage"
        self.digest = hashlib.sha256(b"stage").hexdigest()
        self.name = f"materials/{'a' * 64}/virtual_shadow/caster.frag"
        self.module = self.root / "vulkan" / f"{self.name}.spv"
        self.module.parent.mkdir(parents=True)
        self.module.write_bytes(b"stage")
        self.review = self.root / "materials-vulkan.review"

    def pin(self, *names):
        rows = [f"vulkan {name} {self.digest}" for name in names]
        self.review.write_bytes(("\n".join(["SASHIKO_MATERIAL_SHADERS_1", *rows]) + "\n").encode())
        return hashlib.sha256(self.review.read_bytes()).hexdigest()

    def test_exact_inventory(self):
        self.module.with_name("stale.spv").write_bytes(b"obsolete")
        pin = self.pin(self.name)
        material_package.verify(self.root, "vulkan", pin, self.dest)
        self.assertEqual(material_package.verify(self.dest, "vulkan", pin), {self.name})
        self.assertEqual(list(self.dest.rglob("*.spv")), [self.dest / self.module.relative_to(self.root)])

    def test_wrong_pin_changed_bytes_or_invalid_name(self):
        pin = self.pin(self.name)
        with self.assertRaisesRegex(ValueError, "Unapproved inventory"):
            material_package.verify(self.root, "vulkan", "0" * 64)
        self.module.write_bytes(b"other")
        with self.assertRaisesRegex(ValueError, "digest mismatch"):
            material_package.verify(self.root, "vulkan", pin, self.dest)
        self.assertFalse((self.dest / self.review.name).exists())
        for names in [(self.name, self.name), ("materials/../outside.vert",)]:
            with self.assertRaisesRegex(ValueError, "Invalid material stage"):
                material_package.verify(self.root, "vulkan", self.pin(*names))
