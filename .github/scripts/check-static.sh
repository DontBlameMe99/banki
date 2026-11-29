#!/bin/sh
set -eu

helper="$1"

if readelf -l "$helper" | grep -q INTERP; then
  echo "$helper has a dynamic interpreter" >&2
  exit 1
fi

if readelf -d "$helper" | grep -q NEEDED; then
  echo "$helper has dynamic dependencies" >&2
  exit 1
fi
