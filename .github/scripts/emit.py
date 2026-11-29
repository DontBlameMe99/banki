#!/usr/bin/env python3
"""Emit the noctalia-rs plugin and apply compatibility fixes to its Luau."""

import re
import subprocess
import tomllib
import sys
from pathlib import Path

HELPER = sys.argv[1] if len(sys.argv) > 1 else "target/release/banki-helper"
ROOT = Path(__file__).resolve().parents[2]
manifest = tomllib.loads((ROOT / "banki/plugin.toml").read_text())
entry_id = f"{manifest['id']}:{manifest['widget'][0]['id']}"

subprocess.run(
    [str(ROOT / HELPER), "emit", "banki", "banki-helper"],
    check=True,
    cwd=ROOT,
)

for entry in sorted(ROOT.glob("banki/*.luau")):
    text = entry.read_text()
    if "--!nolint FunctionUnused" not in text:
        lines = text.splitlines()
        lines.insert(1, "--!nolint FunctionUnused")
        entry.write_text("\n".join(lines) + "\n")


bar = ROOT / "banki/bar.luau"
text = bar.read_text()
load = 'bridge.call("render", { source = "load" })'
setup = next(
    (line for line in text.splitlines() if line.startswith("bridge.setup(")),
    None,
)
if setup is None:
    raise SystemExit("emit.py: generated entry no longer sets up the bridge")
# The entry owns the timer so a failed first helper response cannot strand it.
interval = (
    "local sampling = false\n"
    "local refreshQueued = false\n"
    "local function sample(force)\n"
    "  if sampling then\n"
    "    refreshQueued = refreshQueued or force\n"
    "    return\n"
    "  end\n"
    "  sampling = true\n"
    "  local function done(fields)\n"
    "    sampling = false\n"
    "    fields.event = \"sample\"\n"
    "    bridge.call(\"ipc\", fields)\n"
    "    if refreshQueued then\n"
    "      refreshQueued = false\n"
    "      sample(true)\n"
    "    end\n"
    "  end\n"
    "  if not noctalia.commandExists(\"ranki\") then\n"
    "    done({ error = \"ranki is not installed or not on PATH\" })\n"
    "    return\n"
    "  end\n"
    "  local started = noctalia.runAsync({ \"ranki\", \"stats\" }, function(result)\n"
    "    done({\n"
    "      stdout = result.stdout,\n"
    "      stderr = result.stderr,\n"
    "      exit_code = result.exitCode,\n"
    "      timed_out = result.timedOut,\n"
    "      stdout_truncated = result.stdoutTruncated,\n"
    "    })\n"
    "  end, 60000)\n"
    "  if not started then\n"
    "    done({ error = \"could not run ranki stats\" })\n"
    "  end\n"
    "end\n"
    "local function watchShellSettings()\n"
    "  for _, path in ipairs({\n"
    '    "shell.time_format",\n'
    '    "shell.date_format",\n'
    '    "shell.offline_mode",\n'
    '    "shell.corner_radius_scale",\n'
    '    "shell.show_close_buttons",\n'
    '    "bar",\n'
    '    "bar.order",\n'
    '    "widget",\n'
    '    "desktop_widgets",\n'
    '    "theme.source",\n'
    '    "theme.builtin",\n'
    '    "theme.community_palette",\n'
    '    "theme.custom_palette",\n'
    '    "theme.wallpaper_scheme",\n'
    '    "theme.pure_black_dark",\n'
    "  }) do\n"
    "    noctalia.getSetting(path)\n"
    "  end\n"
    "end\n"
    "watchShellSettings()\n"
    "local function refreshInterval()\n"
    '  local seconds = tonumber(noctalia.getConfig("refresh_seconds")) or 600\n'
    "  noctalia.setUpdateInterval(math.max(seconds, 5) * 1000)\n"
    "end\n"
    "refreshInterval()"
)
text = text.replace(setup, setup + "\n" + interval, 1)
waiting = (
    "local waiting = barWidget.isVertical() and ui.column or ui.row\n"
    "barWidget.setVisible(true)\n"
    'barWidget.render(waiting({ gap = 6, align = "center", justify = "center" }, {\n'
    '  ui.image({ path = "assets/anki.svg", width = 16, height = 16, fit = "contain" }),\n'
    '  ui.label({ text = "..." }),\n'
    "}))\n"
    'barWidget.setTooltip(noctalia.tr("tooltip.waiting"))'
)
if load not in text:
    raise SystemExit("emit.py: generated entry no longer loads the render")
text = text.replace(load, waiting + "\nsample()", 1)
update = 'function update() bridge.call("render", { source = "update" }) end'
if update not in text:
    raise SystemExit("emit.py: generated entry no longer updates on the timer")
text = text.replace(update, "function update() sample() end", 1)

ipc = 'function onIpc(event, payload) bridge.call("ipc", { event = event, payload = payload }) end'
if ipc not in text:
    raise SystemExit("emit.py: generated entry no longer forwards IPC")
text = text.replace(
    ipc,
    "function onIpc(event, payload)\n"
    '  if event == "refresh" then\n'
    "    sample(true)\n"
    "  else\n"
    '    bridge.call("ipc", { event = event, payload = payload })\n'
    "  end\n"
    "end",
    1,
)
config_changed = 'function onConfigChanged() bridge.call("config_changed") end'
if config_changed not in text:
    raise SystemExit("emit.py: generated entry no longer has onConfigChanged")
text = text.replace(
    config_changed,
    "function onConfigChanged()\n"
    "  refreshInterval()\n"
    '  bridge.call("config_changed")\n'
    "end",
    1,
)

right = 'function onRightClick() bridge.call("right_click") end'
direct = (
    "function onRightClick()\n"
    f'  noctalia.runAsync({{ "noctalia", "msg", "plugin", "{entry_id}", "all", "refresh" }})\n'
    "end"
)
if right not in text:
    raise SystemExit("emit.py: generated entry no longer has onRightClick")
text = text.replace(right, direct, 1)

unused_events = (
    "click", "middle_click", "double_click",
    "outputs_changed", "enable", "disable",
    "suspend", "resume", "refresh", "close", "close_clicked",
    "refresh_clicked", "settings_clicked", "open_settings", "close_panel",
)
for event in unused_events:
    pattern = rf'^function \w+\([^)]*\) bridge\.call\("{event}"\) end\n'
    text, count = re.subn(pattern, "", text, flags=re.MULTILINE)
    if count != 1:
        raise SystemExit(f"emit.py: expected one unused {event} callback")
for pattern, label in (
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
):
    text, count = re.subn(pattern, "", text, flags=re.MULTILINE)
    if count != 1:
        raise SystemExit(f"emit.py: expected one unused {label} callback")
query = "function onQuery(text) bridge.query(text) end\n"
if query not in text:
    raise SystemExit("emit.py: generated entry no longer defines onQuery")
text = text.replace(query, "", 1)
bar.write_text(text)

bridge = ROOT / "banki/lib/bridge.luau"
text = bridge.read_text()
for line in (
    '  "surface_variant",\n',
    '  "outline",\n',
    '  "shell.lang",\n',
    '  "shell.language",\n',
    '  "general.language",\n',
    '  "desktop_widgets.widget",\n',
    '  clipboard = invoke(noctalia, "clipboardText"),\n',
):
    if line not in text:
        raise SystemExit(
            f"emit.py: generated bridge no longer contains {line.strip()}"
        )
    text = text.replace(line, "")
start = "local function snapshot()"
end = "\nend\n\nlocal function sameValue"
if text.count(start) != 1 or text.count(end) != 1:
    raise SystemExit("emit.py: generated bridge snapshot changed")
before, rest = text.split(start, 1)
_, after = rest.split(end, 1)
snapshot = """local function snapshot()
  return {}, {
    pluginDir = invoke(noctalia, "pluginDir"),
    bar = { vertical = invoke(barWidget, "isVertical") },
    colors = { primary = invoke(noctalia, "getColor", "primary") },
  }
end"""
text = before + snapshot + "\n\nlocal function sameValue" + after
bridge.write_text(text)
