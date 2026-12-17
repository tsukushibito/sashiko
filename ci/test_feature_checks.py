import unittest

from feature_checks import affected, diagnostic_configs


class FeatureCheckTests(unittest.TestCase):
    def test_consumers_include_optional_edges_cycles_and_multiple_providers(self):
        def package(name, features=(), dependencies=()):
            return {"name": name, "features": dict.fromkeys(features), "dependencies": [
                {"name": dep, "optional": True} for dep in dependencies
            ]}

        packages = [
            package("backend", ["vulkan"], ["support"]),
            package("runtime", ["vulkan"], ["app"]),
            package("app", dependencies=["runtime"]),
            package("shader", ["graph-diagnostics"]),
            package("viewer", dependencies=["app"]),
            package("support"),
        ]
        self.assertEqual(affected(packages, "vulkan,graph-diagnostics"),
                         ["app", "backend", "runtime", "shader", "viewer"])
        with self.assertRaises(ValueError):
            affected(packages, "vulkan,misspelled")

    def test_each_diagnostic_runs_in_isolation(self):
        self.assertEqual(diagnostic_configs("vulkan", None), [
            "vulkan,graph-diagnostics", "vulkan,development-validation",
            "vulkan,vulkan-diagnostics",
        ])
        self.assertEqual(diagnostic_configs("vulkan,d3d12", "vulkan-diagnostics d3d12-diagnostics"),
                         ["vulkan,d3d12,vulkan-diagnostics", "vulkan,d3d12,d3d12-diagnostics"])
