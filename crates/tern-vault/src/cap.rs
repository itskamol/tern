//! The most scrypt work tern accepts on read: [`crate::WORK_FACTOR`], the one it writes. Also
//! what a build writes at, which only a test build lowers.

use age::secrecy::SecretString;

use crate::{VaultError, WORK_FACTOR};

// The `cheap-seals` feature lowers what is written, so it exists only in a build that is not
// shipped: a build with debug assertions off (a release build) refuses it rather than seal
// cheaply. `scripts/check-craft.sh` keeps the feature out of every `[dependencies]` table.
#[cfg(all(feature = "cheap-seals", not(debug_assertions)))]
compile_error!(
    "the `cheap-seals` feature seals at a work factor no shipped tern may use: it is for \
     dev-dependencies, and a build without debug assertions refuses it"
);

/// Whether this build seals cheaply (the `cheap-seals` feature). Cargo turns a feature on for
/// every target it builds in one go, so an app built together with its tests or examples
/// (`cargo build --all-targets`) is such a build too. A program that works on a person's files
/// asks this first and refuses to run.
pub const CHEAP_SEALS: bool = cfg!(feature = "cheap-seals");

/// log2(N) of a test's seals: well under a millisecond, and still a valid scrypt run.
const CHEAP: u8 = 4;

/// What a new file is sealed at, given the `real` work factor of what is sealed: `real`, except
/// that a build of another crate's tests (the `cheap-seals` feature) seals at [`CHEAP`]. This
/// crate's own tests (`cfg(test)`) keep the real one, however the features unify, so they can
/// say what a shipped tern writes. What a read accepts is [`WORK_FACTOR`] either way.
pub(crate) const fn sealed_at(real: u8) -> u8 {
    if cfg!(all(feature = "cheap-seals", not(test))) {
        CHEAP
    } else {
        real
    }
}

/// The age identity every scrypt read goes through: it refuses, before scrypt runs, a file whose
/// header asks for more than [`WORK_FACTOR`].
pub(crate) fn identity(passphrase: SecretString) -> age::scrypt::Identity {
    let mut identity = age::scrypt::Identity::new(passphrase);
    identity.set_max_work_factor(WORK_FACTOR);
    identity
}

/// `error` as the person's error when it is the cap refusing the file, else what `otherwise`
/// makes of it.
pub(crate) fn read_error(
    error: age::DecryptError,
    otherwise: impl FnOnce(age::DecryptError) -> VaultError,
) -> VaultError {
    match error {
        age::DecryptError::ExcessiveWork { required, .. } => VaultError::TooMuchWork { required },
        other => otherwise(other),
    }
}
