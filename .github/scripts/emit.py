#!/usr/bin/env python3
"""Regenerate `banki/` and apply the compatibility shims the emitter cannot express.

    python3 .github/scripts/emit.py [helper-binary]

`emit.py` runs the helper (default `target/release/banki-helper`) as
`<helper> emit banki banki-helper` from the repository root, which rewrites the
generated, committed plugin in place. Three shims then edit the generated Luau:

  1. `add_nolint_headers` puts `--!nolint FunctionUnused` into every top-level
     `banki/*.luau`. The widget callbacks are called by noctalia, not by Luau
     code the analyzer can see, so it would otherwise flag them all.
  2. `patch_entry` rewrites the widget entry `banki/bar.luau`: it gives the
     entry the ranki sampling timer (so a failed first helper response cannot
     strand it), queues overlapping refreshes instead of dropping them, reads
     the shell settings it depends on, opens ranki on a left click, and turns a
     right click into a plugin refresh.
  3. `patch_bridge` rewrites `banki/lib/bridge.luau`: retired color roles and
     setting paths, plus a cache key built from data the official validator
     rejects, are dropped so `validate-plugins` and `luau-lsp` pass.

The store also requires `banki/thumbnail.webp`, its plugin card image. It is
copied from `assets/banki-thumbnail.webp` so the README and the card share one
source image.

Each rewrite asserts that the text it expects is present exactly once, so a
changed emitter fails loudly here instead of silently shipping an unpatched
plugin. The Luau literals below are the shim's payload: keep them byte for byte.

Exit codes:
    0  `banki/` was regenerated and patched
    1  the helper failed, or the generated Luau no longer contains what a shim
       expects (reason on stderr, prefixed with `emit.py:`)
"""

import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# The generated plugin directory, committed to the repository.
PLUGIN_DIR = "banki"
PLUGIN_MANIFEST = f"{PLUGIN_DIR}/plugin.toml"
# Every top-level entry gets the nolint header; only the widget entry and the
# bridge get the larger rewrites below.
ENTRY_LUAU_GLOB = f"{PLUGIN_DIR}/*.luau"
ENTRY_LUAU = f"{PLUGIN_DIR}/bar.luau"
BRIDGE_LUAU = f"{PLUGIN_DIR}/lib/bridge.luau"

# How the helper is asked to regenerate the plugin, and the binary name it
# installs inside PLUGIN_DIR.
DEFAULT_HELPER = "target/release/banki-helper"
HELPER_EMIT_ARGS = ("emit", PLUGIN_DIR, "banki-helper")

# The store reads its plugin card from the plugin directory, so the README image
# is copied there as the generated thumbnail.
THUMBNAIL_SOURCE = "assets/banki-thumbnail.webp"
PLUGIN_THUMBNAIL = f"{PLUGIN_DIR}/thumbnail.webp"

NOLINT_HEADER = "--!nolint FunctionUnused"

# The sampling timer, shell-setting watcher, and interval reader the entry owns.
SAMPLE_TIMER_LUAU = """\
local sampling = false
local refreshQueued = false
local function sample(force)
  if sampling then
    refreshQueued = refreshQueued or force
    return
  end
  sampling = true
  local function done(fields)
    sampling = false
    fields.event = "sample"
    bridge.call("ipc", fields)
    if refreshQueued then
      refreshQueued = false
      sample(true)
    end
  end
  if not noctalia.commandExists("ranki") then
    done({ error = "ranki is not installed or not on PATH" })
    return
  end
  local started = noctalia.runAsync({ "ranki", "stats" }, function(result)
    done({
      stdout = result.stdout,
      stderr = result.stderr,
      exit_code = result.exitCode,
      timed_out = result.timedOut,
      stdout_truncated = result.stdoutTruncated,
    })
  end, 60000)
  if not started then
    done({ error = "could not run ranki stats" })
  end
end
local function watchShellSettings()
  for _, path in ipairs({
    "shell.time_format",
    "shell.date_format",
    "shell.offline_mode",
    "shell.corner_radius_scale",
    "shell.show_close_buttons",
    "bar",
    "bar.order",
    "widget",
    "desktop_widgets",
    "theme.source",
    "theme.builtin",
    "theme.community_palette",
    "theme.custom_palette",
    "theme.wallpaper_scheme",
    "theme.pure_black_dark",
  }) do
    noctalia.getSetting(path)
  end
end
watchShellSettings()
local function refreshInterval()
  local seconds = tonumber(noctalia.getConfig("refresh_seconds")) or 600
  noctalia.setUpdateInterval(math.max(seconds, 5) * 1000)
end
refreshInterval()"""

# What the entry renders before the first helper response arrives.
WAITING_RENDER_LUAU = """\
local waiting = barWidget.isVertical() and ui.column or ui.row
barWidget.setVisible(true)
barWidget.render(waiting({ gap = 6, align = "center", justify = "center" }, {
  ui.image({ path = "assets/indicator.svg", width = 16, height = 16, fit = "contain" }),
  ui.label({ text = "..." }),
}))
barWidget.setTooltip(noctalia.tr("tooltip.waiting"))"""

# The generated one-liners the entry shim replaces, and their replacements.
RENDER_ON_LOAD = 'bridge.call("render", { source = "load" })'
UPDATE_CALLBACK = 'function update() bridge.call("render", { source = "update" }) end'
ON_QUERY_CALLBACK = "function onQuery(text) bridge.query(text) end\n"
IPC_CALLBACK = (
    'function onIpc(event, payload) bridge.call("ipc", { event = event, payload = payload }) end'
)
IPC_ROUTER_LUAU = """\
function onIpc(event, payload)
  if event == "refresh" then
    sample(true)
  else
    bridge.call("ipc", { event = event, payload = payload })
  end
end"""
CONFIG_CHANGED_CALLBACK = 'function onConfigChanged() bridge.call("config_changed") end'
CONFIG_CHANGED_LUAU = """\
function onConfigChanged()
  refreshInterval()
  bridge.call("config_changed")
end"""
LEFT_CLICK_CALLBACK = 'function onClick() bridge.call("click") end'
RIGHT_CLICK_CALLBACK = 'function onRightClick() bridge.call("right_click") end'
# Left click opens ranki's own window, the command its desktop entry runs. ranki
# stays resolved through PATH, and a missing one makes the click do nothing.
LEFT_CLICK_LUAU = """\
function onClick()
  if noctalia.commandExists("ranki") then
    noctalia.runAsync({ "ranki", "gui" })
  end
end"""

# Events whose generated callback is a bare forwarding one-liner. Nothing in the
# widget sets them, so they are removed; each must match exactly once.
UNUSED_CALLBACK_EVENTS = (
    "middle_click", "double_click",
    "outputs_changed", "enable", "disable",
    "suspend", "resume", "refresh", "close", "close_clicked",
    "refresh_clicked", "settings_clicked", "open_settings", "close_panel",
)

# Callbacks that forward a payload rather than a bare event, so they need their
# own pattern. The labels only feed the error message.
UNUSED_CALLBACK_PATTERNS = (
    (
        r'^function onScroll\([^\n]*bridge\.call\("scroll",[^\n]*\n',
        "scroll",
    ),
    (r'^function onHover\([^\n]*bridge\.call\("hover",[^\n]*\n', "hover"),
    (r'^function onKey\([^\n]*bridge\.call\("key",[^\n]*\n', "key"),
    (r'^function onOpen\([^\n]*bridge\.call\("open",[^\n]*\n', "open"),
    (r'^function onExit\([^\n]*bridge\.call\("exit",[^\n]*\n', "exit"),
    (r'^function onFrameTick\([^\n]*bridge\.call\("frame",[^\n]*\n', "frame"),
    (
        r'^function onAudioSpectrum\([^\n]*bridge\.call\("audio_spectrum"[^\n]*\n',
        "audio_spectrum",
    ),
    (
        r'^function onActivate\([^\n]*bridge\.call\("activate",[^\n]*\n',
        "activate",
    ),
    (r'^function onSearch\([^\n]*bridge\.call\("search",[^\n]*\n', "search"),
    (
        r'^function onSearchChange\([^\n]*bridge\.call\("search_change",[^\n]*\n',
        "search_change",
    ),
)

# Lines the official validator rejects: color roles and setting paths that no
# longer exist, and the clipboard binding that shadows a built-in.
RETIRED_BRIDGE_LINES = (
    '  "surface_variant",\n',
    '  "outline",\n',
    '  "shell.lang",\n',
    '  "shell.language",\n',
    '  "general.language",\n',
    '  "desktop_widgets.widget",\n',
    '  clipboard = invoke(noctalia, "clipboardText"),\n',
)

# The generated cache key hashes the whole host snapshot; the validator rejects
# that, so the shim replaces it with this fixed one.
SNAPSHOT_START = "local function snapshot()"
SNAPSHOT_END = "\nend\n\nlocal function sameValue"
AFTER_SNAPSHOT = "\n\nlocal function sameValue"
SNAPSHOT_LUAU = """local function snapshot()
  return {}, {
    pluginDir = invoke(noctalia, "pluginDir"),
    bar = { vertical = invoke(barWidget, "isVertical") },
    colors = { primary = invoke(noctalia, "getColor", "primary") },
  }
end"""


def require(condition, message):
    """Abort with `message`, prefixed by this script's name, unless `condition`."""
    if not condition:
        raise SystemExit(f"emit.py: {message}")


def replace_once(text, old, new, message):
    """Replace `old` once in `text`, or abort with `message` when it is absent."""
    require(old in text, message)
    return text.replace(old, new, 1)


def find_line_starting_with(text, prefix):
    """Return the first line of `text` starting with `prefix`, or None."""
    return next((line for line in text.splitlines() if line.startswith(prefix)), None)


def right_click_luau(entry_id):
    """Right click refreshes the plugin through noctalia's own message bus."""
    return (
        "function onRightClick()\n"
        f'  noctalia.runAsync({{ "noctalia", "msg", "plugin", "{entry_id}", "all", "refresh" }})\n'
        "end"
    )


def unused_event_pattern(event):
    """Match the forwarding one-liner the emitter generates for `event`."""
    return rf'^function \w+\([^)]*\) bridge\.call\("{event}"\) end\n'


def drop_callback(text, pattern, label):
    """Remove the single callback `pattern` matches, or abort naming `label`."""
    text, count = re.subn(pattern, "", text, flags=re.MULTILINE)
    require(count == 1, f"expected one unused {label} callback")
    return text


def add_nolint_headers(root):
    """Add NOLINT_HEADER under the directive line of every generated entry."""
    for entry in sorted(root.glob(ENTRY_LUAU_GLOB)):
        text = entry.read_text()
        if NOLINT_HEADER in text:
            continue
        lines = text.splitlines()
        lines.insert(1, NOLINT_HEADER)
        entry.write_text("\n".join(lines) + "\n")


def strip_unused_callbacks(text):
    """Drop callbacks the widget never sets, so luau-lsp reports no dead code."""
    for event in UNUSED_CALLBACK_EVENTS:
        text = drop_callback(text, unused_event_pattern(event), event)
    for pattern, label in UNUSED_CALLBACK_PATTERNS:
        text = drop_callback(text, pattern, label)
    return replace_once(
        text, ON_QUERY_CALLBACK, "", "generated entry no longer defines onQuery"
    )


def patch_entry(path, entry_id):
    """Rewrite the generated widget entry in `path` into the timer-owning one."""
    text = path.read_text()

    setup = find_line_starting_with(text, "bridge.setup(")
    require(setup is not None, "generated entry no longer sets up the bridge")
    # The entry owns the timer so a failed first helper response cannot strand it.
    text = text.replace(setup, setup + "\n" + SAMPLE_TIMER_LUAU, 1)

    text = replace_once(
        text,
        RENDER_ON_LOAD,
        WAITING_RENDER_LUAU + "\nsample()",
        "generated entry no longer loads the render",
    )
    text = replace_once(
        text,
        UPDATE_CALLBACK,
        "function update() sample() end",
        "generated entry no longer updates on the timer",
    )
    text = replace_once(
        text,
        IPC_CALLBACK,
        IPC_ROUTER_LUAU,
        "generated entry no longer forwards IPC",
    )
    text = replace_once(
        text,
        CONFIG_CHANGED_CALLBACK,
        CONFIG_CHANGED_LUAU,
        "generated entry no longer has onConfigChanged",
    )
    text = replace_once(
        text,
        LEFT_CLICK_CALLBACK,
        LEFT_CLICK_LUAU,
        "generated entry no longer has onClick",
    )
    text = replace_once(
        text,
        RIGHT_CLICK_CALLBACK,
        right_click_luau(entry_id),
        "generated entry no longer has onRightClick",
    )
    path.write_text(strip_unused_callbacks(text))


def patch_bridge(path):
    """Drop retired roles and settings, then fix the generated cache key."""
    text = path.read_text()
    for line in RETIRED_BRIDGE_LINES:
        require(line in text, f"generated bridge no longer contains {line.strip()}")
        text = text.replace(line, "")
    require(
        text.count(SNAPSHOT_START) == 1 and text.count(SNAPSHOT_END) == 1,
        "generated bridge snapshot changed",
    )
    before, rest = text.split(SNAPSHOT_START, 1)
    _, after = rest.split(SNAPSHOT_END, 1)
    path.write_text(before + SNAPSHOT_LUAU + AFTER_SNAPSHOT + after)


def copy_thumbnail():
    """Write the plugin card image the store requires from the README image."""
    source = ROOT / THUMBNAIL_SOURCE
    require(source.is_file(), f"missing thumbnail source {THUMBNAIL_SOURCE}")
    (ROOT / PLUGIN_THUMBNAIL).write_bytes(source.read_bytes())


def main(argv):
    helper = Path(argv[1]) if len(argv) > 1 else Path(DEFAULT_HELPER)
    manifest = tomllib.loads((ROOT / PLUGIN_MANIFEST).read_text())
    entry_id = f"{manifest['id']}:{manifest['widget'][0]['id']}"

    subprocess.run([str(ROOT / helper), *HELPER_EMIT_ARGS], check=True, cwd=ROOT)

    copy_thumbnail()

    add_nolint_headers(ROOT)
    patch_entry(ROOT / ENTRY_LUAU, entry_id)
    patch_bridge(ROOT / BRIDGE_LUAU)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
