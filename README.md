# Banki

![Banki](banki/thumbnail.webp)

A Noctalia bar widget that reads due cards from the local `ranki` CLI. Banki
runs `ranki stats` on each refresh and shows learning plus review cards. With
Include new cards enabled, it adds ranki's new count.

`ranki` must be installed and on `PATH`. Find it at [dontblameme99/ranki](https://github.com/dontblameme99/ranki). Banki does not read an Anki collection
or contact AnkiWeb. Ranki's own configuration controls whether it syncs; Banki
passes no sync flags, credentials, host keys, or AnkiWeb options.

The widget is written in Rust with
[noctalia-rs](https://github.com/lumi673/noctalia-rs). The crate at the
repository root builds the helper binary. `noctalia.toml` is the source of
truth. `banki/` holds the generated plugin and the static helper binary.

## Install

```sh
noctalia msg plugins source add banki git https://github.com/DontBlameMeDev/banki.git
noctalia msg plugins enable dontblameme/banki
```

Then add `dontblameme/banki:banki` to a bar.

See [banki/README.md](banki/README.md) for behavior and settings.

## Build

```sh
cargo build --release --target x86_64-unknown-linux-musl
python3 .github/scripts/emit.py target/x86_64-unknown-linux-musl/release/banki-helper
mv -f target/x86_64-unknown-linux-musl/release/banki-helper banki/banki-helper
```

The move must be atomic so a running helper is not replaced in place.

`banki/banki-helper` is a static x86_64 Linux binary. The plugin manager reads
`banki/` directly, so no build step runs on install.

## Development

See [docs/noctalia-plugins.md](docs/noctalia-plugins.md) for the Noctalia plugin
API documentation and [AGENTS.md](AGENTS.md) for the checks.

See [docs/upgrading-noctalia-rs.md](docs/upgrading-noctalia-rs.md) for the
dependency and release flow.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
