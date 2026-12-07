# Banki

Banki is a minimal Noctalia bar plugin that shows your Ranki study stats,
written in Rust with [noctalia-rs](https://github.com/lumi673/noctalia-rs). It
should feel obvious to use.

## Things Without Compromise

### Performance

Lots of plugins have gotten bogged down with bad tech decisions and "slop". We
have not, and we're proud of how light Banki is. A bar widget stays loaded all
day, so it must cost almost nothing while it sits there. We regularly audit for
performance regressions, often caused by running `ranki stats` more often than
the numbers change and by parsing or rendering a result that did not change.
Make sure all changes are considerate of performance impact. The cached last
result in `src/state.rs` exists for this reason: do not bypass it.

### Generated Output Is Never Edited

`banki/` is the directory Noctalia loads, and it is generated and committed,
including the static helper binary. `noctalia.toml` is the source of truth for
metadata, settings, and the widget entry. Change the source and regenerate. A
hand edit under `banki/` is a bug.

## A Note from DontBlameMe

I like ambitious ideas, simple systems, and software that feels obvious. Do not
preserve complexity just because it already exists. Do not introduce machinery
because it looks architecturally impressive. Understand the real constraint,
then fight for the smallest model that makes the correct behavior unsurprising.

Channel both "measure twice, cut once" and "YAGNI". Fight scope creep. Try to
honor the dev's intent in both a minimal and realistic fashion.

The rest of this document is meant to help you navigate the codebase and make
changes effectively. Think of these instructions less as "hard rules", more as
"good defaults". The developer's preferences should be able to override anything
here.

## A Small Glossary

We need to be on the same page with terminology. When communicating, use this
language:

- **You** means the agent reading this file and changing Banki.
- **We, us, and maintainers** mean DontBlameMe and the people building Banki.
  These are who you are talking to now.
- **User** means the person using Banki in their Noctalia shell.
- **Noctalia** means the shell that loads the plugin and hosts its widget.
- **Ranki** means the Anki-compatible flashcard app whose `ranki stats` output
  Banki shows.
- **Emit** means regenerating the `banki/` directory from the source.
- **Scenario** means a JSON parity script which drives the real shell.

## Documentation

Read the relevant files only when you need them:

- `docs/*` - These hold only information that is not self-explanatory or
  discoverable in the repository. `docs/noctalia-plugins.md` links the Noctalia
  API pages and `noctalia.d.luau`.

### Rules

`docs/` is for humans, not agent memory. Do not create or edit files there
unless the task explicitly asks for it. You may suggest adding something to the
docs if you see value and ask the user to approve.

Never add:

- Notes, summaries, or write-ups of work you did.
- Changelogs, migration notes, or design-decision logs.
- Benchmark results, measurements, or verification notes.
- Anything describing how the code used to behave.

If a fact matters, put it where it can't go stale:

- Invariants and constraints: a code comment next to the code, or a test.
- Why a change was made: the commit message or PR description.

If a behavior change makes an existing doc line wrong, fix or delete that line
in the same change. Never append a section about the change. Do not create new
doc files.

## Ground Rules

- Prefer simple approaches and small changes.
- Each module in `src/` owns one thing. Put new code with the module that owns
  the concern. Tests sit beside the code they cover, with the crate-root tests
  in `src/tests.rs`.
- `noctalia.toml` and `catalog.toml` are the source of metadata and settings.
  `banki/plugin.toml` and `catalog.toml` must match. Keep the license in
  `catalog.toml` and the workspace in sync.
- When anything will become public, be it screenshots, GIFs in PRs, or other
  sources of media, **always** use fabricated demo stats.

## Verification

Scenarios drive the real shell on a private headless compositor. Each run is a
fresh private shell, so never use the user's running session to check your work.

The harness comes from the flake, built from the pinned `noctalia-rs` input.
`nix develop` puts `noctalia-harness` on `PATH` beside the stable Rust
toolchain. Run parity inside it:

```sh
nix develop --command cargo test --test parity -- --ignored
```

`nix build .#harness` builds the harness alone. The flake provisions the
harness and dev tools only. The plugin build, emit, and CI stay with cargo and
the GitHub workflows. The musl helper needs a toolchain with the musl target,
so build it outside the shell.

### Predefined scenarios

- `scenarios/banki.json` covers one sample.
- `scenarios/banki-lifecycle.json` covers a sample, an error, and recovery.

`RANKI_STUB` picks the stub `ranki` in `tests/fixtures/`: `success`, `clear`,
`error`, or `lifecycle`. `cargo test --test parity -- --ignored` runs all four
combinations.

### Custom scenarios

When a predefined scenario does not match the behavior, or you want to double
check it step by step, write your own under `target/` and run it the same way:

```sh
PATH="$PWD/tests/fixtures:$PATH" RANKI_STUB=success \
  noctalia-harness parity my-scenario.json \
  --out target/parity/my-case --trace target/parity/my-case.trace.json
```

Start small, add one step at a time, and read the trace between runs. It holds
every command, its status, and the raw data each `expect` read. Delete the
scenario when done.

A scenario is JSON steps. `noctalia-harness init <plugin-dir>` writes a starter
and `noctalia-harness schema` prints the step schema. `shot` steps are the only
thing that writes PNGs, so omit them for behavior-only runs and add them for PR
images.

`umbriel`, `noctalia`, `grim`, and `dbus-run-session` must be on `PATH` from
the system. `nix develop` keeps the `PATH` it starts from.

## Pull Requests

- Any pull request that changes code must show the result. When the change is
  visible, embed two images in the PR description: a **Before** screenshot and
  an **After** screenshot. Label both images so reviewers know which is which.
- Motion or timing needs a short video.
- Upload PR evidence to GitHub. Never commit PR-only screenshots or assets.

## Response Rules

Never report a visual change as fixed without a screenshot of that exact state.
