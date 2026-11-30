//! A feed, a download and an install that touch nothing: tests script what the feed says and
//! count how often a download or an install is asked for.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::{Installable, Steps};
use crate::update_outcome::{Found, Trouble};

#[derive(Debug)]
pub(crate) struct Fake {
    release: Mutex<Result<Option<Found>, Trouble>>,
    installable: bool,
    checks: AtomicUsize,
    stages: AtomicUsize,
    installs: Arc<AtomicUsize>,
}

impl Fake {
    /// A feed with nothing newer, on a build that can install what it finds.
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            release: Mutex::new(Ok(None)),
            installable: true,
            checks: AtomicUsize::new(0),
            stages: AtomicUsize::new(0),
            installs: Arc::default(),
        })
    }

    /// Like [`Self::new`], on a build that can only offer the release page.
    pub fn not_installable() -> Arc<Self> {
        Arc::new(Self {
            installable: false,
            ..Arc::into_inner(Self::new()).unwrap()
        })
    }

    pub fn offer(&self, version: &str) {
        self.say(Ok(Some(Found {
            version: version.to_owned(),
            url: format!("https://github.com/x/tern/releases/tag/v{version}"),
        })));
    }

    pub fn say(&self, answer: Result<Option<Found>, Trouble>) {
        *self.release.lock().unwrap() = answer;
    }

    pub fn checks(&self) -> usize {
        self.checks.load(Ordering::SeqCst)
    }

    pub fn stages(&self) -> usize {
        self.stages.load(Ordering::SeqCst)
    }

    pub fn installs(&self) -> usize {
        self.installs.load(Ordering::SeqCst)
    }
}

#[derive(Debug)]
struct Downloaded {
    version: String,
    installs: Arc<AtomicUsize>,
}

impl Installable for Downloaded {
    fn version(&self) -> &str {
        &self.version
    }

    fn install(&self) -> Result<(), String> {
        self.installs.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

impl Steps for Fake {
    fn has_feed(&self) -> bool {
        true
    }

    fn check(&self) -> Result<Option<Found>, Trouble> {
        self.checks.fetch_add(1, Ordering::SeqCst);
        self.release.lock().unwrap().clone()
    }

    fn stage(&self, found: &Found) -> Option<Box<dyn Installable>> {
        self.stages.fetch_add(1, Ordering::SeqCst);
        self.installable.then(|| {
            Box::new(Downloaded {
                version: found.version.clone(),
                installs: self.installs.clone(),
            }) as Box<dyn Installable>
        })
    }
}
