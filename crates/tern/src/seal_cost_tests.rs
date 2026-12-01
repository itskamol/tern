#![allow(clippy::unwrap_used)]
//! What tern's own tests seal costs little: a vault, a PIN's sealed passphrase and a sync
//! bundle are written at a low scrypt work factor, whoever does the sealing (a fixture, or
//! the code under test). Each test reads the work factor out of the age header it made.
//!
//! The matching rule for a shipped build is in `crates/tern-vault/src/cap.rs`.

use tern_vault::pin;
use tern_vault::{SecretString, Vault};

/// The most a test's seal may ask for, as log2(N). A shipped vault asks for 18 and a PIN for 16.
const CHEAP: u8 = 10;

fn pass(s: &str) -> SecretString {
    SecretString::from(s.to_owned())
}

/// The work factor in an age file's scrypt stanza (`-> scrypt <salt> <log2 N>`).
fn asked_for(sealed: &[u8]) -> u8 {
    let tag = b"-> scrypt ";
    let at = sealed.windows(tag.len()).position(|w| w == tag).unwrap();
    let line = &sealed[at..];
    let line = &line[..line.iter().position(|&b| b == b'\n').unwrap()];
    let log_n = line.rsplit(|&b| b == b' ').next().unwrap();
    std::str::from_utf8(log_n).unwrap().parse().unwrap()
}

#[test]
fn a_vault_file_sealed_in_a_test_asks_for_little_work() {
    let sealed = Vault::new(pass("pw")).to_bytes().unwrap();
    assert!(asked_for(&sealed) <= CHEAP, "{}", asked_for(&sealed));
}

#[test]
fn a_bundle_sealed_in_a_test_asks_for_little_work() {
    let sealed = Vault::new(pass("pw")).seal(b"bundle").unwrap();
    assert!(asked_for(&sealed) <= CHEAP, "{}", asked_for(&sealed));
}

#[test]
fn a_pin_sealed_in_a_test_asks_for_little_work() {
    let sealed = pin::wrap(&pass("passphrase"), "4821").unwrap();
    assert!(asked_for(&sealed) <= CHEAP, "{}", asked_for(&sealed));
}

#[test]
fn a_vault_opened_and_sealed_again_in_a_test_asks_for_little_work() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.age");
    Vault::new(pass("old")).save(&path).unwrap();
    Vault::change_passphrase(&path, pass("old"), pass("new")).unwrap();
    let sealed = std::fs::read(&path).unwrap();
    assert!(asked_for(&sealed) <= CHEAP, "{}", asked_for(&sealed));
    let reopened = Vault::unlock(&path, pass("new"))
        .unwrap()
        .to_bytes()
        .unwrap();
    assert!(asked_for(&reopened) <= CHEAP, "{}", asked_for(&reopened));
}

#[test]
fn only_a_build_that_seals_cheaply_is_refused() {
    // This test binary is such a build: that is what makes the seals above cheap. That `main`
    // asks before anything else is pinned in `tests/cheap_build.rs`, on the real binary.
    assert!(crate::cheap_build_refusal(tern_vault::cap::CHEAP_SEALS).is_some());
    assert!(crate::cheap_build_refusal(false).is_none());
}

#[test]
fn what_a_test_sealed_cheaply_opens_again() {
    let vault = Vault::new(pass("pw"));
    assert_eq!(&**vault.open(&vault.seal(b"x").unwrap()).unwrap(), b"x");
    let blob = pin::wrap(&pass("passphrase"), "4821").unwrap();
    use tern_vault::ExposeSecret as _;
    assert_eq!(
        pin::unwrap(&blob, "4821").unwrap().expose_secret(),
        "passphrase"
    );
}
