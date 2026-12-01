//! Writes an empty vault sealed with a passphrase, for `scripts/measure-memory.sh`: a copied tern
//! opens it over its own `TERN_CONFIG_DIR`, so the person's vault and Keychain stay out of it.
//!
//! The vault it writes must ask for the real work factor, so that opening it costs what a
//! person's does. Built on its own (`-p tern-vault`, as below) it does. Built in one go with
//! `tern`'s tests (`cargo test --workspace`, or `--example` without `-p`) cargo turns the
//! `cheap-seals` feature on for it too, and it refuses to write anything.
//!
//! `cargo run -p tern-vault --example throwaway_vault -- CONFIG_DIR/vault.age PASSPHRASE`
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stderr)]

use std::path::Path;

use tern_vault::{SecretString, Vault};

fn main() {
    if tern_vault::cap::CHEAP_SEALS {
        eprintln!(
            "throwaway_vault: this build seals at the low cost meant for tests. Build it on its \
             own: cargo build -p tern-vault --example throwaway_vault"
        );
        std::process::exit(2);
    }
    let mut args = std::env::args().skip(1);
    let (Some(path), Some(passphrase)) = (args.next(), args.next()) else {
        eprintln!("usage: throwaway_vault PATH PASSPHRASE");
        std::process::exit(2);
    };
    Vault::new(SecretString::from(passphrase))
        .save(Path::new(&path))
        .expect("the vault is written");
}
