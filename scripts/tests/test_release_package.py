import hashlib
import json
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
PACKAGER = ROOT / "scripts" / "release_package.py"
VERSION = "0.2.0-dev"


class ReleasePackageTests(unittest.TestCase):
    def run_packager(self, *arguments):
        return subprocess.run(
            [sys.executable, str(PACKAGER)] + list(arguments),
            cwd=str(ROOT),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            universal_newlines=True,
        )

    def test_packages_every_release_target_with_required_files(self):
        with tempfile.TemporaryDirectory() as temporary:
            temporary = Path(temporary)
            output = temporary / "archives"
            targets = (
                ("macos", "aarch64", "tar.gz"),
                ("macos", "x86_64", "tar.gz"),
                ("linux", "x86_64", "tar.gz"),
                ("linux", "aarch64", "tar.gz"),
                ("windows", "x86_64", "zip"),
            )
            expected_files = {
                "README.md",
                "LICENSE",
                "docs/CLI_REFERENCE.md",
                "docs/installation.md",
            }

            for platform, architecture, extension in targets:
                binary_name = "astrixa.exe" if platform == "windows" else "astrixa"
                binary = temporary / "{}-{}".format(platform, architecture)
                binary.mkdir()
                binary_path = binary / binary_name
                binary_contents = "{}-{}".format(platform, architecture).encode("ascii")
                binary_path.write_bytes(binary_contents)

                result = self.run_packager(
                    "package",
                    "--version",
                    VERSION,
                    "--platform",
                    platform,
                    "--architecture",
                    architecture,
                    "--binary",
                    str(binary_path),
                    "--output-dir",
                    str(output),
                )
                self.assertEqual(result.returncode, 0, result.stderr)

                archive_path = output / "astrixa-{}-{}-{}.{}".format(
                    VERSION, platform, architecture, extension
                )
                if extension == "zip":
                    with zipfile.ZipFile(str(archive_path)) as archive:
                        self.assertEqual(
                            set(archive.namelist()), expected_files | {binary_name}
                        )
                        self.assertEqual(archive.read(binary_name), binary_contents)
                else:
                    with tarfile.open(str(archive_path), "r:gz") as archive:
                        members = {member.name: member for member in archive.getmembers()}
                        self.assertEqual(set(members), expected_files | {binary_name})
                        self.assertEqual(members[binary_name].mode, 0o755)
                        self.assertEqual(
                            archive.extractfile(binary_name).read(), binary_contents
                        )

    def test_manifest_requires_all_five_archives_and_records_hashes(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            names = [
                "astrixa-{}-macos-aarch64.tar.gz".format(VERSION),
                "astrixa-{}-macos-x86_64.tar.gz".format(VERSION),
                "astrixa-{}-linux-x86_64.tar.gz".format(VERSION),
                "astrixa-{}-linux-aarch64.tar.gz".format(VERSION),
                "astrixa-{}-windows-x86_64.zip".format(VERSION),
            ]
            contents = {}
            for index, name in enumerate(names):
                contents[name] = "archive-{}".format(index).encode("ascii")
                (directory / name).write_bytes(contents[name])

            result = self.run_packager(
                "manifest", "--version", VERSION, "--directory", str(directory)
            )
            self.assertEqual(result.returncode, 0, result.stderr)

            manifest = json.loads(
                (directory / "release-manifest.json").read_text(encoding="utf-8")
            )
            self.assertEqual(manifest["version"], VERSION)
            self.assertEqual(len(manifest["archives"]), 5)
            for entry in manifest["archives"]:
                self.assertEqual(
                    entry["sha256"],
                    hashlib.sha256(contents[entry["filename"]]).hexdigest(),
                )
            checksums = (directory / "SHA256SUMS").read_text(encoding="utf-8")
            checksum_entries = {
                filename: checksum
                for checksum, filename in (
                    line.split("  ", 1) for line in checksums.splitlines()
                )
            }
            self.assertEqual(set(checksum_entries), set(names))
            for filename, data in contents.items():
                self.assertEqual(
                    checksum_entries[filename], hashlib.sha256(data).hexdigest()
                )

            (directory / names.pop()).unlink()
            failed = self.run_packager(
                "manifest", "--version", VERSION, "--directory", str(directory)
            )
            self.assertNotEqual(failed.returncode, 0)
            self.assertIn("missing release archives", failed.stderr)

    def test_package_rejects_unsupported_target_and_preserves_existing_archive(self):
        with tempfile.TemporaryDirectory() as temporary:
            temporary = Path(temporary)
            binary = temporary / "astrixa"
            binary.write_bytes(b"executable")
            output = temporary / "archives"
            output.mkdir()

            unsupported = self.run_packager(
                "package",
                "--version",
                VERSION,
                "--platform",
                "linux",
                "--architecture",
                "armv7",
                "--binary",
                str(binary),
                "--output-dir",
                str(output),
            )
            self.assertNotEqual(unsupported.returncode, 0)
            self.assertIn("unsupported release target", unsupported.stderr)

            existing = output / "astrixa-{}-linux-x86_64.tar.gz".format(VERSION)
            existing.write_bytes(b"user data")
            rejected = self.run_packager(
                "package",
                "--version",
                VERSION,
                "--platform",
                "linux",
                "--architecture",
                "x86_64",
                "--binary",
                str(binary),
                "--output-dir",
                str(output),
            )
            self.assertNotEqual(rejected.returncode, 0)
            self.assertEqual(existing.read_bytes(), b"user data")


if __name__ == "__main__":
    unittest.main()
