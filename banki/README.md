# Banki

Banki is a Noctalia bar widget that shows cards learnable right now. It reads
the local `ranki` CLI, so `ranki` must be installed and available on `PATH`.
Banki does not read an Anki collection, or contact AnkiWeb.

![Banki](thumbnail.webp)

## Plugin

| Field      | Value               |
| ---------- | ------------------- |
| ID         | `dontblameme/banki` |
| Entries    | Bar widget: `banki` |
| Plugin API | 56 or newer         |

## Requirements

`ranki` must answer `ranki stats` on `PATH`. Find it at
[dontblameme99/ranki](https://github.com/dontblameme99/ranki).

## Usage

Add the `dontblameme/banki:banki` widget to a bar. Each refresh runs
`ranki stats` and reads counts shaped like:

```text
new=7 learning=2 review=3 total=500
```

The badge shows `new + learning + review`. The `total` field is the number of
all cards and is never shown as a today total. Completed today is not tracked.

Left click opens ranki. Right click refreshes now. The tooltip lists reviews,
learning, and new cards.

If `ranki` is missing or `ranki stats` fails, the last known count stays on the
bar and the tooltip says `Ranki stats failed` with the reason. Before the first
successful read, the badge shows `...`.

## Settings

| Setting              | Default     | Behavior                                                                     |
| -------------------- | ----------- | ---------------------------------------------------------------------------- |
| Refresh interval     | 600 seconds | Seconds between `ranki stats` checks. The minimum is 5 seconds.              |
| Hide icon            | off         | Hides the icon.                                                              |
| Hide number          | off         | Hides the count.                                                             |
| Hide on complete     | off         | Hides the widget when the count is zero. A ranki error keeps it visible.     |
| Follow accent colors | on          | Tints the icon and number from the palette. Off uses the bundled icon color. |

Plugin settings are under Settings → Plugins → Banki. Icon, number, completion
visibility, and accent colors are bar-widget settings. A hidden widget keeps its
update interval, so the next due card makes it appear again.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
