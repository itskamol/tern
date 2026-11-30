//! The file watcher of automatic sync: every [`POLL`] it reads and hashes the synced files, but
//! only while automatic sync is on and has somewhere to sync to. Idle means idle: with it off
//! no timer runs and no file is read.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Task};
use tern_sync::bundle::Snapshot;

/// How often the synced files are looked at for changes.
pub(super) const POLL: Duration = Duration::from_secs(2);

/// Whether the watcher should run. `earlier_sync` is asked only when it can decide: it reads a
/// file.
pub(super) fn wanted(auto: bool, has_remote: bool, earlier_sync: impl FnOnce() -> bool) -> bool {
    auto && (has_remote || earlier_sync())
}

/// The running watcher, if any. Dropping it stops the timer.
#[derive(Default)]
pub(super) struct Watcher {
    task: Option<Task<()>>,
}

impl Watcher {
    /// Whether the timer is running.
    #[cfg(test)]
    pub(super) fn running(&self) -> bool {
        self.task.is_some()
    }

    /// Starts the watcher when `wanted` and not running, stops it when not. `read` looks at the
    /// files (off the UI thread); `look` gets what it found.
    pub(super) fn set<T: 'static>(
        &mut self,
        wanted: bool,
        read: impl Fn() -> Option<Snapshot> + Send + Sync + 'static,
        look: impl Fn(&mut T, &Snapshot, &mut Context<T>) + 'static,
        cx: &mut Context<T>,
    ) {
        if !wanted {
            self.task = None;
            return;
        }
        if self.task.is_some() {
            return;
        }
        let read = Arc::new(read);
        self.task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let read = Arc::clone(&read);
                let snap = cx.background_executor().spawn(async move { read() }).await;
                if let Some(snap) = snap
                    && this.update(cx, |s, cx| look(s, &snap, cx)).is_err()
                {
                    break;
                }
            }
        }));
    }
}

#[cfg(test)]
#[path = "sync_watch_tests.rs"]
mod tests;
