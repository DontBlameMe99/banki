--!nonstrict
--!nolint FunctionUnused

local bridge = require("./lib/bridge.luau")
bridge.setup("banki", { "refresh_seconds", "hide_icon", "hide_text", "hide_on_complete", "follow_accent" })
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
  noctalia.setUpdateInterval(math.min(math.max(math.floor(seconds), 5), 1195) * 1000)
end
refreshInterval()

function onClick()
  if noctalia.commandExists("ranki") then
    noctalia.runAsync({ "ranki", "gui" })
  end
end
function onRightClick()
  noctalia.runAsync({ "noctalia", "msg", "plugin", "dontblameme/banki:banki", "all", "refresh" })
end
function onIpc(event, payload)
  if event == "refresh" then
    sample(true)
  else
    bridge.call("ipc", { event = event, payload = payload })
  end
end
function onConfigChanged()
  refreshInterval()
  bridge.call("config_changed")
end
function update() sample() end
bridge.watch_state(function() bridge.call("render", { source = "state" }) end)
local waiting = barWidget.isVertical() and ui.column or ui.row
barWidget.setVisible(true)
barWidget.render(waiting({ gap = 6, align = "center", justify = "center" }, {
  ui.image({ path = "assets/indicator.svg", width = 16, height = 16, fit = "contain" }),
  ui.label({ text = "..." }),
}))
barWidget.setTooltip(noctalia.tr("tooltip.waiting"))
sample()
