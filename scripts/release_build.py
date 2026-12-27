#!/usr/bin/env python3
"""Build the release CLI with source paths remapped to stable relative prefixes."""

import argparse
import os
import shlex
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
TARGETS = (
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
)


def release_build_environment(environment, workspace_root=ROOT, cargo_home=None):
    environment = dict(environment)
    encoded_flags = environment.get("CARGO_ENCODED_RUSTFLAGS")
    if encoded_flags is not None:
        flags = [flag for flag in encoded_flags.split("\x1f") if flag]
    else:
        flags = shlex.split(environment.get("RUSTFLAGS", ""))

    workspace_root = Path(workspace_root).resolve()
    if cargo_home is None:
        cargo_home = environment.get("CARGO_HOME") or (Path.home() / ".cargo")
    cargo_home = Path(cargo_home)
    if not cargo_home.is_absolute():
        cargo_home = workspace_root / cargo_home
    cargo_home = cargo_home.resolve()

    flags.extend(
        (
            "--remap-path-prefix={}={}".format(workspace_root, "."),
            "--remap-path-prefix={}={}".format(cargo_home, ".cargo"),
        )
    )
    environment["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    return environment


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, choices=TARGETS)
    arguments = parser.parse_args(argv)

    environment = release_build_environment(os.environ)
    result = subprocess.run(
        [
            "cargo",
            "build",
            "--release",
            "--locked",
            "--manifest-path",
            "astrixa-cli/Cargo.toml",
            "--target",
            arguments.target,
        ],
        cwd=str(ROOT),
        env=environment,
    )
    return result.returncode


if __name__ == "__main__":
    raise SystemExit(main())
