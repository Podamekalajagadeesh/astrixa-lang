import hashlib
import io
import json
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import unittest
import warnings
import zipfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
PACKAGER = ROOT / "scripts" / "release_package.py"
VERSION = "0.2.0-dev"
TARGETS = (
    ("macos", "aarch64", "tar.gz"),
    ("macos", "x86_64", "tar.gz"),
    ("linux", "x86_64", "tar.gz"),
    ("linux", "aarch64", "tar.gz"),
    ("windows", "x86_64", "zip"),
)
SUPPORT_FILES = (
    "README.md",
    "LICENSE",
    "docs/CLI_REFERENCE.md",
    "docs/installation.md",
)


class ReleasePackageTests(unittest.TestCase):
    def run_packager(self, *arguments):
        return subprocess.run(
            [sys.executable, str(PACKAGER)] + list(arguments),
            cwd=str(ROOT),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            universal_newlines=True,
        )

    def fixture_members(self, platform):
        executable = "astrixa.exe" if platform == "windows" else "astrixa"
        members = [(executable, b"test executable", 0o755)]
        members.extend(
            (name, b"test support file: " + name.encode("ascii"), 0o644)
            for name in SUPPORT_FILES
        )
        return members

    def write_fixture_archive(self, path, archive_format, members):
        if archive_format == "zip":
            with warnings.catch_warnings():
                warnings.simplefilter("ignore", UserWarning)
                with zipfile.ZipFile(
                    str(path), mode="w", compression=zipfile.ZIP_DEFLATED
                ) as archive:
                    for name, contents, mode in members:
                        info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
                        info.compress_type = zipfile.ZIP_DEFLATED
                        info.external_attr = (stat.S_IFREG | mode) << 16
                        archive.writestr(info, contents)
        else:
            with tarfile.open(str(path), mode="w:gz") as archive:
                for name, contents, mode in members:
                    info = tarfile.TarInfo(name)
                    info.size = len(contents)
                    info.mode = mode
                    archive.addfile(info, io.BytesIO(contents))

    def create_release_fixture_set(self, directory):
        directory.mkdir(parents=True, exist_ok=True)
        paths = {}
        for platform, architecture, archive_format in TARGETS:
            extension = "zip" if archive_format == "zip" else "tar.gz"
            filename = "astrixa-{}-{}-{}.{}".format(
                VERSION, platform, architecture, extension
            )
            path = directory / filename
            self.write_fixture_archive(
                path, archive_format, self.fixture_members(platform)
            )
            paths[(platform, architecture)] = path
        return paths

    def run_manifest(self, directory):
        return self.run_packager(
            "manifest", "--version", VERSION, "--directory", str(directory)
        )

    def assert_manifest_rejects(self, directory, message):
        result = self.run_manifest(directory)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(message, result.stderr)
        self.assertFalse((directory / "SHA256SUMS").exists())
        self.assertFalse((directory / "release-manifest.json").exists())
        return result.stderr

    def test_packages_every_release_target_with_required_files(self):
        with tempfile.TemporaryDirectory() as temporary:
            temporary = Path(temporary)
            output = temporary / "archives"
            expected_files = {
                "README.md",
                "LICENSE",
                "docs/CLI_REFERENCE.md",
                "docs/installation.md",
            }

            for platform, architecture, extension in TARGETS:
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

            manifest_result = self.run_manifest(output)
            self.assertEqual(manifest_result.returncode, 0, manifest_result.stderr)
            manifest = json.loads(
                (output / "release-manifest.json").read_text(encoding="utf-8")
            )
            self.assertEqual(len(manifest["archives"]), 5)

    def test_manifest_requires_all_five_archives_and_records_hashes(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary) / "archives"
            paths = self.create_release_fixture_set(directory)
            contents = {path.name: path.read_bytes() for path in paths.values()}

            result = self.run_manifest(directory)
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
            self.assertEqual(set(checksum_entries), set(contents))
            for filename, data in contents.items():
                self.assertEqual(
                    checksum_entries[filename], hashlib.sha256(data).hexdigest()
                )

            paths[("windows", "x86_64")].unlink()
            failed = self.run_manifest(directory)
            self.assertNotEqual(failed.returncode, 0)
            self.assertIn("missing release archives", failed.stderr)

    def test_manifest_rejects_missing_executable(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary) / "archives"
            paths = self.create_release_fixture_set(directory)
            members = [
                member
                for member in self.fixture_members("macos")
                if member[0] != "astrixa"
            ]
            self.write_fixture_archive(paths[("macos", "aarch64")], "tar.gz", members)
            error = self.assert_manifest_rejects(
                directory, "is missing required member(s)"
            )
            self.assertIn("astrixa", error)

    def test_manifest_rejects_missing_required_documentation(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary) / "archives"
            paths = self.create_release_fixture_set(directory)
            members = [
                member
                for member in self.fixture_members("macos")
                if member[0] != "docs/CLI_REFERENCE.md"
            ]
            self.write_fixture_archive(paths[("macos", "aarch64")], "tar.gz", members)
            error = self.assert_manifest_rejects(
                directory, "is missing required member(s)"
            )
            self.assertIn("docs/CLI_REFERENCE.md", error)

    def test_manifest_rejects_missing_required_support_file(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary) / "archives"
            paths = self.create_release_fixture_set(directory)
            members = [
                member
                for member in self.fixture_members("macos")
                if member[0] != "LICENSE"
            ]
            self.write_fixture_archive(paths[("macos", "aarch64")], "tar.gz", members)
            error = self.assert_manifest_rejects(
                directory, "is missing required member(s)"
            )
            self.assertIn("LICENSE", error)

    def test_manifest_rejects_non_executable_cli(self):
        with tempfile.TemporaryDirectory() as temporary:
            for index, (platform, architecture, archive_format) in enumerate(
                (("macos", "aarch64", "tar.gz"), ("windows", "x86_64", "zip"))
            ):
                with self.subTest(format=archive_format):
                    directory = Path(temporary) / "case-{}".format(index)
                    paths = self.create_release_fixture_set(directory)
                    executable = "astrixa.exe" if platform == "windows" else "astrixa"
                    members = [
                        (name, contents, 0o644 if name == executable else mode)
                        for name, contents, mode in self.fixture_members(platform)
                    ]
                    self.write_fixture_archive(
                        paths[(platform, architecture)], archive_format, members
                    )
                    self.assert_manifest_rejects(
                        directory, "is not marked executable"
                    )

    def test_manifest_rejects_duplicate_member_paths(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary) / "archives"
            paths = self.create_release_fixture_set(directory)
            members = self.fixture_members("windows")
            members.append(("./README.md", b"duplicate", 0o644))
            self.write_fixture_archive(paths[("windows", "x86_64")], "zip", members)
            self.assert_manifest_rejects(directory, "duplicate member path")

    def test_manifest_rejects_noncanonical_required_member_paths(self):
        cases = (
            ("macos", "aarch64", "tar.gz", "astrixa", "./astrixa"),
            ("macos", "x86_64", "tar.gz", "astrixa", "nested/astrixa"),
            ("macos", "aarch64", "tar.gz", "astrixa", "ASTRIXA"),
            ("windows", "x86_64", "zip", "astrixa.exe", "./astrixa.exe"),
            ("windows", "x86_64", "zip", "astrixa.exe", "nested/astrixa.exe"),
            ("windows", "x86_64", "zip", "astrixa.exe", "ASTRIXA.EXE"),
            ("macos", "aarch64", "tar.gz", "README.md", "./README.md"),
            (
                "windows",
                "x86_64",
                "zip",
                "docs/CLI_REFERENCE.md",
                "docs/cli_reference.md",
            ),
        )
        with tempfile.TemporaryDirectory() as temporary:
            for index, case in enumerate(cases):
                platform, architecture, archive_format, required, alias = case
                with self.subTest(path=alias):
                    directory = Path(temporary) / "case-{}".format(index)
                    paths = self.create_release_fixture_set(directory)
                    members = [
                        (alias if name == required else name, contents, mode)
                        for name, contents, mode in self.fixture_members(platform)
                    ]
                    self.write_fixture_archive(
                        paths[(platform, architecture)], archive_format, members
                    )
                    error = self.assert_manifest_rejects(
                        directory, "is missing required member(s)"
                    )
                    self.assertIn(required, error)

    def test_manifest_rejects_absolute_and_traversal_paths(self):
        cases = (
            ("macos", "aarch64", "tar.gz", "../escape"),
            ("macos", "x86_64", "tar.gz", "/absolute"),
            ("windows", "x86_64", "zip", "C:/absolute"),
            ("windows", "x86_64", "zip", r"..\escape"),
        )
        with tempfile.TemporaryDirectory() as temporary:
            for index, case in enumerate(cases):
                platform, architecture, archive_format, unsafe_path = case
                with self.subTest(path=unsafe_path):
                    case_directory = Path(temporary) / "case-{}".format(index)
                    paths = self.create_release_fixture_set(case_directory)
                    members = list(self.fixture_members(platform))
                    members.append((unsafe_path, b"unsafe", 0o644))
                    self.write_fixture_archive(
                        paths[(platform, architecture)], archive_format, members
                    )
                    self.assert_manifest_rejects(
                        case_directory, "unsafe member path"
                    )

    def test_manifest_rejects_corrupt_tar_and_zip_archives(self):
        with tempfile.TemporaryDirectory() as temporary:
            for target, corrupt_bytes, expected_format in (
                (("macos", "aarch64"), b"not a gzip archive", "tar.gz"),
                (("windows", "x86_64"), b"not a zip archive", "zip"),
            ):
                with self.subTest(format=expected_format):
                    directory = Path(temporary) / expected_format.replace(".", "-")
                    paths = self.create_release_fixture_set(directory)
                    paths[target].write_bytes(corrupt_bytes)
                    self.assert_manifest_rejects(
                        directory, "could not read {} archive".format(expected_format)
                    )

    def test_manifest_rejects_corrupt_member_data(self):
        with tempfile.TemporaryDirectory() as temporary:
            tar_directory = Path(temporary) / "tar"
            tar_paths = self.create_release_fixture_set(tar_directory)
            tar_path = tar_paths[("macos", "aarch64")]
            tar_contents = bytearray(tar_path.read_bytes())
            tar_contents[-8] ^= 0x01
            tar_path.write_bytes(tar_contents)
            with self.subTest(format="tar.gz"):
                self.assert_manifest_rejects(
                    tar_directory, "could not read tar.gz archive"
                )

            zip_directory = Path(temporary) / "zip"
            zip_paths = self.create_release_fixture_set(zip_directory)
            zip_path = zip_paths[("windows", "x86_64")]
            with zipfile.ZipFile(str(zip_path), mode="r") as archive:
                zip_contents = bytearray(zip_path.read_bytes())
                offset = archive.start_dir
                while zip_contents[offset : offset + 4] == b"PK\x01\x02":
                    filename_size, extra_size, comment_size = struct.unpack_from(
                        "<HHH", zip_contents, offset + 28
                    )
                    filename_start = offset + 46
                    filename_end = filename_start + filename_size
                    if zip_contents[filename_start:filename_end] == b"astrixa.exe":
                        zip_contents[offset + 16] ^= 0x01
                        break
                    offset += 46 + filename_size + extra_size + comment_size
                else:
                    self.fail("zip central directory omitted astrixa.exe")
            zip_path.write_bytes(zip_contents)
            with self.subTest(format="zip"):
                self.assert_manifest_rejects(
                    zip_directory, "could not read zip archive"
                )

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
