#!/usr/bin/env python3
"""Pin the noctalia-rs crates to a released version.

    python3 .github/scripts/bump-noctalia-rs.py <version>

`Cargo.toml` keeps a compatible-version requirement (`0.4`) for each crate in
PACKAGES, so the requirement is widened to the new major.minor while
`Cargo.lock` is pinned to the exact release with `cargo update --precise`.

Exit codes:
    0  Cargo.toml and Cargo.lock now pin the requested release; prints one
       summary line naming the pinned version and the requirement
    1  bad usage, a version that is not `X.Y.Z`, a crate missing from
       Cargo.toml, or a failed `cargo update` (the reason goes to stderr;
       a failed update exits 1 with a traceback from `check=True`)
"""

import re
import subprocess
import sys
from pathlib import Path

# Crates that move together with a noctalia-rs release.
PACKAGES = ("noctalia-rs", "noctalia-rs-build")

MANIFEST = Path("Cargo.toml")

# A release version as the bump workflow passes it, e.g. 0.4.1 or v0.4.1.
RELEASE_VERSION = re.compile(r"\d+\.\d+\.\d+")


def die(message):
    """Exit with `message` on stderr and status 1."""
    raise SystemExit(message)


def pin_requirement(text, package, requirement):
    """Set `package`'s requirement in manifest `text` to `requirement`."""
    pattern = re.compile(
        rf'^({re.escape(package)}\s*=\s*)"[^"]+"$', re.MULTILINE
    )
    if not pattern.search(text):
        die(f"missing dependency: {package}")
    return pattern.sub(rf'\1"{requirement}"', text, count=1)

def main(argv):
    if len(argv) != 2:
        die(f"usage: {Path(argv[0]).name} <version>")

    version = argv[1].strip().removeprefix("v")
    if not RELEASE_VERSION.fullmatch(version):
        die(f"invalid release version: {version}")

    requirement = ".".join(version.split(".")[:2])
    text = MANIFEST.read_text()
    for package in PACKAGES:
        text = pin_requirement(text, package, requirement)
    MANIFEST.write_text(text)

    args = ["cargo", "update"]
    for package in PACKAGES:
        args += ["-p", package]
    args += ["--precise", version]
    subprocess.run(args, check=True)
    print(f"noctalia-rs {version} pinned in Cargo.lock ({requirement} range)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
