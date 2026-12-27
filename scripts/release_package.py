#!/usr/bin/env python3
"""Package ASTRIXA CLI release archives and produce their checksums."""

import argparse
import gzip
import hashlib
import json
import os
import re
import stat
import sys
import tarfile
import zlib
import zipfile
from pathlib import Path, PurePosixPath, PureWindowsPath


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


def canonical_member_path(name, archive_path):
    windows_path = PureWindowsPath(name)
    if (
        "\x00" in name
        or "\\" in name
        or PurePosixPath(name).is_absolute()
        or windows_path.is_absolute()
        or windows_path.root
        or windows_path.drive
    ):
        raise ValueError(
            "archive {!r} contains unsafe member path {!r}".format(
                archive_path.name, name
            )
        )

    parts = name.split("/")
    if ".." in parts:
        raise ValueError(
            "archive {!r} contains unsafe member path {!r}".format(
                archive_path.name, name
            )
        )
    canonical = "/".join(part for part in parts if part not in ("", "."))
    if not canonical:
        raise ValueError(
            "archive {!r} contains an empty member path".format(archive_path.name)
        )
    return canonical.casefold()


def consume_member(stream, expected_size, archive_path, member_name):
    size = 0
    while True:
        chunk = stream.read(1024 * 1024)
        if not chunk:
            break
        size += len(chunk)
    if size != expected_size:
        raise ValueError(
            "archive {!r} has truncated member {!r}".format(
                archive_path.name, member_name
            )
        )


def validate_required_members(archive_path, platform, files):
    executable = "astrixa.exe" if platform == "windows" else "astrixa"
    required = (executable,) + tuple(name for _source, name in SUPPORT_FILES)
    missing = [
        name
        for name in required
        if name.casefold() not in files or files[name.casefold()][0] != name
    ]
    if missing:
        raise ValueError(
            "archive {!r} is missing required member(s): {}".format(
                archive_path.name, ", ".join(missing)
            )
        )
    if files[executable.casefold()][1] & 0o111 == 0:
        raise ValueError(
            "CLI executable {!r} in archive {!r} is not marked executable".format(
                executable, archive_path.name
            )
        )


def validate_tar_archive(archive_path, platform):
    files = {}
    seen = set()

    try:
        with gzip.open(str(archive_path), mode="rb") as stream:
            while stream.read(1024 * 1024):
                pass
        with tarfile.open(str(archive_path), mode="r:gz") as archive:
            for member in archive.getmembers():
                key = canonical_member_path(member.name, archive_path)
                if key in seen:
                    raise ValueError(
                        "archive {!r} contains duplicate member path {!r}".format(
                            archive_path.name, member.name
                        )
                    )
                seen.add(key)

                if member.isdir():
                    if member.size != 0:
                        raise ValueError(
                            "archive {!r} directory member {!r} contains data".format(
                                archive_path.name, member.name
                            )
                        )
                    continue
                if not member.isfile():
                    raise ValueError(
                        "archive {!r} contains unsupported non-file member {!r}".format(
                            archive_path.name, member.name
                        )
                    )

                stream = archive.extractfile(member)
                if stream is None:
                    raise ValueError(
                        "archive {!r} member {!r} cannot be read".format(
                            archive_path.name, member.name
                        )
                    )
                with stream:
                    consume_member(stream, member.size, archive_path, member.name)
                files[key] = (member.name, member.mode)
    except ValueError:
        raise
    except (OSError, EOFError, tarfile.TarError, zlib.error) as error:
        raise ValueError(
            "could not read tar.gz archive {!r}: {}".format(
                archive_path.name, error
            )
        ) from error

    validate_required_members(archive_path, platform, files)


def validate_zip_archive(archive_path, platform):
    files = {}
    seen = set()

    try:
        with zipfile.ZipFile(str(archive_path), mode="r") as archive:
            for member in archive.infolist():
                key = canonical_member_path(member.filename, archive_path)
                if key in seen:
                    raise ValueError(
                        "archive {!r} contains duplicate member path {!r}".format(
                            archive_path.name, member.filename
                        )
                    )
                seen.add(key)

                mode = member.external_attr >> 16
                file_type = stat.S_IFMT(mode)
                if member.is_dir():
                    if member.file_size != 0:
                        raise ValueError(
                            "archive {!r} directory member {!r} contains data".format(
                                archive_path.name, member.filename
                            )
                        )
                    if file_type not in (0, stat.S_IFDIR):
                        raise ValueError(
                            "archive {!r} contains unsupported member {!r}".format(
                                archive_path.name, member.filename
                            )
                        )
                    continue
                if file_type not in (0, stat.S_IFREG):
                    raise ValueError(
                        "archive {!r} contains unsupported non-file member {!r}".format(
                            archive_path.name, member.filename
                        )
                    )

                with archive.open(member, mode="r") as stream:
                    consume_member(
                        stream, member.file_size, archive_path, member.filename
                    )
                files[key] = (member.filename, mode)
    except ValueError:
        raise
    except (
        EOFError,
        NotImplementedError,
        OSError,
        RuntimeError,
        zipfile.BadZipFile,
        zipfile.LargeZipFile,
        zlib.error,
    ) as error:
        raise ValueError(
            "could not read zip archive {!r}: {}".format(archive_path.name, error)
        ) from error

    validate_required_members(archive_path, platform, files)


def validate_archive(archive_path, platform, archive_format):
    if archive_format == "tar.gz":
        validate_tar_archive(archive_path, platform)
    elif archive_format == "zip":
        validate_zip_archive(archive_path, platform)
    else:
        raise ValueError(
            "unsupported release archive format {!r}".format(archive_format)
        )


def write_manifest(version, directory):
    validate_version(version)
    directory = Path(directory)
    if not directory.is_dir():
        raise FileNotFoundError("archive directory not found: {}".format(directory))

    expected = {
        archive_name(version, platform, architecture): (
            platform,
            architecture,
            archive_format,
        )
        for platform, architecture, archive_format in TARGETS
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

    for filename, (platform, _architecture, archive_format) in expected.items():
        validate_archive(found[filename], platform, archive_format)

    entries = []
    checksum_lines = []
    for filename in sorted(expected):
        platform, architecture, _archive_format = expected[filename]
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
