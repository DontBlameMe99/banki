# Banki

## Pull requests with code changes

Any pull request that changes code must show the result. When the change is visible, embed two images in the PR description: a **Before** screenshot and an **After** screenshot. Label both images so reviewers know which is which.

A source or workflow change needs at least two embedded images in the PR description. Documentation-only PRs are exempt.

Noctalia plugin written in Rust with
[noctalia-rs](https://github.com/lumi673/noctalia-rs). The crate at the
repository root builds the `banki-helper` binary. Each module owns one thing:
`src/main.rs` is the entry point, the translation table, and the event handler,
`src/ranki.rs` parses `ranki stats`, `src/state.rs` caches the last result,
`src/render.rs` builds the bar ops, and `src/sync.rs` holds the mutex helper the
two process-wide caches share. Tests sit beside the code they cover, with the
crate-root tests in `src/tests.rs`. `noctalia.toml` is the source of truth for
metadata, settings, and the widget entry. `banki/` is the generated plugin
directory and is committed, including the static helper binary.

Do not edit generated files in `banki/` by hand. Run:

```sh
cargo build --release --target x86_64-unknown-linux-musl
python3 .github/scripts/emit.py target/x86_64-unknown-linux-musl/release/banki-helper
mv -f target/x86_64-unknown-linux-musl/release/banki-helper banki/banki-helper
```

Keep the prebuilt helper static. `cargo build --target x86_64-unknown-linux-musl`
needs the musl toolchain and target.
The move must be atomic so a running helper is not replaced in place.

`emit.py` runs the library emitter, then adds the old `--!nolint FunctionUnused`
header and drops the retired color roles the validator rejects from the generated
bridge. Keep those edits in that script, not in `banki/`.

`banki/` must match a fresh `emit`. `luau` and `luau-lsp` are not installed
here.

## Parity

Check `scenarios/` first. Reuse the closest existing scenario and extend it if needed; do not add a duplicate. The committed scenarios are this plugin's by-hand test fixtures.

For a one-off check, write a temporary scenario under `target/` and do not commit it. Add a committed scenario only for a distinct behavior worth repeating or showing in a PR.

A scenario is JSON steps: `send`, `wait`, `settle`, `shot`, `panel_open`,
`panel_close`, and `expect`. It declares its bounds, `timeout_ms` for the steps
and `max_wait_ms` for their total waits, and at least one `expect`, which checks
raw data: `run` reads a command's stdout, such as `noctalia msg status`, and
`file` reads a plugin data file. `equals`, `contains`, or `json` compares it.
The harness rejects a scenario without bounds or without an `expect` step.
`noctalia-harness init <plugin-dir>` writes a starter and
`noctalia-harness schema` prints the step schema. Run it with:

```sh
noctalia-harness parity my-scenario.json --out target/parity/my-case --trace target/parity/my-case.trace.json
```

The trace is the JSON result. `shot` steps are the only thing that writes PNG files, so omit them for behavior-only runs and add them for PR images. Each run is a fresh private shell. It needs `umbriel`, `noctalia`, `grim`, `dbus-run-session`, and `noctalia-harness` on `PATH`.

## API

`docs/noctalia-plugins.md` links the API pages and `noctalia.d.luau`. Read them
instead of guessing at `noctalia.*`, `ui.*`, or `barWidget.*`. noctalia-rs also
ships the generated bridge and typed ops used by `src/main.rs`.

## Python

PyYAML is not installed. Read `catalog.toml` and `banki/plugin.toml` with
`tomllib`. Do not parse YAML with Python. Banki has no runtime Python code.

## Dependency updates

Run the "Bump noctalia-rs" workflow with the released crate version. It updates
`Cargo.toml` and `Cargo.lock`, rebuilds the static helper, regenerates `banki/`,
runs the checks, and opens a PR. See
[docs/upgrading-noctalia-rs.md](docs/upgrading-noctalia-rs.md) for the release
and NixOS deployment steps.
