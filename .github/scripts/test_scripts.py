#!/usr/bin/env python3
"""Unit tests for the workflow scripts."""

import importlib.util
import io
import json
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True
SCRIPTS = Path(__file__).resolve().parent


def load(name):
    path = SCRIPTS / f"{name}.py"
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


check_catalog = load("check-catalog")
check_pr_screenshots = load("check_pr_screenshots")
bump_version = load("bump-version")
bump_noctalia_rs = load("bump-noctalia-rs")
emit = load("emit")


def toml_value(value):
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, str):
        return json.dumps(value)
    if isinstance(value, list):
        return "[" + ", ".join(toml_value(item) for item in value) + "]"
    return str(value)


def toml_table(fields):
    return "".join(
        f"{key} = {toml_value(value)}\n" for key, value in fields.items()
    )


def manifest_fields(plugin_id="demo/plugin", **overrides):
    fields = {
        "id": plugin_id,
        "name": "Demo",
        "version": "1.0.0",
        "plugin_api": 56,
        "author": "Author",
        "license": "MIT",
        "dependencies": [],
        "tags": [],
        "icon": "star",
        "description": "Demo plugin",
        "deprecated": False,
    }
    fields.update(overrides)
    return fields


def write_manifest(root, fields):
    path = root / "demo" / "plugin.toml"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(toml_table(fields), encoding="utf-8")


def write_catalog(root, entries):
    text = "".join(
        "[[plugin]]\n" + toml_table(entry) + "\n" for entry in entries
    )
    (root / "catalog.toml").write_text(text, encoding="utf-8")


def capture(function, *args):
    stdout = io.StringIO()
    stderr = io.StringIO()
    with redirect_stdout(stdout), redirect_stderr(stderr):
        code = function(*args)
    return code, stdout.getvalue(), stderr.getvalue()


def run_main(module, *args):
    return capture(module.main, ["script", *args])


class CheckCatalogTests(unittest.TestCase):
    def run_check(self, manifest, catalog):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_manifest(root, manifest)
            write_catalog(root, catalog)
            return capture(check_catalog.main, root)

    def test_matching_manifest_passes(self):
        fields = manifest_fields()
        code, stdout, stderr = self.run_check(fields, [fields])
        self.assertEqual(code, 0, stderr)
        self.assertIn("1 plugin manifest", stdout)

    def test_missing_optional_fields_use_defaults(self):
        fields = manifest_fields()
        defaults = ("dependencies", "tags", "deprecated", "license")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = {
                key: value
                for key, value in fields.items()
                if key not in defaults
            }
            write_manifest(root, manifest)
            write_catalog(root, [fields])
            code, _, stderr = capture(check_catalog.main, root)
        self.assertEqual(code, 0, stderr)

    def test_field_mismatch_fails(self):
        fields = manifest_fields()
        entry = dict(fields, version="2.0.0")
        code, _, stderr = self.run_check(fields, [entry])
        self.assertEqual(code, 1)
        self.assertIn("version is '2.0.0'", stderr)

    def test_missing_entry_and_orphan_entry_fail(self):
        fields = manifest_fields()
        orphan = manifest_fields("demo/orphan")
        code, _, stderr = self.run_check(fields, [orphan])
        self.assertEqual(code, 1)
        self.assertIn("0 entries for 'demo/plugin'", stderr)
        self.assertIn("demo/orphan", stderr)

    def test_duplicate_catalog_entries_fail(self):
        fields = manifest_fields()
        code, _, stderr = self.run_check(fields, [fields, fields])
        self.assertEqual(code, 1)
        self.assertIn("2 entries for 'demo/plugin'", stderr)


class CheckPrScreenshotsTests(unittest.TestCase):
    def test_media_forms_are_detected(self):
        cases = [
            "![before](https://example.com/before.png)",
            '<img src="https://example.com/after.webp">',
            "https://github.com/user-attachments/assets/1234",
            "See [demo](https://example.com/demo.mp4).",
            "<https://example.com/clip.gif>",
        ]
        for body in cases:
            self.assertTrue(check_pr_screenshots.has_media(body), body)

    def test_ignored_regions_and_plain_links_are_not_media(self):
        cases = [
            "",
            "[docs](https://example.com/notes.txt)",
            "```\n![before](https://example.com/before.png)\n```",
            "`![before](https://example.com/before.png)`",
            "<!-- ![before](https://example.com/before.png) -->",
        ]
        for body in cases:
            self.assertFalse(check_pr_screenshots.has_media(body), body)

    def test_code_paths(self):
        code = [
            "src/main.rs",
            ".github/scripts/check-catalog.py",
            ".github/workflows/ci.yml",
            "Makefile",
        ]
        data = ["README.md", "banki/banki-helper", "catalog.toml"]
        for name in code:
            self.assertTrue(check_pr_screenshots.is_code_path(name), name)
        for name in data:
            self.assertFalse(check_pr_screenshots.is_code_path(name), name)

    def test_main_reports_missing_media(self):
        with tempfile.TemporaryDirectory() as tmp:
            listing = Path(tmp) / "changed.txt"
            listing.write_text("src/main.rs\nREADME.md\n", encoding="utf-8")
            output = Path(tmp) / "output.txt"
            env = {"PR_BODY": "", "GITHUB_OUTPUT": str(output)}
            with mock.patch.dict(os.environ, env):
                code, stdout, _ = run_main(
                    check_pr_screenshots, str(listing)
                )
            self.assertEqual(code, 0)
            self.assertIn("Source files changed:", stdout)
            self.assertIn("missing=true", output.read_text(encoding="utf-8"))

    def test_main_skips_docs_and_accepts_media(self):
        with tempfile.TemporaryDirectory() as tmp:
            listing = Path(tmp) / "changed.txt"
            listing.write_text("README.md\n", encoding="utf-8")
            with mock.patch.dict(os.environ, {"PR_BODY": ""}):
                code, stdout, _ = run_main(
                    check_pr_screenshots, str(listing)
                )
            self.assertEqual(code, 0)
            self.assertIn("skipped", stdout)

            listing.write_text("src/main.rs\n", encoding="utf-8")
            output = Path(tmp) / "output.txt"
            env = {
                "PR_BODY": "![after](https://example.com/after.png)",
                "GITHUB_OUTPUT": str(output),
            }
            with mock.patch.dict(os.environ, env):
                code, _, _ = run_main(check_pr_screenshots, str(listing))
            self.assertEqual(code, 0)
            self.assertFalse(output.exists())


class BumpVersionTests(unittest.TestCase):
    def test_bump_and_format(self):
        self.assertEqual(bump_version.bumped(("1", "2", "3"), "patch"), (1, 2, 4))
        self.assertEqual(bump_version.bumped(("1", "2", "3"), "minor"), (1, 3, 0))
        self.assertEqual(bump_version.bumped(("1", "2", "3"), "major"), (2, 0, 0))
        self.assertEqual(bump_version.format_version((2, 0, 1)), "2.0.1")

    def test_main_bumps_both_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            cargo = Path(tmp) / "Cargo.toml"
            catalog = Path(tmp) / "catalog.toml"
            cargo.write_text(
                '# header\nversion = "1.2.3"\nname = "banki"\n',
                encoding="utf-8",
            )
            catalog.write_text('version = "1.2.3"\n', encoding="utf-8")
            with mock.patch.object(
                bump_version, "FILES", (cargo, catalog)
            ):
                code, stdout, _ = run_main(bump_version, "minor")
            self.assertEqual(code, 0)
            self.assertEqual(stdout, "1.3.0\n")
            self.assertIn('version = "1.3.0"', cargo.read_text())
            self.assertIn('# header', cargo.read_text())
            self.assertIn('version = "1.3.0"', catalog.read_text())

    def test_main_rejects_disagreement_and_unknown_bumps(self):
        with tempfile.TemporaryDirectory() as tmp:
            cargo = Path(tmp) / "Cargo.toml"
            catalog = Path(tmp) / "catalog.toml"
            cargo.write_text('version = "1.2.3"\n', encoding="utf-8")
            catalog.write_text('version = "1.2.4"\n', encoding="utf-8")
            with mock.patch.object(
                bump_version, "FILES", (cargo, catalog)
            ):
                with self.assertRaises(SystemExit) as caught:
                    run_main(bump_version, "patch")
            self.assertIn("versions differ", str(caught.exception))
            with self.assertRaises(SystemExit):
                run_main(bump_version, "nope")


class BumpNoctaliaRsTests(unittest.TestCase):
    def test_pin_requirement_updates_only_the_named_crate(self):
        text = (
            'noctalia-rs = "0.4"\n'
            'noctalia-rs-build = "0.4"\n'
            'serde_json = "1"\n'
        )
        updated = bump_noctalia_rs.pin_requirement(
            text, "noctalia-rs", "0.5"
        )
        self.assertIn('noctalia-rs = "0.5"\n', updated)
        self.assertIn('noctalia-rs-build = "0.4"\n', updated)
        with self.assertRaises(SystemExit):
            bump_noctalia_rs.pin_requirement(text, "missing", "0.5")

    def test_main_updates_manifest_and_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            manifest = Path(tmp) / "Cargo.toml"
            manifest.write_text(
                'noctalia-rs = "0.4"\nnoctalia-rs-build = "0.4"\n',
                encoding="utf-8",
            )
            fake_run = mock.Mock(return_value=None)
            with mock.patch.object(bump_noctalia_rs, "MANIFEST", manifest):
                with mock.patch.object(
                    bump_noctalia_rs, "subprocess"
                ) as subprocess:
                    subprocess.run = fake_run
                    code, stdout, _ = run_main(
                        bump_noctalia_rs, "v0.5.1"
                    )
            self.assertEqual(code, 0)
            self.assertIn("0.5.1", stdout)
            self.assertEqual(
                manifest.read_text(encoding="utf-8"),
                'noctalia-rs = "0.5"\nnoctalia-rs-build = "0.5"\n',
            )
            fake_run.assert_called_once_with(
                [
                    "cargo",
                    "update",
                    "-p",
                    "noctalia-rs",
                    "-p",
                    "noctalia-rs-build",
                    "--precise",
                    "0.5.1",
                ],
                check=True,
            )

    def test_main_rejects_invalid_versions(self):
        with self.assertRaises(SystemExit) as caught:
            run_main(bump_noctalia_rs, "bad")
        self.assertIn("invalid release version", str(caught.exception))


class EmitTests(unittest.TestCase):
    def test_nolint_headers_are_added_to_top_level_entries(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            entry = root / "banki" / "bar.luau"
            nested = root / "banki" / "lib" / "bridge.luau"
            nested.parent.mkdir(parents=True)
            entry.write_text("--!strict\nlocal x = 1\n", encoding="utf-8")
            nested.write_text("--!strict\n", encoding="utf-8")
            emit.add_nolint_headers(root)
            self.assertEqual(
                entry.read_text(encoding="utf-8"),
                "--!strict\n--!nolint FunctionUnused\nlocal x = 1\n",
            )
            self.assertEqual(
                nested.read_text(encoding="utf-8"), "--!strict\n"
            )


if __name__ == "__main__":
    unittest.main()
