//! Settings → Sync: keep tern's connections, settings, shortcuts and vault the same on every
//! Mac through a private GitHub gist (see `tern-sync`). The vault file travels as it is; the
//! rest is sealed with the vault passphrase first, so GitHub only ever holds ciphertext.
//!
//! This is the page: its text fields, drawing what the app-owned [`SyncModule`] holds (running,
//! the open question, the status), and the window's side of a sync (what it owns of what a sync
//! changed). The sync itself is the module's.

use crate::theme::surface::{Status, Surface, Text};

use crate::hover::Accessible as _;

use gpui::InteractiveElement as _;
use gpui::prelude::FluentBuilder;
use gpui::{
    AppContext, Context, Entity, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};
use tern_sync::{Plan, TokenSource};

use super::Shell;
use crate::keeper::Keeper;
use crate::settings_widgets as w;
use crate::sync_module::{Side, SyncEvent, SyncModule};
use crate::text_input::TextInput;

pub(super) struct SyncUi {
    repo_input: Entity<TextInput>,
    token_input: Entity<TextInput>,
    pass_input: Entity<TextInput>,
    token_source: Option<TokenSource>,
    _repaint: Vec<Subscription>,
}

/// What a conflict asks, above the page.
fn conflict_text(ask: &crate::sync_module::Ask) -> &'static str {
    if ask.whole {
        "This Mac and the remote both changed since the last sync. Choose which one to keep."
    } else {
        "Both sides changed these items. Choose which copy to keep for each."
    }
}

fn item_label(name: &str) -> &'static str {
    match name {
        "hosts.json" => "Connections",
        "settings.json" => "Settings",
        "keymap.json" => "Shortcuts",
        "snippets.json" => "Snippets",
        _ => "Vault",
    }
}

impl Shell {
    /// Builds the page state the first time Sync is opened and checks for a token off the UI
    /// thread (`gh auth token` is a process).
    pub(super) fn ensure_sync_ui(&mut self, cx: &mut Context<Self>) {
        if self.sync_ui.is_some() {
            return;
        }
        let t = self.theme;
        let colors = t.input_colors_on(crate::theme::Surface::CARD_FIELD);
        let token_input =
            cx.new(|cx| TextInput::new("ghp_… with the gist scope", true, colors, cx));
        let pass_input = cx.new(|cx| TextInput::new("Vault passphrase", true, colors, cx));
        let current = self.settings.sync_remote.clone().unwrap_or_default();
        let repo_input = cx.new(|cx| {
            let mut i = TextInput::new("git@github.com:you/tern-sync.git", false, colors, cx);
            i.set_text(current, cx);
            i
        });
        let repaint = vec![
            cx.observe(&repo_input, |_, _, cx| cx.notify()),
            cx.observe(&token_input, |_, _, cx| cx.notify()),
            cx.observe(&pass_input, |_, _, cx| cx.notify()),
        ];
        self.sync_ui = Some(SyncUi {
            repo_input,
            token_input,
            pass_input,
            token_source: None,
            _repaint: repaint,
        });
        self.refresh_token_source(cx);
    }

    fn refresh_token_source(&mut self, cx: &mut Context<Self>) {
        let work = cx.background_spawn(async { tern_sync::token().ok().map(|(_, s)| s) });
        cx.spawn(async move |this, cx| {
            let source = work.await;
            let _ = this.update(cx, |s, cx| {
                if let Some(ui) = s.sync_ui.as_mut() {
                    ui.token_source = source;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_token(&mut self, cx: &mut Context<Self>) {
        let Some(ui) = self.sync_ui.as_mut() else {
            return;
        };
        let token = ui.token_input.read(cx).text().to_owned();
        let saved = tern_sync::save_token(&token);
        ui.token_input.update(cx, |i, cx| i.set_text("", cx));
        match saved {
            Ok(()) => self.activity("GitHub token saved", cx),
            Err(e) => self.alert_failed(e.to_string(), cx),
        }
        self.refresh_token_source(cx);
    }

    fn save_repo(&mut self, cx: &mut Context<Self>) {
        let Some(ui) = &self.sync_ui else {
            return;
        };
        let url = ui.repo_input.read(cx).text().trim().to_owned();
        let value = (!url.is_empty()).then_some(url);
        self.update_settings(|s| s.sync_remote = value.clone(), cx);
        self.activity(
            match value {
                Some(_) => "Syncing through your git repository",
                None => "Syncing through a GitHub gist",
            },
            cx,
        );
    }

    /// `gh repo create tern-sync --private`, then uses its SSH URL.
    fn create_repo(&mut self, cx: &mut Context<Self>) {
        let work = cx.background_spawn(async { tern_sync::create_github_repo() });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |s, cx| match result {
                Ok(url) => {
                    if let Some(ui) = &s.sync_ui {
                        ui.repo_input
                            .update(cx, |i, cx| i.set_text(url.clone(), cx));
                    }
                    s.update_settings(|st| st.sync_remote = Some(url.clone()), cx);
                    s.activity(format!("Private repo ready: {url}"), cx);
                }
                Err(e) => s.alert_failed(e.to_string(), cx),
            });
        })
        .detach();
    }

    fn forget_token(&mut self, cx: &mut Context<Self>) {
        match tern_sync::forget_token() {
            Ok(()) => self.activity("GitHub token removed", cx),
            Err(e) => self.alert_failed(e.to_string(), cx),
        }
        self.refresh_token_source(cx);
    }

    /// The passphrase typed on the page; empty when none, or when the page was never opened.
    fn typed_passphrase(&self, cx: &Context<Self>) -> String {
        self.sync_ui
            .as_ref()
            .map(|ui| ui.pass_input.read(cx).text().to_owned())
            .unwrap_or_default()
    }

    /// Syncs at the person's asking.
    fn sync_now(&mut self, cx: &mut Context<Self>) {
        let passphrase = self.typed_passphrase(cx);
        SyncModule::global(cx).update(cx, |m, cx| m.sync_now(&passphrase, cx));
    }

    /// Answers a whole-bundle conflict: Push keeps this Mac, Pull takes the remote's copy.
    fn use_side(&mut self, plan: Plan, cx: &mut Context<Self>) {
        let passphrase = self.typed_passphrase(cx);
        SyncModule::global(cx).update(cx, |m, cx| m.use_side(plan, &passphrase, cx));
    }

    /// Answers one conflicted item; the module runs the sync again once every item has one.
    fn choose(&mut self, item: &str, side: Side, cx: &mut Context<Self>) {
        let passphrase = self.typed_passphrase(cx);
        SyncModule::global(cx).update(cx, |m, cx| m.choose(item, side, &passphrase, cx));
    }

    /// Joins the app-owned sync module: repaints with it, hears what a sync changed and tells it
    /// the settings it needs. Called once, when the window opens. Closing the window leaves the
    /// module as it is: it keeps the schedule with the values it was last told.
    pub(super) fn join_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let module = SyncModule::global(cx);
        cx.observe(&module, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(
            &module,
            window,
            |s, _, event: &SyncEvent, window, cx| match event {
                SyncEvent::Changed => s.reload_synced(cx),
                SyncEvent::Ended { ok } => s.sync_ended(*ok, window, cx),
            },
        )
        .detach();
        cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                SyncModule::global(cx).update(cx, |m, cx| m.window_came_forward(cx));
            }
        })
        .detach();
        self.tell_sync(cx);
    }

    /// Tells the module the sync settings this window owns.
    pub(super) fn tell_sync(&self, cx: &mut Context<Self>) {
        let (auto, remote) = (self.settings.sync_auto, self.settings.sync_remote.clone());
        SyncModule::global(cx).update(cx, |m, cx| m.configure(auto, remote, cx));
    }

    /// A sync the person started has ended.
    fn sync_ended(&mut self, ok: bool, window: &mut Window, cx: &mut Context<Self>) {
        // The passphrase field may now be hidden; a hidden field must not keep focus, or Escape
        // and every shortcut go nowhere.
        window.focus(&self.focus, cx);
        if ok && let Some(ui) = &self.sync_ui {
            ui.pass_input.update(cx, |i, cx| i.set_text("", cx));
        }
    }

    /// After a pull: what the window owns of it, the settings and the snippets, is re-read and
    /// applied. The module has already reloaded the shortcuts and the catalog, which tells its
    /// subscribers if the hosts changed.
    pub(super) fn reload_synced(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.config_dir.clone() else {
            return;
        };
        let old = std::mem::replace(&mut self.settings, crate::settings::Settings::load(&dir));
        self.reapply(old.reapply(&self.settings), cx);
        self.snippets.reload(&dir);
        self.tell_sync(cx);
        self.tell_daily_check(cx);
        self.tell_lock_rule(cx);
    }

    pub(super) fn sync_page(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme;
        let Some(ui) = &self.sync_ui else {
            return w::page_column().child(w::page_header(&t, "Sync"));
        };
        let (busy, status, ask) = {
            let sync = SyncModule::global(cx).read(cx);
            (
                sync.busy(),
                sync.state().sentence().map(std::borrow::Cow::into_owned),
                sync.ask().cloned(),
            )
        };
        let account = match ui.token_source {
            Some(TokenSource::GhCli) => "Using the GitHub CLI's sign-in (gh)",
            Some(TokenSource::Keychain) => "Token saved in the macOS Keychain",
            None => "Not connected",
        };
        let mut github = w::card(&t).child(w::row(
            &t,
            true,
            "GitHub",
            Some(account.into()),
            match ui.token_source {
                Some(TokenSource::Keychain) => w::button(&t, "sync-forget", "Forget token")
                    .on_click(cx.listener(|s, _, _, cx| s.forget_token(cx)))
                    .into_any_element(),
                _ => div().into_any_element(),
            },
        ));
        if ui.token_source != Some(TokenSource::Keychain) {
            github = github.child(w::row(
                &t,
                false,
                "Personal access token",
                Some("Optional when gh is signed in. Needs only the gist scope.".into()),
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(field(&ui.token_input, &t))
                    .child(
                        w::button(&t, "sync-save-token", "Save")
                            .on_click(cx.listener(|s, _, _, cx| s.save_token(cx))),
                    ),
            ));
        }
        let needs_pass = Keeper::len(cx).is_none();
        let mut sync = w::card(&t);
        if needs_pass {
            sync = sync.child(w::row(
                &t,
                true,
                "Vault passphrase",
                Some(if Keeper::exists(cx) {
                    "Unlocks this Mac's vault for the sync".into()
                } else {
                    "No vault here yet: GitHub's passphrase, or a new one to start".into()
                }),
                field(&ui.pass_input, &t),
            ));
        }
        let label = if busy { "Syncing…" } else { "Sync now" };
        sync = sync.child(w::row(
            &t,
            !needs_pass,
            "Sync now",
            Some(
                "Connections, settings, shortcuts and the vault, encrypted before they leave"
                    .into(),
            ),
            w::button(&t, "sync-now", label).on_click(cx.listener(|s, _, _, cx| s.sync_now(cx))),
        ));
        sync = sync
            .child(w::row(
                &t,
                false,
                "Sync automatically",
                Some(
                    "At launch and 5 seconds after a change to connections, settings, shortcuts \
                     or the vault"
                        .into(),
                ),
                div()
                    .id("toggle-sync-auto")
                    .switch("Sync automatically", self.settings.sync_auto)
                    .cursor_pointer()
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.update_settings(|st| st.sync_auto = !st.sync_auto, cx);
                    }))
                    .child(w::toggle(&t, self.settings.sync_auto, "sync-auto")),
            ))
            .when_some(status, |c, status| {
                c.child(w::row(&t, false, "Status", Some(status.into()), div()))
            });
        if let Some(ask) = &ask {
            if ask.whole {
                sync = sync.child(w::row(
                    &t,
                    false,
                    "Resolve",
                    Some(
                        "Keep this Mac uploads it over the remote's; Use remote replaces this Mac's"
                            .into(),
                    ),
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(
                            w::button(&t, "sync-keep-mac", "Keep this Mac").on_click(
                                cx.listener(|s, _, _, cx| s.use_side(Plan::Push, cx)),
                            ),
                        )
                        .child(
                            w::button(&t, "sync-use-github", "Use remote").on_click(
                                cx.listener(|s, _, _, cx| s.use_side(Plan::Pull, cx)),
                            ),
                        ),
                ));
            } else {
                for name in &ask.items {
                    let picked = ask.choices.get(name).copied();
                    let (keep, take) = (name.clone(), name.clone());
                    let mark = |side| if picked == Some(side) { " ✓" } else { "" };
                    sync =
                        sync.child(w::row(
                            &t,
                            false,
                            item_label(name),
                            Some("Changed on this Mac and on the remote".into()),
                            div()
                                .flex()
                                .gap(px(6.))
                                .child(
                                    w::button(
                                        &t,
                                        SharedString::from(format!("sync-keep-{name}")),
                                        format!("Keep this Mac{}", mark(Side::Mac)),
                                    )
                                    .on_click(cx.listener(
                                        move |s, _, _, cx| s.choose(&keep, Side::Mac, cx),
                                    )),
                                )
                                .child(
                                    w::button(
                                        &t,
                                        SharedString::from(format!("sync-use-{name}")),
                                        format!("Use remote{}", mark(Side::Remote)),
                                    )
                                    .on_click(cx.listener(
                                        move |s, _, _, cx| s.choose(&take, Side::Remote, cx),
                                    )),
                                ),
                        ));
                }
            }
        }
        w::page_column()
            .child(w::page_header(&t, "Sync"))
            .child(w::page_subtitle(
                &t,
                if self.settings.sync_remote.is_some() {
                    "Your own private git repository. It stores only encrypted data."
                } else {
                    "One private gist on your GitHub account. GitHub stores only encrypted data."
                },
            ))
            .when_some(ask.as_ref().map(conflict_text), |el, text| {
                el.child(
                    w::page_subtitle(&t, SharedString::from(text))
                        .text_color(t.text_on(Text::Plain(Status::Danger), Surface::WINDOW)),
                )
            })
            .child(w::section(
                &t,
                "Repository",
                w::card(&t)
                    .child(w::row(
                        &t,
                        true,
                        "Git remote",
                        Some(match &self.settings.sync_remote {
                            Some(_) => "Synced with your own git and its SSH keys".into(),
                            None => "Empty: a private GitHub gist is used instead".into(),
                        }),
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(field(&ui.repo_input, &t))
                            .child(
                                w::button(&t, "sync-save-repo", "Save")
                                    .on_click(cx.listener(|s, _, _, cx| s.save_repo(cx))),
                            ),
                    ))
                    .child(w::row(
                        &t,
                        false,
                        "Create a private repo on GitHub",
                        Some("Runs gh repo create tern-sync --private".into()),
                        w::button(&t, "sync-create-repo", "Create")
                            .on_click(cx.listener(|s, _, _, cx| s.create_repo(cx))),
                    )),
            ))
            .when(self.settings.sync_remote.is_none(), |el| {
                el.child(w::section(&t, "Account", github))
            })
            .child(w::section(&t, "Sync", sync))
    }
}

fn field(input: &Entity<TextInput>, t: &crate::theme::Theme) -> impl IntoElement + use<> {
    div()
        .w(px(240.))
        .h(px(30.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(t.border)
        .bg(t.row_hover)
        .overflow_hidden()
        .text_sm()
        .child(input.clone())
}
