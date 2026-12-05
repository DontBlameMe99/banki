# Banki

![Banki](banki/thumbnail.webp)

A Noctalia bar widget that reads due cards from the local `ranki` CLI. Banki
runs `ranki stats` on each refresh and shows new, learning, and review cards.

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

## Parity

`scenarios/banki.json` runs the emitted `banki/` plugin against the real
Noctalia shell on a private headless Umbriel compositor. The test uses the stub
`ranki` in `tests/fixtures/bin` and captures the real bar with `grim`.

```sh
cargo install --git https://github.com/dontblameme99/noctalia-rs \
  --branch feat/headless-plugin-harness noctalia-rs-harness
cargo test --test parity -- --ignored --nocapture
```

The test is ignored by default because it needs `umbriel`, `noctalia`, `grim`,
and `dbus-run-session` on `PATH`. The `Parity` workflow runs it on a self-hosted
runner with those commands.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
