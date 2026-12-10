#!/usr/bin/env python3
"""Static invariants no other gate catches.

    python3 .github/scripts/test_invariants.py

Everything else is covered by the generated-plugin diff in CI, code
review of the emit literals, or the real-host parity scenarios. Behavior
that needs a running shell lives in the parity scenarios.
"""

import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class Manifest(unittest.TestCase):
    def test_widget_has_no_actions_table(self):
        # PR #37: a manifest left-click action wins over the entry onClick
        # callback and ran bare ranki instead of opening the gui.
        with (ROOT / "noctalia.toml").open("rb") as handle:
            manifest = tomllib.load(handle)
        for widget in manifest["widget"]:
            self.assertNotIn("actions", widget)


class SamplingEntry(unittest.TestCase):
    def test_helper_never_spawns_ranki(self):
        # PR #34: the Rust helper only parses samples. A process spawn here
        # puts ranki back on the serial dispatch queue.
        for path in sorted((ROOT / "src").rglob("*.rs")):
            self.assertNotIn("Command::new", path.read_text(encoding="utf-8"), str(path))


if __name__ == "__main__":
    unittest.main()
