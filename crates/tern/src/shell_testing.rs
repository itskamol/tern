//! The main window in a test window: `Shell` opened on a configuration folder the test passes
//! in, with the app-wide pieces it expects installed over that same folder. Tests for the
//! window's behaviour start here instead of rebuilding `Shell` by hand.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, TestApp, Window, WindowHandle};
use tern_ssh::ConnectSpec;

use super::{Outside, Shell, open_main_window_with};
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
        Self::open_over(
            dir,
            updates,
            false,
            Arc::new(MemoryStore::default()),
            Self::outside(dir),
        )
    }

    /// Like [`Self::open`], with `read_address` reading a name that is no Saved connection's,
    /// the last run's Tabs included.
    pub fn open_reading(
        dir: &Path,
        read_address: fn(&str) -> tern_ssh::Result<ConnectSpec>,
    ) -> Self {
        let outside = Outside {
            read_address,
            ..Self::outside(dir)
        };
        Self::open_over(
            dir,
            Fake::without_daily_check(),
            false,
            Arc::new(MemoryStore::default()),
            outside,
        )
    }

    /// What the window reads outside `dir`, put inside it: a typed address is read without the
    /// person's SSH config, a log the person starts goes in `dir/sessions` and every server is
    /// looked up in `dir/known_hosts`.
    pub(crate) fn outside(dir: &Path) -> Outside {
        Outside {
            read_address: ConnectSpec::parse_without_config,
            session_logs: Some(dir.join("sessions")),
            known_hosts: Some(dir.join("known_hosts")),
        }
    }

    /// [`Self::open`] with the Keychain opt-in `keychain` and the keeper over `store`, so a test
    /// can count what is read from it.
    pub fn open_with_keeper(dir: &Path, keychain: bool, store: Arc<dyn CredentialStore>) -> Self {
        Self::open_over(
            dir,
            Fake::without_daily_check(),
            keychain,
            store,
            Self::outside(dir),
        )
    }

    fn open_over(
        dir: &Path,
        updates: Arc<Fake>,
        keychain: bool,
        store: Arc<dyn CredentialStore>,
        outside: Outside,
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
            open_main_window_with(
                cx,
                Some(dir.to_path_buf()),
                Box::new(DiskTabs::new(Some(dir.to_path_buf()))),
                outside,
            )
            .unwrap()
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
    /// things on the screen asked to be drawn again at once (a fade, a dot that breathes), none
    /// for a screen that stays as it is. A window's first frame asks for one more on its own, so
    /// a test of a still screen draws once before it counts.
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

    /// Types `text` a character at a time, each a keystroke that produces it: `c->c` is the key
    /// `c` and the character it types. For a hyphen that reads `-->-`, which gpui parses as the
    /// key `-` with no character (its parser splits on `-`, and an empty piece followed by another
    /// in a keystroke that ends with `-` is taken as the key `-`, the rest, `>-` included, dropped);
    /// `dispatch_keystroke` then fills the character in from the key, so the `-` is typed, as
    /// `web-01` in the host picker shows.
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

/// The spec a Session on `target` (`user@host[:port]`) dials, read without the SSH config.
pub(crate) fn spec(target: &str) -> ConnectSpec {
    ConnectSpec::parse_without_config(target).unwrap()
}
