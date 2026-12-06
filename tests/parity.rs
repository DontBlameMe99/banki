//! Real-host parity for the emitted plugin.
//!
//! These start a private headless Umbriel compositor and the real Noctalia
//! shell, install `banki/`, run the widget against the stub `ranki` in
//! `tests/fixtures/`, and capture the real bar. Run them by hand with
//! `cargo test --test parity -- --ignored`.

use std::env;
use std::process::Command;

const SCENARIO_TIMEOUT_SECS: &str = "60";

fn run(name: &str, scenario: &str) {
    let stub = match name {
        "banki-clear" => "clear",
        "banki-error" => "error",
        "banki-lifecycle" => "lifecycle",
        _ => "success",
    };
    let fixtures = format!("{}/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    let base = env::var("PATH").unwrap_or_default();
    let path = format!("scenarios/{scenario}.json");
    let out = format!("target/parity/{name}");
    let trace = format!("target/parity/{name}.trace.json");
    let ok = Command::new("timeout")
        .args([
            SCENARIO_TIMEOUT_SECS,
            "noctalia-harness",
            "parity",
            &path,
            "--out",
            &out,
            "--trace",
            &trace,
        ])
        .env("PATH", format!("{fixtures}:{base}"))
        .env("RANKI_STUB", stub)
        .status()
        .is_ok_and(|status| status.success());
    assert!(ok, "{name} parity run failed");
}

#[test]
#[ignore = "needs umbriel, noctalia, grim, dbus-run-session, and noctalia-harness"]
fn real_host_parity() {
    let cases = [
        ("banki", "banki"),
        ("banki-clear", "banki"),
        ("banki-error", "banki"),
        ("banki-lifecycle", "banki-lifecycle"),
    ];
    for (name, scenario) in cases {
        run(name, scenario);
    }
}
