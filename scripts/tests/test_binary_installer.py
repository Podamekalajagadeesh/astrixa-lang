#!/usr/bin/env python3
import hashlib
import http.server
import os
import platform
import socketserver
import subprocess
import tarfile
import tempfile
import threading
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
INSTALLER = ROOT / "install.sh"
VERSION = "0.2.0-dev"


def host_archive_name():
    system = platform.system().lower()
    machine = platform.machine().lower()

    if system == "darwin":
        platform_name = "macos"
    elif system == "linux":
        platform_name = "linux"
    else:
        raise unittest.SkipTest("The shell installer supports macOS and Linux only.")

    if machine in ("arm64", "aarch64"):
        architecture = "aarch64"
    elif machine in ("x86_64", "amd64"):
        architecture = "x86_64"
    else:
        raise unittest.SkipTest(f"Unsupported test architecture: {machine}")

    return f"astrixa-{VERSION}-{platform_name}-{architecture}.tar.gz"


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, _format, *_args):
        pass


class BinaryInstallerTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="astrixa-installer-test-")
        self.root = Path(self.temp.name)
        self.release_dir = self.root / f"v{VERSION}"
        self.release_dir.mkdir()
        self.install_dir = self.root / "user-bin"
        self.archive_name = host_archive_name()
        self._create_fixture_archive()

        handler = lambda *args, **kwargs: QuietHandler(
            *args, directory=str(self.root), **kwargs
        )
        self.server = socketserver.ThreadingTCPServer(("127.0.0.1", 0), handler)
        self.server_thread = threading.Thread(target=self.server.serve_forever)
        self.server_thread.daemon = True
        self.server_thread.start()
        self.release_base_url = (
            f"http://127.0.0.1:{self.server.server_address[1]}/v{VERSION}"
        )

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()
        self.server_thread.join()
        self.temp.cleanup()

    def _create_fixture_archive(self):
        executable = self.root / "astrixa"
        executable.write_text(
            "#!/bin/sh\n"
            'if [ "${1:-}" = "--version" ]; then\n'
            f'  printf "astrixa {VERSION}\\\\n"\n'
            "  exit 0\n"
            "fi\n"
            "exit 0\n",
            encoding="utf-8",
        )
        executable.chmod(0o755)
        support = {
            "README.md": "test fixture\n",
            "LICENSE": "test fixture\n",
            "docs/CLI_REFERENCE.md": "test fixture\n",
            "docs/installation.md": "test fixture\n",
        }
        for name, contents in support.items():
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(contents, encoding="utf-8")

        archive_path = self.release_dir / self.archive_name
        with tarfile.open(archive_path, "w:gz") as archive:
            archive.add(executable, arcname="astrixa")
            for name in support:
                archive.add(self.root / name, arcname=name)
        self.original_archive = archive_path.read_bytes()
        self._write_checksum(self.original_archive)

    def _write_checksum(self, contents):
        digest = hashlib.sha256(contents).hexdigest()
        (self.release_dir / "SHA256SUMS").write_text(
            f"{digest}  {self.archive_name}\n", encoding="ascii"
        )

    def _create_existing_cli(self):
        self.install_dir.mkdir()
        installed = self.install_dir / "astrixa"
        installed.write_text(
            "#!/bin/sh\nprintf 'pre-existing astrixa\\n'\n", encoding="utf-8"
        )
        installed.chmod(0o755)
        return installed, installed.read_bytes()

    def _assert_existing_cli(self, installed, expected_bytes):
        self.assertEqual(installed.read_bytes(), expected_bytes)
        result = subprocess.run(
            [str(installed), "--version"],
            text=True,
            capture_output=True,
            check=True,
        )
        self.assertEqual(result.stdout.strip(), "pre-existing astrixa")

    def _run_installer(self, overwrite=None, path_prefix=None):
        environment = os.environ.copy()
        environment.update(
            {
                "ASTRIXA_VERSION": VERSION,
                "ASTRIXA_INSTALL_DIR": str(self.install_dir),
                "ASTRIXA_RELEASE_BASE_URL": self.release_base_url,
            }
        )
        if overwrite is None:
            environment.pop("ASTRIXA_OVERWRITE", None)
        else:
            environment["ASTRIXA_OVERWRITE"] = str(overwrite)
        if path_prefix:
            environment["PATH"] = f"{path_prefix}{os.pathsep}{environment['PATH']}"
        return subprocess.run(
            ["bash", str(INSTALLER)],
            cwd=self.root,
            env=environment,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=False,
        )

    def test_installs_fixture_archive_after_checksum_validation(self):
        result = self._run_installer()
        self.assertEqual(result.returncode, 0, result.stderr)
        installed = self.install_dir / "astrixa"
        self.assertTrue(installed.is_file())
        self.assertTrue(os.access(installed, os.X_OK))
        version = subprocess.run(
            [str(installed), "--version"], text=True, capture_output=True, check=True
        )
        self.assertEqual(version.stdout.strip(), f"astrixa {VERSION}")

    def test_refuses_to_overwrite_existing_executable_by_default(self):
        installed, original = self._create_existing_cli()

        result = self._run_installer()

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Refusing to overwrite", result.stderr)
        self._assert_existing_cli(installed, original)

    def test_explicit_reinstall_replaces_existing_executable(self):
        installed, _original = self._create_existing_cli()

        result = self._run_installer(overwrite=1)

        self.assertEqual(result.returncode, 0, result.stderr)
        version = subprocess.run(
            [str(installed), "--version"], text=True, capture_output=True, check=True
        )
        self.assertEqual(version.stdout.strip(), f"astrixa {VERSION}")

    def test_bad_checksum_preserves_existing_executable(self):
        installed, original = self._create_existing_cli()
        (self.release_dir / "SHA256SUMS").write_text(
            f"{'0' * 64}  {self.archive_name}\n", encoding="ascii"
        )

        result = self._run_installer(overwrite=1)

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("SHA-256 mismatch", result.stderr)
        self._assert_existing_cli(installed, original)

    def test_truncated_archive_with_matching_checksum_preserves_existing_executable(self):
        installed, original = self._create_existing_cli()
        corrupted_archive = self.original_archive[:32]
        (self.release_dir / self.archive_name).write_bytes(corrupted_archive)
        self._write_checksum(corrupted_archive)

        result = self._run_installer(overwrite=1)

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("corrupt or incomplete", result.stderr)
        self.assertNotIn("SHA-256 mismatch", result.stderr)
        self._assert_existing_cli(installed, original)

    def test_missing_archive_fails_without_replacing_installation(self):
        installed, original = self._create_existing_cli()
        (self.release_dir / self.archive_name).unlink()

        result = self._run_installer(overwrite=1)

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Could not download", result.stderr)
        self._assert_existing_cli(installed, original)

    def test_post_install_verification_failure_restores_previous_executable(self):
        executable = self.root / "astrixa"
        executable.write_text(
            "#!/bin/sh\n"
            'case "$0" in\n'
            "  */.astrixa.install.*) printf 'astrixa 0.2.0-dev\\n' ;;\n"
            "  */user-bin/astrixa) printf 'bad installed copy\\n' ;;\n"
            "  *) printf 'astrixa 0.2.0-dev\\n' ;;\n"
            "esac\n",
            encoding="utf-8",
        )
        executable.chmod(0o755)
        archive_path = self.release_dir / self.archive_name
        support = (
            "README.md",
            "LICENSE",
            "docs/CLI_REFERENCE.md",
            "docs/installation.md",
        )
        with tarfile.open(archive_path, "w:gz") as archive:
            archive.add(executable, arcname="astrixa")
            for name in support:
                archive.add(self.root / name, arcname=name)
        self._write_checksum(archive_path.read_bytes())
        installed, original = self._create_existing_cli()

        result = self._run_installer(overwrite=1)

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Installed executable reported", result.stderr)
        self._assert_existing_cli(installed, original)
        self.assertFalse(any(self.install_dir.glob(".astrixa.backup.*")))

    def test_warns_when_node_is_below_the_runtime_minimum(self):
        fake_bin = self.root / "fake-bin"
        fake_bin.mkdir()
        fake_node = fake_bin / "node"
        fake_node.write_text("#!/bin/sh\nprintf 'v14.21.3\\n'\n", encoding="utf-8")
        fake_node.chmod(0o755)

        result = self._run_installer(path_prefix=fake_bin)

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Node.js v14.21.3 detected", result.stdout)


if __name__ == "__main__":
    unittest.main()
