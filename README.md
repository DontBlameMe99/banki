# Banki

![Banki](assets/banki-thumbnail.webp)

A Noctalia bar widget that reads due cards from the local `ranki` CLI. Banki
runs `ranki stats` on each refresh and shows new, learning, and review cards.

`ranki` must be installed and on `PATH`. Find it at
[dontblameme99/ranki](https://github.com/dontblameme99/ranki). Banki does not
read an Anki collection or contact AnkiWeb.

The widget is written in Rust with
[noctalia-rs](https://github.com/lumi673/noctalia-rs).

## Install

```sh
noctalia msg plugins source add banki git https://github.com/DontBlameMeDev/banki.git
noctalia msg plugins enable dontblameme/banki
```

Then add `dontblameme/banki:banki` to a bar.

See [banki/README.md](banki/README.md) for behavior and settings.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
