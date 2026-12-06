# Banki

## Pull requests with code changes

Any pull request that changes code must show the result. When the change is visible, embed two images in the PR description: a **Before** screenshot and an **After** screenshot. Label both images so reviewers know which is which.

CI treats every change to a source or workflow file as a code change and fails the PR when the description has fewer than two embedded images. Documentation-only PRs are exempt.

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
needs the musl toolchain and target; CI and the release workflow install them.
The move must be atomic so a running helper is not replaced in place.

## Checks

CI runs these:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 .github/scripts/check-catalog.py
python3 /path/to/validate-plugins.py --profile community --root .
luau-lsp analyze --definitions=/path/to/noctalia.d.luau --ignore 'banki/lib/bridge.luau' banki
```

`emit.py` runs the library emitter, then adds the old `--!nolint FunctionUnused`
header and drops the retired color roles the validator rejects from the generated
bridge. Keep those edits in that script, not in `banki/`.

The plugin validator and Luau LSP come from the pinned action in
`.github/workflows/ci.yml`. `banki/` must match a fresh `emit`; CI regenerates
it and fails on a diff. `luau` and `luau-lsp` are not installed here, so rely on
CI unless you install them.

## Parity

Check `scenarios/` and `tests/parity.rs` first. Reuse the closest existing scenario and extend it if needed; do not add a duplicate. The committed set is a small shared suite, and every committed scenario is run by the remote parity job.

For a one-off check, write a temporary scenario under `target/` and do not commit it. Add a committed scenario only for a distinct behavior, and add it to `tests/parity.rs`.

A scenario is JSON steps: `send`, `wait`, `settle`, `shot`, `panel_open`, `panel_close`. `noctalia-harness init <plugin-dir>` writes a starter and `noctalia-harness schema` prints the step schema. Run it with:

```sh
noctalia-harness parity my-scenario.json --out target/parity/my-case --trace target/parity/my-case.trace.json
```

The trace is the JSON result. `shot` steps are the only thing that writes PNGs, so omit them for behavior-only runs and add them for PR images. Each run is a fresh private shell. It needs `umbriel`, `noctalia`, `grim`, `dbus-run-session`, and `noctalia-harness` on `PATH`.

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
