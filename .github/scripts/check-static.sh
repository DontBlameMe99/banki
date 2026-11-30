#!/bin/sh
# Fail unless a prebuilt helper is fully static.
#
# banki/banki-helper is committed and ships to systems that have no dynamic
# loader for it, so a musl build with an ELF interpreter or with shared library
# dependencies is a broken release, not a build preference.
#
# Usage: check-static.sh <helper-binary>
# Exit codes:
#   0  the helper is static
#   1  the helper needs an interpreter or a shared library
set -eu

# ELF program header that only a dynamically linked binary carries.
DYNAMIC_LOADER=INTERP
# Dynamic section tag that names a required shared library.
SHARED_LIBRARY=NEEDED

helper="$1"

# Report the finding about $helper and fail; readelf's own wording is not
# trusted, only the presence of the header or tag above.
fail() {
  echo "$helper $1" >&2
  exit 1
}

if readelf -l "$helper" | grep -q "$DYNAMIC_LOADER"; then
  fail "has a dynamic interpreter"
fi

if readelf -d "$helper" | grep -q "$SHARED_LIBRARY"; then
  fail "has dynamic dependencies"
fi

exit 0
