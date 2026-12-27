import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

from check_release_binary_paths import find_runner_paths
from release_build import release_build_environment


CHECKER = ROOT / "scripts" / "check_release_binary_paths.py"


class ReleaseBinaryPathTests(unittest.TestCase):
    def test_detects_hosted_runner_paths_for_all_platform_families(self):
        samples = (
            (
                b"/home/runner/.cargo/registry/src/dependency.rs",
                "Linux runner home (/home/runner)",
            ),
            (
                b"/Users/runner/.cargo/registry/src/dependency.rs",
                "macOS runner home (/Users/runner)",
            ),
            (
                b"C:\\Users\\runneradmin\\.cargo\\registry\\src\\dependency.rs",
                "Windows runner home (Users/runneradmin)",
            ),
            (
                b"D:\\a\\astrixa-lang\\astrixa-lang\\compiler\\src\\lib.rs",
                "Windows Actions workspace (<drive>:\\a)",
            ),
        )
        for sample, expected_label in samples:
            with self.subTest(sample=sample):
                findings = find_runner_paths(sample)
                self.assertIn(expected_label, [label for label, _paths in findings])

    def test_ignores_relative_and_non_runner_paths(self):
        contents = (
            b".cargo/registry/src/dependency.rs "
            b"/Users/alice/.cargo/registry/src/dependency.rs "
            b"/home/developer/.cargo/registry/src/dependency.rs "
            b"C:\\Users\\alice\\.cargo\\registry\\src\\dependency.rs "
            b"/tmp/release-example.ax"
        )
        self.assertEqual(find_runner_paths(contents), [])

    def test_checker_reports_target_and_matching_path(self):
        with tempfile.TemporaryDirectory() as temporary:
            binary = Path(temporary) / "astrixa.exe"
            binary.write_bytes(
                b"C:\\Users\\runneradmin\\.cargo\\registry\\src\\dependency.rs"
            )
            result = subprocess.run(
                [
                    sys.executable,
                    str(CHECKER),
                    "--target",
                    "x86_64-pc-windows-msvc",
                    "--binary",
                    str(binary),
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                universal_newlines=True,
            )

        self.assertEqual(result.returncode, 1)
        self.assertIn("x86_64-pc-windows-msvc", result.stderr)
        self.assertIn("C:\\Users\\runneradmin\\.cargo", result.stderr)

    def test_build_environment_encodes_dynamic_remaps_and_existing_flags(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "workspace with spaces"
            cargo_home = Path(temporary) / "cargo home"
            root.mkdir()
            cargo_home.mkdir()
            environment = release_build_environment(
                {"CARGO_ENCODED_RUSTFLAGS": "-C\x1fopt-level=2"},
                workspace_root=root,
                cargo_home=cargo_home,
            )

        flags = environment["CARGO_ENCODED_RUSTFLAGS"].split("\x1f")
        self.assertEqual(flags[:2], ["-C", "opt-level=2"])
        self.assertEqual(
            flags[2:],
            [
                "--remap-path-prefix={}={}".format(root.resolve(), "."),
                "--remap-path-prefix={}={}".format(cargo_home.resolve(), ".cargo"),
            ],
        )


if __name__ == "__main__":
    unittest.main()
