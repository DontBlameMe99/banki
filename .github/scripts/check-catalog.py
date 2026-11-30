#!/usr/bin/env python3
"""Fail when `catalog.toml` disagrees with a plugin manifest.

CI runs this from the repository root and from the release workflow:

    python3 .github/scripts/check-catalog.py [root]

Every directory in `root` that holds a `plugin.toml` must be described by
exactly one `catalog.toml` entry, and that entry must agree with the manifest on
`FIELDS` (absent optional keys fall back to `DEFAULTS`). Catalog entries without
a manifest are errors too, so deleting a plugin cannot leave a stale entry.

Exit codes:
    0  catalog.toml matches every manifest; prints a one-line summary
    1  any disagreement, missing catalog, or orphan catalog entry; one
       `error: ...` line per problem on stderr
"""

import sys
import tomllib
from pathlib import Path

CATALOG = "catalog.toml"
MANIFEST_GLOB = "*/plugin.toml"

# Keys the catalog must repeat from each plugin manifest.
FIELDS = (
    "id",
    "name",
    "version",
    "plugin_api",
    "author",
    "license",
    "dependencies",
    "tags",
    "icon",
    "description",
    "deprecated",
)

# Value a field takes when the manifest omits it. A field that is in neither the
# manifest nor DEFAULTS is an error, which is what MISSING marks.
DEFAULTS = {
    "deprecated": False,
    "dependencies": [],
    "license": "MIT",
    "tags": [],
}

MISSING = object()
# Marks a manifest the catalog has no single entry for, which is distinct
# from a plugin whose id is absent. The caller must not treat an absent id
# as an uncatalogued entry, or it reports the same plugin twice.
NOT_CATALOGUED = object()


def load(path):
    """Parse a TOML file. AGENTS.md: never parse YAML with Python."""
    with path.open("rb") as handle:
        return tomllib.load(handle)


def index_catalog(entries):
    """Group catalog entries by plugin id, so duplicate ids stay visible."""
    indexed = {}
    for entry in entries:
        indexed.setdefault(entry.get("id"), []).append(entry)
    return indexed


def field_error(manifest, manifest_path, entry, field):
    """Return how `field` disagrees between manifest and catalog entry, or None."""
    if field not in entry:
        return f"catalog.toml entry {manifest.get('id')}: missing {field!r}"
    expected = manifest.get(field, DEFAULTS.get(field, MISSING))
    if expected is MISSING:
        return f"{manifest_path}: missing {field!r}"
    if entry[field] != expected:
        return (
            f"{manifest.get('id')}: {field} is {entry[field]!r} in catalog.toml "
            f"but {expected!r} in {manifest_path}"
        )
    return None


def manifest_errors(indexed, manifest_path):
    """Return `(errors, catalogued_id)` for one manifest.

    `catalogued_id` is `NOT_CATALOGUED` when the catalog has no single entry
    for the plugin, which is itself an error: the caller uses it to spot orphan
    catalog entries.
    """
    manifest = load(manifest_path)
    plugin_id = manifest.get("id")
    matches = indexed.get(plugin_id, [])
    if len(matches) != 1:
        return (
            [f"catalog.toml has {len(matches)} entries for {plugin_id!r}"],
            NOT_CATALOGUED,
        )

    entry = matches[0]
    errors = []
    for field in FIELDS:
        error = field_error(manifest, manifest_path, entry, field)
        if error:
            errors.append(error)
    return errors, plugin_id


def fail(errors):
    """Print one stderr line per error and return the failure exit code."""
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    return 1


def main(root):
    catalog_path = root / CATALOG
    if not catalog_path.is_file():
        return fail([f"{catalog_path} is missing"])

    indexed = index_catalog(load(catalog_path).get("plugin", []))
    manifests = sorted(root.glob(MANIFEST_GLOB))

    errors = []
    catalogued = set()
    for manifest_path in manifests:
        manifest_problems, plugin_id = manifest_errors(indexed, manifest_path)
        errors.extend(manifest_problems)
        if plugin_id is not NOT_CATALOGUED:
            catalogued.add(plugin_id)

    for plugin_id in indexed:
        if plugin_id not in catalogued:
            errors.append(f"catalog.toml entry {plugin_id!r} has no plugin manifest")

    if errors:
        return fail(errors)

    print(f"Catalog matches {len(manifests)} plugin manifest(s).")
    return 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1] if len(sys.argv) > 1 else ".")))
