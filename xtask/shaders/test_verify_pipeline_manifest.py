from pathlib import Path
from tempfile import TemporaryDirectory
import hashlib
import json
import unittest

from sample_assets import OWNERS, REVIEWS, owners_for
from verify_pipeline_manifest import BAKE, COOK, MATERIAL_TABLES, STANDARD, verify_bake, verify_standard


class PipelineShaderManifestTest(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def write(self, path, data):
        path = self.root / path
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        return hashlib.sha256(data).hexdigest()

    def save(self, path, value):
        return self.write(path, json.dumps(value).encode())

    def test_review_follows_logical_name_across_source_and_asset_layouts(self):
        module = "output/sdr.frag"
        source = "post/output/sdr.frag.hlsl"
        table = (MATERIAL_TABLES / "eon_balance.lut").as_posix()
        owner = STANDARD.parent / "standard-shaders"
        catalog = {"modules": {module: {"source": source, "group": "output"}},
                   "groups": {"output": {"includes": [table]}}}
        pin = self.save(COOK / "standard-programs.json", catalog)
        lock = self.write(COOK / "dxil-toolchain.json", b"{}")
        self.save(OWNERS, {module: owner.as_posix()})
        data = b"native\x00\r\n"
        record = {ext: self.write(owner / backend / (module + "." + ext), data)
                  for ext, backend in (("spv", "vulkan"), ("dxil", "d3d12"))}
        fixture = STANDARD.parent / "tests/fixtures/reflection" / (module + ".reflection.txt")
        record["reflection.txt"] = self.write(fixture, b"layout\n")
        record["spirv-reflection.json"] = self.write(fixture.with_name("sdr.frag.spirv-reflection.json"), b"{}")
        inputs = {source: self.write(STANDARD / source, b"source\n"),
                  table: self.write(STANDARD / table, b"0x00000000\n")}
        self.save(REVIEWS / "standard-reviewed.json", {"toolchain_sha256": lock, "programs_sha256": pin,
                  "sources": inputs, "licenses": {}, "modules": {module: record}})
        ddgi = STANDARD / "ddgi/trace.spv"
        self.save(STANDARD.parent / "src/shader_assets/ddgi-reviewed.json", {"trace.spv": self.write(ddgi, data)})
        self.write(STANDARD / source, b"source\r\n")
        verify_standard(self.root)
        for path in [ddgi, fixture, STANDARD / source, STANDARD / table, owner / "vulkan/output/sdr.frag.spv",
                     COOK / "standard-programs.json", COOK / "dxil-toolchain.json"]:
            with self.subTest(path=path):
                original = (self.root / path).read_bytes()
                self.write(path, original + b"changed")
                with self.assertRaises(ValueError):
                    verify_standard(self.root)
                self.write(path, original)
        (self.root / fixture).unlink()
        with self.assertRaises(FileNotFoundError):
            verify_standard(self.root)
        (self.root / owner / "vulkan/output/sdr.frag.spv").unlink()
        verify_standard(self.root, sources_only=True)
        self.write(STANDARD / "post/output/test.wgsl", data)
        with self.assertRaisesRegex(ValueError, "unlisted"):
            verify_standard(self.root, sources_only=True)

    def test_checkout_cook_rejects_paths_outside_the_shader_directories(self):
        owner = (STANDARD.parent / "standard-shaders").as_posix()
        for name, target in (("../other.frag", owner), ("a.frag", "crates/sashiko-renderer-pbr/src"),
                             ("/absolute.vert", owner), ("nested\\..\\bad.frag", owner)):
            with self.subTest(name=name):
                self.save(OWNERS, {name: target})
                with self.assertRaisesRegex(ValueError, "invalid shader destination"):
                    owners_for(self.root)

    def test_embedded_bake_package_checks_both_backends_and_shared_sources(self):
        folder = BAKE / "transport"
        name = "bake.comp"
        record = {"source": name + ".hlsl", "source_utf8_lf": self.write(folder / (name + ".hlsl"), b"hlsl")}
        for ext, backend in (("spv", "vulkan"), ("dxil", "d3d12"),
                             ("reflection.txt", "reflection"), ("spirv-reflection.json", "reflection")):
            record[ext] = self.write(folder / "generated" / backend / (name + "." + ext), ext.encode())
        manifest = {"includes": {}, "artifacts": {name: record},
                    "toolchain_sha256": self.write(COOK / "dxil-toolchain.json", b"lock")}
        self.save(folder / "manifest.json", manifest)
        verify_bake(self.root, "transport")
        manifest["artifacts"]["another.comp"] = dict(record, source_utf8_lf="invalid")
        self.save(folder / "manifest.json", manifest)
        with self.assertRaisesRegex(ValueError, "disagree"):
            verify_bake(self.root, "transport")
