#!/usr/bin/env python3
"""Bump the plugin version in Cargo.toml and catalog.toml.

    python3 .github/scripts/bump-version.py <major|minor|patch>

Both files carry the same single `version = "X.Y.Z"` line, and the release
workflow reads the new version from stdout, so the version is the only thing
printed on success.

Exit codes:
    0  the bump was applied; stdout is the new version, for example `1.0.3`
    1  bad usage, unknown bump component, a missing version line, or the two
       files disagreeing (the reason goes to stderr)
"""

import re
import sys
from pathlib import Path

# Both files must carry the same version line, before and after a bump.
FILES = (Path("Cargo.toml"), Path("catalog.toml"))
BUMP_KINDS = ("major", "minor", "patch")

# The version line the bump rewrites; nothing else in either file is touched.
VERSION_LINE = re.compile(r'^(version\s*=\s*)"(\d+)\.(\d+)\.(\d+)"$', re.MULTILINE)


def read_version(path):
    """Return the `(major, minor, patch)` parts of `path`, or None if absent.

    The parts stay as written, so two files differing only in leading zeroes
    count as disagreeing.
    """
    match = VERSION_LINE.search(path.read_text())
    if match is None:
        return None
    return match.groups()[1:]


def bumped(version, kind):
    """Return `version` raised by one `major`, `minor`, or `patch` step."""
    major, minor, patch = (int(part) for part in version)
    if kind == "major":
        return major + 1, 0, 0
    if kind == "minor":
        return major, minor + 1, 0
    return major, minor, patch + 1


def format_version(version):
    """Render a version triple as `X.Y.Z`, the form both files and git tags use."""
    return ".".join(str(part) for part in version)


def write_version(path, version):
    """Rewrite the version line of `path` in place, preserving the rest of it."""
    replacement = rf'\g<1>"{format_version(version)}"'
    path.write_text(VERSION_LINE.sub(replacement, path.read_text(), count=1))


def main(argv):
    if len(argv) != 2:
        raise SystemExit(f"usage: {Path(argv[0]).name} <{'|'.join(BUMP_KINDS)}>")
    kind = argv[1]
    if kind not in BUMP_KINDS:
        raise SystemExit(f"unknown bump: {kind}")

    versions = {path: read_version(path) for path in FILES}
    if any(version is None for version in versions.values()):
        raise SystemExit("version line not found in Cargo.toml or catalog.toml")
    if len(set(versions.values())) != 1:
        raise SystemExit("Cargo.toml and catalog.toml versions differ")

    version = bumped(versions[FILES[0]], kind)
    for path in FILES:
        write_version(path, version)
    print(format_version(version))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
