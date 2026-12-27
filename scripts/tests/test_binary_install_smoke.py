#!/usr/bin/env python3
import argparse
import hashlib
import http.server
import json
import os
import platform
import re
import shutil
import subprocess
import tempfile
import threading
from functools import partial
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
VERSION_PATTERN = re.compile(
    r"^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$"
)


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, _format, *_args):
        pass


def host_target():
    system = platform.system().lower()
    machine = platform.machine().lower()
    platform_name = {
        "darwin": "macos",
        "linux": "linux",
        "windows": "windows",
    }.get(system)
    if platform_name is None:
        raise RuntimeError(f"Unsupported smoke-test operating system: {system}")

    if machine in ("arm64", "aarch64"):
        architecture = "aarch64"
    elif machine in ("amd64", "x86_64"):
        architecture = "x86_64"
    else:
        raise RuntimeError(f"Unsupported smoke-test architecture: {machine}")
    return platform_name, architecture


def run(command, cwd, environment, expect_success=True):
    result = subprocess.run(
        command,
        cwd=cwd,
        env=environment,
        text=True,
        encoding="utf-8",
        errors="replace",
        capture_output=True,
    )
    print(f"$ {' '.join(map(str, command))}")
    print(f"exit: {result.returncode}")
    if result.stdout:
        print(result.stdout, end="")
    if result.stderr:
        print(result.stderr, end="")
    if expect_success and result.returncode != 0:
        raise RuntimeError(f"Command failed: {command[0]}")
    if not expect_success and result.returncode == 0:
        raise RuntimeError(f"Command unexpectedly succeeded: {command[0]}")
    return result


def install_command(platform_name, installer, overwrite):
    if platform_name == "windows":
        command = ["powershell.exe", "-NoProfile", "-File", str(installer)]
        if overwrite:
            command.append("-Overwrite")
        return command

    command = ["bash", str(installer)]
    return command


def run_installer(
    platform_name, installer, overwrite, cwd, environment, expect_success=True
):
    installer_environment = environment.copy()
    command = install_command(platform_name, installer, overwrite)
    if platform_name != "windows" and overwrite:
        installer_environment["ASTRIXA_OVERWRITE"] = "1"
    else:
        installer_environment.pop("ASTRIXA_OVERWRITE", None)
    return run(command, cwd, installer_environment, expect_success)


def archive_digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(
        description="Install and exercise a native ASTRIXA release archive."
    )
    parser.add_argument("--version", required=True)
    parser.add_argument("--platform", required=True)
    parser.add_argument("--architecture", required=True)
    parser.add_argument("--archive", required=True, type=Path)
    args = parser.parse_args()

    if not VERSION_PATTERN.fullmatch(args.version):
        raise SystemExit("version must be a semantic version without a leading v")
    actual_target = host_target()
    requested_target = (args.platform, args.architecture)
    if requested_target != actual_target:
        raise SystemExit(
            f"Refusing cross-platform smoke test: runner is {actual_target[0]}-{actual_target[1]}, "
            f"archive is {args.platform}-{args.architecture}."
        )
    if not shutil.which("node"):
        raise SystemExit("Node.js is required for the CLI run smoke test.")
    if not args.archive.is_file():
        raise SystemExit(f"Archive not found: {args.archive}")

    expected_name = (
        f"astrixa-{args.version}-{args.platform}-{args.architecture}."
        f"{'zip' if args.platform == 'windows' else 'tar.gz'}"
    )
    if args.archive.name != expected_name:
        raise SystemExit(f"Expected archive name {expected_name!r}.")

    with tempfile.TemporaryDirectory(prefix="astrixa-release-smoke-") as temp_name:
        temp = Path(temp_name).resolve()
        if temp.is_relative_to(ROOT):
            raise SystemExit("Smoke-test directory must be outside the source repository.")
        release_dir = temp / f"v{args.version}"
        release_dir.mkdir()
        archive = release_dir / expected_name
        shutil.copyfile(args.archive, archive)
        digest = archive_digest(archive)
        checksum_path = release_dir / "SHA256SUMS"
        checksum_path.write_text(f"{digest}  {expected_name}\n", encoding="ascii")
        manifest_path = release_dir / "release-manifest.json"
        manifest_path.write_text(
            json.dumps(
                {
                    "version": args.version,
                    "archives": [
                        {
                            "filename": expected_name,
                            "platform": args.platform,
                            "architecture": args.architecture,
                            "sha256": digest,
                        }
                    ],
                }
            ),
            encoding="utf-8",
        )

        handler = partial(QuietHandler, directory=str(temp))
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        server_thread = threading.Thread(target=server.serve_forever, daemon=True)
        server_thread.start()
        try:
            install_dir = temp / "user-prefix" / "bin"
            environment = os.environ.copy()
            environment.update(
                {
                    "ASTRIXA_VERSION": args.version,
                    "ASTRIXA_INSTALL_DIR": str(install_dir),
                    "ASTRIXA_RELEASE_BASE_URL": (
                        f"http://127.0.0.1:{server.server_address[1]}/v{args.version}"
                    ),
                }
            )
            environment.pop("ASTRIXA_OVERWRITE", None)
            installer = ROOT / (
                "install.ps1" if args.platform == "windows" else "install.sh"
            )
            run_installer(args.platform, installer, False, temp, environment)

            executable = install_dir / (
                "astrixa.exe" if args.platform == "windows" else "astrixa"
            )
            if not executable.is_file():
                raise RuntimeError("Installer did not create the CLI executable.")
            installed_hash = archive_digest(executable)

            run_installer(
                args.platform, installer, False, temp, environment, expect_success=False
            )
            if archive_digest(executable) != installed_hash:
                raise RuntimeError("Overwrite refusal changed the installed executable.")
            run_installer(args.platform, installer, True, temp, environment)
            installed_hash = archive_digest(executable)

            checksum_path.write_text(
                f"{'0' * 64}  {expected_name}\n", encoding="ascii"
            )
            run_installer(
                args.platform, installer, True, temp, environment, expect_success=False
            )
            if archive_digest(executable) != installed_hash:
                raise RuntimeError("Checksum failure changed the installed executable.")

            checksum_path.write_text(f"{digest}  {expected_name}\n", encoding="ascii")
            archive.write_bytes(archive.read_bytes()[:32])
            run_installer(
                args.platform, installer, True, temp, environment, expect_success=False
            )
            if archive_digest(executable) != installed_hash:
                raise RuntimeError("Incomplete archive changed the installed executable.")
            archive.write_bytes(args.archive.read_bytes())

            version_result = run(
                [str(executable), "--version"], temp, environment
            )
            if version_result.stdout.strip() != f"astrixa {args.version}":
                raise RuntimeError("Installed CLI reported an unexpected version.")

            project_parent = temp / "projects"
            project_parent.mkdir()
            run([str(executable), "new", "hello"], project_parent, environment)
            project = project_parent / "hello"
            source = project / "src" / "main.ax"
            source.write_text(
                'fn main {\n'
                '    let first = "Hello, "\n'
                '    let second = "ASTRIXA"\n'
                '    let message = first + second\n'
                '    println(message)\n'
                '}\n',
                encoding="utf-8",
            )

            run([str(executable), "build"], project, environment)
            output = run([str(executable), "run"], project, environment)
            if (
                "Hello, ASTRIXA" not in output.stdout
                or "Program returned: 0" not in output.stdout
            ):
                raise RuntimeError("Program output did not match the expected smoke-test result.")
            run([str(executable), "clean"], project, environment)
            if (project / "build").exists():
                raise RuntimeError("astrixa clean did not remove the generated build directory.")
            output = run([str(executable), "run"], project, environment)
            if (
                "Hello, ASTRIXA" not in output.stdout
                or "Program returned: 0" not in output.stdout
            ):
                raise RuntimeError("Program did not run correctly after cleaning build output.")
        finally:
            server.shutdown()
            server.server_close()
            server_thread.join()


if __name__ == "__main__":
    main()
