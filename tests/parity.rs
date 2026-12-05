//! Real-host parity for the emitted plugin.
//!
//! This starts a private headless Umbriel compositor and the real Noctalia
//! shell, installs `banki/`, runs the widget against a stub `ranki`, and
//! captures the real bar. It is ignored by default because it needs the host
//! commands on `PATH` and a Linux Wayland host.

use std::env;
use std::path::PathBuf;
use std::process::Command;

#[test]
#[ignore = "needs umbriel, noctalia, grim, dbus-run-session, and noctalia-harness"]
fn real_host_parity() {
    let bin =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/bin");
    let path =
        format!("{}:{}", bin.display(), env::var("PATH").unwrap_or_default());
    let ok = Command::new("noctalia-harness")
        .args([
            "parity",
            "scenarios/banki.json",
            "--out",
            "target/parity/shots",
            "--trace",
            "target/parity/trace.json",
        ])
        .env("PATH", path)
        .status()
        .is_ok_and(|status| status.success());
    assert!(ok, "parity run failed");
}
