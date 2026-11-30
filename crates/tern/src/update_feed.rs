//! Where releases come from and the real steps of an update: the feed, version comparison, the
//! daily stamp, and a [`Live`] [`Steps`] that asks GitHub (or a test feed) and stages a download.
//! [`crate::updates`] owns the sequence; nothing here keeps state.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::update_outcome::{Found, Trouble};
use crate::updates::{CURRENT, Daily, Installable, Steps};

/// Only a page on GitHub is ever opened, whatever the response says.
const PAGE_PREFIX: &str = "https://github.com/";
const STAMP_FILE: &str = "update-check";
const INTERVAL_SECS: u64 = 24 * 60 * 60;
/// How long the daily check rests between two checks.
pub(crate) const DAY: Duration = Duration::from_secs(INTERVAL_SECS);

/// Where releases come from: this build's repository on GitHub, or `TERN_UPDATE_FEED`, a URL
/// serving `latest` (GitHub's release JSON) and the zips side by side, for trying an update
/// end to end. A download is checked the same way whichever it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    latest: String,
    download: String,
    custom: bool,
}

impl Feed {
    pub fn get() -> Option<Self> {
        match std::env::var("TERN_UPDATE_FEED") {
            Ok(feed) if !feed.is_empty() => Some(Self::custom(&feed)),
            _ => Self::github(env!("CARGO_PKG_REPOSITORY")),
        }
    }

    fn github(repository: &str) -> Option<Self> {
        let repo = repository.strip_prefix("https://github.com/")?;
        Some(Self {
            latest: format!("https://api.github.com/repos/{repo}/releases/latest"),
            download: format!("https://github.com/{repo}/releases/download/"),
            custom: false,
        })
    }

    fn custom(feed: &str) -> Self {
        let feed = feed.trim_end_matches('/');
        Self {
            latest: format!("{feed}/latest"),
            download: format!("{feed}/"),
            custom: true,
        }
    }

    /// The latest-release JSON.
    pub fn latest(&self) -> &str {
        &self.latest
    }

    /// A test feed: checked on every launch, also from a debug build.
    pub fn is_custom(&self) -> bool {
        self.custom
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn zip_url(&self, version: &str) -> String {
        if self.custom {
            format!("{}{}", self.download, zip_name(version))
        } else {
            format!("{}v{version}/{}", self.download, zip_name(version))
        }
    }
}

/// The release asset `scripts/release.sh` builds and the Homebrew cask installs.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn zip_name(version: &str) -> String {
    format!("tern-{version}-macos-arm64.zip")
}

/// `major.minor.patch`; compared field by field, so 0.10.0 is newer than 0.9.0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Version(u64, u64, u64);

impl Version {
    /// `v0.2.0` or `0.2.0`. A pre-release (`0.2.0-rc.1`) is `None`: tern only announces
    /// finished releases: `-rc.1` makes the patch field or the field count wrong, so it
    /// fails to parse. Build metadata (`+abc`) is ignored.
    fn parse(tag: &str) -> Option<Self> {
        let tag = tag.trim().trim_start_matches('v');
        let tag = tag.split('+').next()?;
        let mut parts = tag.split('.');
        let v = Version(
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        );
        parts.next().is_none().then_some(v)
    }
}

/// The version to announce: the release's, when it parses, is not a pre-release and is newer.
fn newer(current: &str, latest_tag: &str) -> Option<String> {
    let current = Version::parse(current)?;
    let latest = Version::parse(latest_tag)?;
    (latest > current).then(|| latest_tag.trim().trim_start_matches('v').to_string())
}

/// At most one check a day. A clock that went backwards counts as due, so a wrong date never
/// silences the check for years.
pub(crate) fn due(last: Option<u64>, now: u64) -> bool {
    check_in(last, now).is_zero()
}

/// How long until a check is due: none when it is due now. The one statement of the rule.
pub(crate) fn check_in(last: Option<u64>, now: u64) -> Duration {
    match last {
        Some(last) if last <= now => Duration::from_secs(INTERVAL_SECS.saturating_sub(now - last)),
        _ => Duration::ZERO,
    }
}

pub(crate) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn last_check(dir: &Path) -> Option<u64> {
    std::fs::read_to_string(dir.join(STAMP_FILE))
        .ok()?
        .trim()
        .parse()
        .ok()
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
}

/// Marks now as the day's check, also when the check then fails, so being offline does not
/// retry on every launch. Blocking; runs on the background executor.
pub(crate) fn write_stamp(dir: &Path, now: u64) {
    let _ = std::fs::create_dir_all(dir);
    if let Err(e) = std::fs::write(dir.join(STAMP_FILE), now.to_string()) {
        tracing::warn!(error = %e, "update_stamp_failed");
    }
}

fn fetch(feed: &Feed, current: &str) -> Result<Option<Found>, Trouble> {
    let config = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(true)
        .build();
    let mut response = ureq::Agent::new_with_config(config)
        .get(feed.latest())
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "tern")
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(code) => Trouble::Status(code),
            e => {
                tracing::info!(error = %e, "update_check_unreachable");
                Trouble::Unreachable
            }
        })?;
    let release: Release = response.body_mut().read_json().map_err(|e| {
        tracing::info!(error = %e, "update_check_malformed");
        Trouble::Malformed
    })?;
    if release.prerelease
        || release.draft
        || !(feed.is_custom() || release.html_url.starts_with(PAGE_PREFIX))
    {
        return Ok(None);
    }
    Ok(newer(current, &release.tag_name).map(|version| Found {
        version,
        url: release.html_url,
    }))
}

/// The real steps: the feed this build knows, and on a Mac build signed with a certificate,
/// downloads that are checked and kept in `~/Library/Caches/tern`.
#[derive(Debug)]
pub struct Live {
    feed: Option<Feed>,
}

impl Live {
    pub fn new() -> Self {
        Self { feed: Feed::get() }
    }
}

impl Steps for Live {
    fn has_feed(&self) -> bool {
        self.feed.is_some()
    }

    fn now(&self) -> u64 {
        now_secs()
    }

    /// A debug build is a test instance, started many times a day: it calls GitHub never, only
    /// a test feed (`TERN_UPDATE_FEED`), which is checked on every launch.
    fn daily(&self) -> Daily {
        match &self.feed {
            Some(feed) if feed.is_custom() => Daily::EveryLaunch,
            Some(_) if !cfg!(debug_assertions) => Daily::OnceADay,
            _ => Daily::Never,
        }
    }

    fn check(&self) -> Result<Option<Found>, Trouble> {
        let Some(feed) = &self.feed else {
            return Ok(None);
        };
        let found = fetch(feed, CURRENT)?;
        if found.is_none()
            && let Some(cache) = update_cache()
        {
            // Up to date: what an installed update left behind (its zip) goes.
            let _ = std::fs::remove_dir_all(cache.join("update"));
        }
        Ok(found)
    }

    /// Downloads and checks `found` when this build can update itself; `None` otherwise or when
    /// a step fails (logged), and the release page is offered instead.
    fn stage(&self, found: &Found) -> Option<Box<dyn Installable>> {
        #[cfg(target_os = "macos")]
        {
            let feed = self.feed.as_ref()?;
            let (app, requirement) = crate::updater::self_updatable()?;
            let cache = update_cache()?;
            let url = feed.zip_url(&found.version);
            match crate::updater::stage(&url, &found.version, &app, &requirement, &cache) {
                Ok(staged) => Some(Box::new(staged)),
                Err(e) => {
                    tracing::warn!(error = %e, version = %found.version, "update_stage_failed");
                    None
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = found;
            None
        }
    }
}

#[cfg(target_os = "macos")]
impl Installable for crate::updater::Staged {
    fn version(&self) -> &str {
        &self.version
    }

    fn install(&self) -> Result<(), String> {
        crate::updater::install(self)
    }
}

/// Where a Mac build stages updates; `stage` empties it before each download.
fn update_cache() -> Option<std::path::PathBuf> {
    Some(std::env::home_dir()?.join("Library/Caches/tern"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn newer_compares_numbers_not_text() {
        // (running, latest tag, announced)
        let cases = [
            ("0.9.0", "v0.10.0", Some("0.10.0")),
            ("0.10.0", "v0.9.0", None),
            ("0.1.0", "v0.1.1", Some("0.1.1")),
            ("0.1.0", "v0.1.0", None),
            ("0.2.9", "1.0.0", Some("1.0.0")),
            ("1.9.9", "v1.10.0", Some("1.10.0")),
            ("1.2.3", "v1.2.3+build5", None),
        ];
        for (running, tag, want) in cases {
            assert_eq!(newer(running, tag).as_deref(), want, "{running} vs {tag}");
        }
    }

    #[test]
    fn prereleases_and_junk_are_ignored() {
        for tag in [
            "v0.3.0-rc.1",
            "0.3.0-beta",
            "v0.3",
            "v0.3.0.1",
            "nightly",
            "",
        ] {
            assert_eq!(newer("0.1.0", tag), None, "{tag}");
        }
    }

    #[test]
    fn the_check_runs_at_most_daily() {
        let now = 10 * INTERVAL_SECS;
        assert!(due(None, now));
        assert!(!due(Some(now - 60), now));
        assert!(!due(Some(now - INTERVAL_SECS + 1), now));
        assert!(due(Some(now - INTERVAL_SECS), now));
        // The clock moved back past the stamp.
        assert!(due(Some(now + 5), now));
    }

    #[test]
    fn the_stamp_file_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(last_check(dir.path()), None);
        write_stamp(dir.path(), 1_760_000_000);
        assert_eq!(last_check(dir.path()), Some(1_760_000_000));
    }

    #[test]
    fn this_build_knows_its_github_repository() {
        // Without `repository` in the app crate's manifest the feed is None and the daily
        // check silently never runs (0.2.0 and 0.3.0 shipped that way).
        let repository = env!("CARGO_PKG_REPOSITORY");
        assert!(
            Feed::github(repository).is_some(),
            "no GitHub feed from CARGO_PKG_REPOSITORY = {repository:?}"
        );
    }

    #[test]
    fn releases_come_from_this_build_s_repository_or_a_test_feed() {
        let github = Feed::github("https://github.com/someone/tern").unwrap();
        assert_eq!(
            github.latest(),
            "https://api.github.com/repos/someone/tern/releases/latest"
        );
        assert_eq!(
            github.zip_url("0.2.1"),
            "https://github.com/someone/tern/releases/download/v0.2.1/tern-0.2.1-macos-arm64.zip"
        );
        assert!(!github.is_custom());
        assert!(Feed::github("https://example.com/tern").is_none());
        let local = Feed::custom("http://127.0.0.1:8123/");
        assert_eq!(local.latest(), "http://127.0.0.1:8123/latest");
        assert_eq!(
            local.zip_url("0.2.1"),
            "http://127.0.0.1:8123/tern-0.2.1-macos-arm64.zip"
        );
        assert!(local.is_custom());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "update_feed_tests.rs"]
mod feed_tests;
