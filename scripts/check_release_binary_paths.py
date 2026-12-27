#!/usr/bin/env python3
"""Fail if a release executable contains absolute GitHub-hosted runner paths."""

import argparse
import re
import sys
from pathlib import Path


RUNNER_PATH_PATTERNS = (
    (
        "Linux runner home (/home/runner)",
        re.compile(rb"/home/runner[/\\][^\x00\s\"'<>]*"),
    ),
    (
        "macOS runner home (/Users/runner)",
        re.compile(rb"/Users/runner[/\\][^\x00\s\"'<>]*"),
    ),
    (
        "Windows runner home (Users/runneradmin)",
        re.compile(
            rb"[A-Za-z]:[\\/]+Users[\\/]+runneradmin(?:[\\/][^\x00\s\"'<>]*)?",
            re.IGNORECASE,
        ),
    ),
    (
        "Windows Actions workspace (<drive>:\\a)",
        re.compile(rb"[A-Za-z]:[\\/]+a[\\/][^\x00\s\"'<>]+", re.IGNORECASE),
    ),
)


def find_runner_paths(binary_contents):
    findings = []
    for label, pattern in RUNNER_PATH_PATTERNS:
        paths = []
        for match in pattern.finditer(binary_contents):
            path = match.group(0).decode("utf-8", "replace")
            if path not in paths:
                paths.append(path)
        if paths:
            findings.append((label, paths))
    return findings


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True)
    parser.add_argument("--binary", required=True, type=Path)
    arguments = parser.parse_args(argv)

    try:
        binary_contents = arguments.binary.read_bytes()
    except OSError as error:
        print(
            "Could not read {} release binary {!s}: {}".format(
                arguments.target, arguments.binary, error
            ),
            file=sys.stderr,
        )
        return 2

    findings = find_runner_paths(binary_contents)
    if findings:
        print(
            "Release binary path check failed for {}:".format(arguments.target),
            file=sys.stderr,
        )
        for label, paths in findings:
            print(
                "  {}: {} distinct path string(s), example: {}".format(
                    label, len(paths), paths[0]
                ),
                file=sys.stderr,
            )
        return 1

    print(
        "Release binary path check passed for {}: {}".format(
            arguments.target, arguments.binary
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
