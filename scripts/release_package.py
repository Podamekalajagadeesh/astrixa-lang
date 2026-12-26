#!/usr/bin/env python3
"""Package ASTRIXA CLI release archives and produce their checksums."""

import argparse
import hashlib
import json
import os
import re
import stat
import sys
import tarfile
import zipfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SUPPORT_FILES = (
    ("README.md", "README.md"),
    ("LICENSE", "LICENSE"),
    ("docs/CLI_REFERENCE.md", "docs/CLI_REFERENCE.md"),
    ("docs/installation.md", "docs/installation.md"),
)
TARGETS = (
    ("macos", "aarch64", "tar.gz"),
    ("macos", "x86_64", "tar.gz"),
    ("linux", "x86_64", "tar.gz"),
    ("linux", "aarch64", "tar.gz"),
    ("windows", "x86_64", "zip"),
)
VERSION_PATTERN = re.compile(
    r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"
    r"(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?\Z"
)


def validate_version(version):
    if not VERSION_PATTERN.fullmatch(version):
        raise ValueError("version must be a semantic version without a leading 'v'")


def archive_name(version, platform, architecture):
    extension = next(
        (
            extension
            for target_platform, target_architecture, extension in TARGETS
            if (platform, architecture) == (target_platform, target_architecture)
        ),
        None,
    )
    if extension is None:
        raise ValueError(
            "unsupported release target: {}-{}".format(platform, architecture)
        )
    return "astrixa-{}-{}-{}.{}".format(version, platform, architecture, extension)


def package_archive(version, platform, architecture, binary, output_dir, root=ROOT):
    validate_version(version)
    binary = Path(binary)
    output_dir = Path(output_dir)
    expected_binary = "astrixa.exe" if platform == "windows" else "astrixa"
    if binary.name != expected_binary:
        raise ValueError(
            "expected binary name {!r} for {}".format(expected_binary, platform)
        )
    if not binary.is_file():
        raise FileNotFoundError("CLI binary not found: {}".format(binary))

    files = [(binary, expected_binary, 0o755)]
    for source_name, archive_path in SUPPORT_FILES:
        source = Path(root) / source_name
        if not source.is_file():
            raise FileNotFoundError(
                "required release file not found: {}".format(source)
            )
        files.append((source, archive_path, 0o644))

    output_dir.mkdir(parents=True, exist_ok=True)
    destination = output_dir / archive_name(version, platform, architecture)
    created = False
    completed = False
    try:
        descriptor = os.open(
            str(destination), os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600
        )
        created = True
        os.close(descriptor)
        if destination.suffix == ".zip":
            with zipfile.ZipFile(
                str(destination), mode="w", compression=zipfile.ZIP_DEFLATED
            ) as archive:
                for source, archive_path, mode in files:
                    info = zipfile.ZipInfo(
                        archive_path, date_time=(1980, 1, 1, 0, 0, 0)
                    )
                    info.compress_type = zipfile.ZIP_DEFLATED
                    info.external_attr = (stat.S_IFREG | mode) << 16
                    with source.open("rb") as stream:
                        archive.writestr(info, stream.read())
        else:
            with tarfile.open(str(destination), mode="w:gz") as archive:
                for source, archive_path, mode in files:
                    info = tarfile.TarInfo(archive_path)
                    info.size = source.stat().st_size
                    info.mode = mode
                    info.mtime = 0
                    info.uid = 0
                    info.gid = 0
                    info.uname = ""
                    info.gname = ""
                    with source.open("rb") as stream:
                        archive.addfile(info, stream)
        os.chmod(str(destination), 0o644)
        completed = True
    finally:
        if created and not completed:
            try:
                destination.unlink()
            except FileNotFoundError:
                pass
    return destination


def sha256_file(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def write_manifest(version, directory):
    validate_version(version)
    directory = Path(directory)
    if not directory.is_dir():
        raise FileNotFoundError("archive directory not found: {}".format(directory))

    expected = {
        archive_name(version, platform, architecture): (platform, architecture)
        for platform, architecture, _extension in TARGETS
    }
    found = {}
    for path in directory.iterdir():
        if path.name in ("SHA256SUMS", "release-manifest.json"):
            continue
        if not path.is_file() or path.name not in expected:
            raise ValueError("unexpected release artifact: {}".format(path.name))
        found[path.name] = path

    missing = sorted(set(expected) - set(found))
    if missing:
        raise ValueError("missing release archives: {}".format(", ".join(missing)))

    entries = []
    checksum_lines = []
    for filename in sorted(expected):
        platform, architecture = expected[filename]
        checksum = sha256_file(found[filename])
        entries.append(
            {
                "filename": filename,
                "platform": platform,
                "architecture": architecture,
                "sha256": checksum,
            }
        )
        checksum_lines.append("{}  {}\n".format(checksum, filename))

    manifest = {"version": version, "archives": entries}
    (directory / "SHA256SUMS").write_text("".join(checksum_lines), encoding="utf-8")
    (directory / "release-manifest.json").write_text(
        json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    return manifest


def build_parser():
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)

    package_parser = subparsers.add_parser(
        "package", help="create one platform archive"
    )
    package_parser.add_argument("--version", required=True)
    package_parser.add_argument("--platform", required=True)
    package_parser.add_argument("--architecture", required=True)
    package_parser.add_argument("--binary", required=True)
    package_parser.add_argument("--output-dir", required=True)
    package_parser.add_argument("--root", default=str(ROOT))

    manifest_parser = subparsers.add_parser(
        "manifest", help="validate all platform archives and write checksums"
    )
    manifest_parser.add_argument("--version", required=True)
    manifest_parser.add_argument("--directory", required=True)
    return parser


def main():
    args = build_parser().parse_args()
    try:
        if args.command == "package":
            path = package_archive(
                args.version,
                args.platform,
                args.architecture,
                args.binary,
                args.output_dir,
                args.root,
            )
            print("Created {}".format(path))
        else:
            manifest = write_manifest(args.version, args.directory)
            print(
                "Validated {} release archives for {}".format(
                    len(manifest["archives"]), manifest["version"]
                )
            )
    except (OSError, ValueError, tarfile.TarError, zipfile.BadZipFile) as error:
        print("release packaging error: {}".format(error), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
