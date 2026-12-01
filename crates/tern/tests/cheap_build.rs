//! The app that cargo builds in one go with these tests is linked against a vault crate that
//! seals cheaply (`tern-vault`'s `cheap-seals`, which `tern`'s dev-dependencies turn on). That
//! binary must not run on a person's files: it refuses before it does anything else.
// A test waits for the process it starts: nothing else runs on this thread.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use std::process::Command;

#[test]
fn the_app_built_with_its_tests_refuses_to_start() {
    let out = Command::new(env!("CARGO_BIN_EXE_tern"))
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("seals vaults at the low cost"),
        "{out:?}"
    );
    assert!(
        out.stdout.is_empty(),
        "it printed its version first: {out:?}"
    );
}
