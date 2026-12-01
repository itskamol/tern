//! The main window in a test window: `Shell` opened on a configuration folder the test passes
//! in, with the app-wide pieces it expects installed over that same folder. Tests for the
//! window's behaviour start here instead of rebuilding `Shell` by hand.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, TestApp, Window, WindowHandle};

use super::{Shell, open_main_window_in};
use crate::activity_log::ActivityLog;
use crate::agents::attention::{AgentAttention, AttentionCue};
use crate::agents::coordinator::AgentCoordinator;
use crate::decision_center::DecisionCenter;
use crate::keeper::Keeper;
use crate::keeper_store::{CredentialStore, MemoryStore};
use crate::keymap::Keymap;
use crate::platform::SshRuntime;
use crate::saved_connections::SavedConnections;
use crate::sync_module::SyncModule;
use crate::tabs_store::DiskTabs;
use crate::updates::Updates;
use crate::updates::fake::Fake;

#[derive(Debug)]
struct Silent;

impl AgentAttention for Silent {
    fn is_app_active(&self) -> bool {
        true
    }
    fn alert_background(&self, _: &AttentionCue) {}
}

/// An open main window on `dir`, and the test app that runs it.
pub(crate) struct TestShell {
    app: TestApp,
    window: WindowHandle<Shell>,
    /// What the update feed says and how often the window asked for a download or an install.
    pub updates: Arc<Fake>,
}

impl TestShell {
    /// Opens the main window with `dir` as its configuration folder, tabs kept in `dir` too, and
    /// the keeper over an in-memory credential store: no test reaches the real Keychain.
    /// The update feed is not asked on its own: a test asks for a check when it wants one.
    pub fn open(dir: &Path) -> Self {
        Self::open_with(dir, Fake::without_daily_check())
    }

    /// Like [`Self::open`], over the update feed `updates` (a daily check that runs, say).
    pub fn open_with(dir: &Path, updates: Arc<Fake>) -> Self {
        Self::open_over(dir, updates, false, Arc::new(MemoryStore::default()))
    }

    /// [`Self::open`] with the Keychain opt-in `keychain` and the keeper over `store`, so a test
    /// can count what is read from it.
    pub fn open_with_keeper(dir: &Path, keychain: bool, store: Arc<dyn CredentialStore>) -> Self {
        Self::open_over(dir, Fake::without_daily_check(), keychain, store)
    }

    fn open_over(
        dir: &Path,
        updates: Arc<Fake>,
        keychain: bool,
        store: Arc<dyn CredentialStore>,
    ) -> Self {
        let mut app = TestApp::new();
        let window = app.update(|cx| {
            SshRuntime::install(cx).unwrap();
            cx.set_global(Keymap::load(dir));
            Keeper::install_at_with_store(dir.join("vault.age"), keychain, store, cx);
            ActivityLog::install(cx);
            Updates::install_with(Some(dir.to_path_buf()), updates.clone(), cx);
            SavedConnections::install(Some(dir.to_path_buf()), cx);
            SyncModule::install(Some(dir.to_path_buf()), cx);
            super::route_vault_transitions(cx);
            let decisions = DecisionCenter::install(cx);
            AgentCoordinator::install_for_test(
                dir.to_path_buf(),
                None,
                decisions,
                Arc::new(Silent),
                false,
                cx,
            );
            let window = open_main_window_in(
                cx,
                Some(dir.to_path_buf()),
                Box::new(DiskTabs::new(Some(dir.to_path_buf()))),
            )
            .unwrap();
            // A log the person starts goes in the test's folder, not the real log directory,
            // and a typed address is read without the person's SSH config.
            window
                .update(cx, |s, _, _| {
                    s.session_logs = Some(dir.join("sessions"));
                    s.read_address = address;
                })
                .unwrap();
            window
        });
        app.run_until_parked();
        Self {
            app,
            window,
            updates,
        }
    }

    /// tern quits: the quit handlers run and the windows are gone.
    pub fn quit(&mut self) {
        self.app.update(|cx| cx.shutdown());
    }

    /// Time goes by on the app's timers.
    pub fn advance_clock(&mut self, by: std::time::Duration) {
        self.app.advance_clock(by);
        self.app.run_until_parked();
    }

    /// Draws one frame so the window's rendered dispatch tree reflects its action handlers.
    pub fn draw(&mut self) {
        let handle: gpui::AnyWindowHandle = self.window.into();
        self.app.update(|cx| {
            cx.update_window(handle, |_, window, cx| {
                window.draw(cx).clear(cx);
            })
            .unwrap();
        });
        self.app.run_until_parked();
    }

    /// The window's content is made `size`, as dragging its edge does.
    pub fn resize(&mut self, size: gpui::Size<gpui::Pixels>) {
        let handle: gpui::AnyWindowHandle = self.window.into();
        self.app.update(|cx| {
            cx.update_window(handle, |_, window, cx| {
                window.resize(size);
                window.bounds_changed(cx);
            })
            .unwrap();
        });
        self.app.run_until_parked();
    }

    /// Draws a frame and says how many animation frames the window asks for next: how many
    /// things on the screen are in motion. Nothing is asked for while the screen is still.
    pub fn frames_asked(&mut self) -> usize {
        let handle: gpui::AnyWindowHandle = self.window.into();
        let asked = self.app.update(|cx| {
            cx.update_window(handle, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.simulate_next_frame(cx)
            })
            .unwrap()
        });
        self.app.run_until_parked();
        asked
    }

    /// The Session of the Active tab's Focused pane.
    pub fn active_session(&self) -> gpui::Entity<crate::session::Session> {
        self.read(|s, _| s.tabs.active_tab().unwrap().session().unwrap().clone())
    }

    pub fn update<R>(
        &mut self,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
    ) -> R {
        let out = self.app.update(|cx| self.window.update(cx, f).unwrap());
        self.app.run_until_parked();
        out
    }

    pub fn read<R>(&self, f: impl FnOnce(&Shell, &App) -> R) -> R {
        self.app.read(|cx| f(self.window.read(cx).unwrap(), cx))
    }

    pub fn dispatch_keystroke(&mut self, keystroke: &str) {
        let keystroke = gpui::Keystroke::parse(keystroke).unwrap();
        let window: gpui::AnyWindowHandle = self.window.into();
        self.app.update(|cx| {
            cx.update_window(window, |_, window, cx| {
                window.dispatch_keystroke(keystroke, cx);
            })
            .unwrap();
        });
        self.app.run_until_parked();
    }

    /// Types `text` a character at a time, each a keystroke that produces it.
    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.dispatch_keystroke(&format!("{c}->{c}"));
        }
    }

    pub fn dispatch_event(&mut self, event: gpui::PlatformInput) {
        let window = self.window;
        self.app.update(|cx| {
            cx.update_window(window.into(), |_, window, cx| {
                window.dispatch_event(event, cx);
            })
            .unwrap();
        });
        self.app.run_until_parked();
    }
}

/// `user@host:port` read as `ConnectSpec::parse` reads it when no `~/.ssh/config` names the
/// host (the user and the port may be left out), and never reading the config: what a
/// `TestShell` reads a typed address with.
pub(crate) fn address(target: &str) -> tern_ssh::Result<tern_ssh::ConnectSpec> {
    let (user, rest) = match target.split_once('@') {
        Some((user, rest)) => (Some(user.to_owned()), rest),
        None => (None, target),
    };
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) => (
            host,
            port.parse()
                .map_err(|_| tern_ssh::Error::InvalidPort(port.to_owned()))?,
        ),
        None => (rest, 22),
    };
    if host.is_empty() {
        return Err(tern_ssh::Error::InvalidTarget(target.to_owned()));
    }
    tern_ssh::ConnectSpec::from_host_entry(&tern_ssh::HostEntry {
        alias: target.to_owned(),
        host_name: host.to_owned(),
        port,
        user,
        ..tern_ssh::HostEntry::default()
    })
}

/// The spec a Session on `target` (`user@host[:port]`) dials, read without the SSH config.
pub(crate) fn spec(target: &str) -> tern_ssh::ConnectSpec {
    address(target).unwrap()
}
