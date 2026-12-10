#!/usr/bin/env python3
"""Static invariants pinned by past bug fixes, one test per fix.

    python3 .github/scripts/test_invariants.py

Each test names the fix it guards. These check committed files only: the
manifest, the generated entry, the emitter, the workflows, and the dev
shell. Behavior that needs a running shell lives in the parity scenarios.
"""

import json
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def read(relative):
    return (ROOT / relative).read_text(encoding="utf-8")


def load_toml(relative):
    with (ROOT / relative).open("rb") as handle:
        return tomllib.load(handle)


def load_json(relative):
    return json.loads(read(relative))


class SliderCentering(unittest.TestCase):
    def test_refresh_default_sits_at_the_slider_midpoint(self):
        # PR #3: the 600s default was pinned at the top of its 5..600 slider.
        settings = load_toml("noctalia.toml")["setting"]
        refresh = next(s for s in settings if s["key"] == "refresh_seconds")
        self.assertEqual(2 * refresh["default"], refresh["min"] + refresh["max"])


class TaskScripts(unittest.TestCase):
    def test_cleanup_deletes_instead_of_trashing(self):
        # PR #26: zsh aliased rm to trash, so cleanup must bypass the alias.
        scripts = {s["name"]: s for s in load_json("t3.json")["scripts"]}
        self.assertTrue(scripts["Cleanup"]["command"].startswith("command rm "))

    def test_worktree_setup_realizes_the_dev_shell(self):
        # PR #46: a fresh worktree must build the Nix shell before agents run.
        scripts = load_json("t3.json")["scripts"]
        setup = [s for s in scripts if s.get("runOnWorktreeCreate")]
        self.assertEqual(len(setup), 1)
        self.assertIn("nix develop", setup[0]["command"])


class LeftClick(unittest.TestCase):
    def test_no_manifest_action_shadows_the_entry_callback(self):
        # PR #37: a manifest left binding wins over onClick and ran bare ranki.
        manifest = read("noctalia.toml")
        self.assertNotIn("[widget.actions]", manifest)
        self.assertNotIn("exec ranki", manifest)

    def test_entry_click_opens_the_ranki_window(self):
        entry = read("banki/bar.luau")
        body = entry[entry.index("function onClick()"):]
        body = body[:body.index("\nend") + len("\nend")]
        self.assertIn('noctalia.commandExists("ranki")', body)
        self.assertIn('noctalia.runAsync({ "ranki", "gui" })', body)


class Thumbnail(unittest.TestCase):
    def test_emitted_thumbnail_matches_the_source_card(self):
        # PR #43: the store validator failed because emit never wrote the card.
        source = ROOT / "assets/banki-thumbnail.webp"
        emitted = ROOT / "banki/thumbnail.webp"
        self.assertTrue(source.is_file())
        self.assertEqual(emitted.read_bytes(), source.read_bytes())
        emit = read(".github/scripts/emit.py")
        self.assertIn('THUMBNAIL = "assets/banki-thumbnail.webp"', emit)
        self.assertIn('PLUGIN_THUMBNAIL = f"{PLUGIN_DIR}/thumbnail.webp"', emit)
        self.assertIn("copy_thumbnail()", emit)


class SamplingEntry(unittest.TestCase):
    def test_entry_owns_one_guarded_stats_run(self):
        # PR #30/#34: ranki stats runs once at a time, off the helper queue,
        # with a 60s timeout, and overlapping refreshes queue instead of dropping.
        entry = read("banki/bar.luau")
        self.assertEqual(entry.count('runAsync({ "ranki", "stats" }'), 1)
        self.assertIn(", 60000)", entry)
        self.assertIn("refreshQueued", entry)
        self.assertIn('if not noctalia.commandExists("ranki")', entry)

    def test_entry_timer_survives_a_failed_first_sample(self):
        # PR #23: the entry sets its own interval at load and on config change,
        # so a failed first read cannot strand the widget on the placeholder.
        entry = read("banki/bar.luau")
        self.assertIn("noctalia.setUpdateInterval", entry)
        self.assertIn("function update() sample() end", entry)
        self.assertIn("refreshInterval()", entry)

    def test_right_click_broadcasts_a_refresh(self):
        # PR #34: right click must resample every widget instance.
        entry = read("banki/bar.luau")
        self.assertIn('"all", "refresh"', entry)

    def test_helper_never_spawns_ranki(self):
        # PR #34: the Rust helper only parses samples. A process spawn here
        # puts ranki back on the serial dispatch queue.
        for path in sorted((ROOT / "src").glob("*.rs")):
            self.assertNotIn("Command::new", path.read_text(encoding="utf-8"), str(path))

    def test_emitter_fails_loudly_on_drift(self):
        # PR #34: every shim anchor must match exactly once or emit aborts.
        emit = read(".github/scripts/emit.py")
        body = emit[emit.index("def replace_once"):]
        body = body[:body.index("\n\ndef ") if "\n\ndef " in body else len(body)]
        self.assertIn("text.count(old) == 1", body)


class LegacySetting(unittest.TestCase):
    def test_include_new_setting_is_gone(self):
        # PR #35: a stored include_new=false hid new cards from the badge.
        self.assertNotIn("include_new", read("noctalia.toml"))


class ReleaseFlow(unittest.TestCase):
    def test_release_pushes_straight_to_main(self):
        # PR #10/#12/#32: release PRs could never pass the main ruleset, so
        # the bump lands on main directly and tags that commit.
        workflow = read(".github/workflows/release.yml")
        self.assertIn("HEAD:main", workflow)
        self.assertNotIn("gh pr create", workflow)
        self.assertNotIn("gh pr merge", workflow)

    def test_release_guards_run_before_the_bump(self):
        # PR #32/#41: a missing token or an existing release must stop the
        # run before the version moves, and pushes must honor dry_run.
        workflow = read(".github/workflows/release.yml")
        token_check = workflow.index("Check BANKI_TOKEN")
        release_check = workflow.index('gh release view "v$version"')
        version_out = workflow.index('echo "version=$version"')
        self.assertLess(token_check, workflow.index("Bump the version"))
        self.assertLess(release_check, version_out)
        self.assertGreaterEqual(workflow.count("if: ${{ !inputs.dry_run }}"), 2)


class DevShell(unittest.TestCase):
    def test_flake_provides_the_harness(self):
        # PR #45: parity needs noctalia-harness, provisioned by the flake.
        flake = read("flake.nix")
        self.assertIn('pname = "noctalia-harness"', flake)
        self.assertIn("harness = harnessFor system;", flake)
        self.assertIn("(harnessFor system)", flake)


class PluginBuild(unittest.TestCase):
    def test_helper_installs_atomically_and_checks_static(self):
        # PR #41: installs use mv -f so a running helper is never rewritten
        # in place. PR #33: one shared script rejects dynamic binaries.
        action = read(".github/actions/build-plugin/action.yml")
        self.assertIn("mv -f", action)
        self.assertIn("check-static.sh banki/banki-helper", action)


if __name__ == "__main__":
    unittest.main()
