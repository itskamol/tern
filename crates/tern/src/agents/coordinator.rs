//! App-global coordinator for the local Agent broker, `agents.json`, per-Host in-memory Grants,
//! and the macOS menu bar item (ADR 0003, ADR 0004).
//!
//! Outlives the `Shell` window: closing the window drops `Shell` (freeing tabs and scrollback)
//! while `AgentCoordinator` keeps `agent.sock`, active Grants, and pending Decisions alive so
//! `tern mcp` and `tern exec` stay reachable without a hidden window.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Global};

use super::attention::{self, AgentAttention, AttentionCue};
use super::broker::{
    AgentOutcome, BrokerHandle, BrokerSnapshot, DEFAULT_DECISION_TIMEOUT, format_activity,
};
use super::grants::{Grant, GrantFingerprint, GrantStore};
use super::socket_path;
use super::store::{self, AgentConfig, StoreError};
use crate::activity_log::ActivityLog;
use crate::connections::Connection;
use crate::decision_center::DecisionCenter;
use crate::decisions::{DecisionPrompt, PendingDecision, QueueFull};
use crate::keeper::{Keeper, VaultTransition};
use crate::lock_on_sleep::Cause;
use crate::saved_connections::{CatalogChanged, SavedConnections};

/// Scope for unified Grant + pending-Decision invalidation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidateScope<'a> {
    All,
    Host(&'a str),
}

/// Counts cleared by one [`AgentCoordinator::invalidate`] call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InvalidationCount {
    pub grants: usize,
    pub decisions: usize,
}

/// Read-only view of coordinator state for Settings → Agents.
#[derive(Debug, Clone)]
pub struct AgentSnapshot {
    pub enabled: bool,
    pub paused: bool,
    pub bypass_permissions: bool,
    pub store_error: Option<String>,
    pub grants: Vec<Grant>,
}

/// UI notifications emitted by [`AgentCoordinator`] for any open `Shell` window.
#[derive(Debug, Clone)]
pub enum AgentEvent {
    AttentionNeeded(AttentionCue),
}

struct GlobalAgentCoordinator(Entity<AgentCoordinator>);
impl Global for GlobalAgentCoordinator {}

pub struct AgentCoordinator {
    dir: Option<PathBuf>,
    known_hosts: Option<PathBuf>,
    config: AgentConfig,
    /// Set when `agents.json` exists but cannot be read; saving is refused so it is not clobbered.
    store_error: Option<String>,
    /// Active in-memory per-Host Grants; never persisted to disk or `tern-sync`.
    grants: GrantStore,
    /// Wall-clock deadline for unanswered Agent Decisions (60 s in production).
    decision_timeout: Duration,
    decisions: Entity<DecisionCenter>,
    attention: Arc<dyn AgentAttention>,
    broker: Option<BrokerHandle>,
    startup_error: Option<String>,
    #[cfg(target_os = "macos")]
    install_menu: bool,
    #[cfg(target_os = "macos")]
    menu: Option<crate::agent_menu::AgentMenu>,
}

impl EventEmitter<AgentEvent> for AgentCoordinator {}

fn persist_config(
    dir: Option<&Path>,
    config: &AgentConfig,
    store_error: Option<&str>,
) -> Result<(), StoreError> {
    if let Some(err) = store_error {
        return Err(StoreError::Unreadable(err.to_owned()));
    }
    if let Some(dir) = dir {
        store::save(dir, config)?;
    }
    Ok(())
}

impl AgentCoordinator {
    /// Installs the single app-global [`AgentCoordinator`], loads `agents.json` and Saved
    /// connections, starts `agent.sock` (and the macOS menu bar item) if `enabled = true`, and
    /// wires app-quit cleanup and Vault-unlock wakeup.
    pub fn install(
        dir: Option<PathBuf>,
        decisions: Entity<DecisionCenter>,
        cx: &mut App,
    ) -> Entity<Self> {
        let entity = cx.new(move |cx| {
            let mut this = Self {
                dir,
                known_hosts: None,
                config: AgentConfig::default(),
                store_error: None,
                grants: GrantStore::default(),
                decision_timeout: DEFAULT_DECISION_TIMEOUT,
                decisions,
                attention: attention::default_attention(),
                broker: None,
                startup_error: None,
                #[cfg(target_os = "macos")]
                install_menu: true,
                #[cfg(target_os = "macos")]
                menu: None,
            };
            cx.on_app_quit(|coordinator: &mut Self, _| {
                coordinator.stop_broker();
                async {}
            })
            .detach();
            this.follow_saved_connections(cx);
            if let Some(dir_path) = this.dir.clone()
                && let Err(msg) = this.load_and_start(&dir_path, cx)
            {
                this.startup_error = Some(msg);
            }
            this
        });

        // One app-level Keeper subscription: unlocking the Vault wakes waiting Agent requests
        // even when no Shell window is open.
        if cx.has_global::<Keeper>() {
            let weak = entity.downgrade();
            Keeper::subscribe(cx, move |transition, cx| {
                if transition == VaultTransition::Unlocked && Keeper::len(cx).is_some() {
                    let _ = weak.update(cx, |c, cx| {
                        let woken = c
                            .decisions
                            .update(cx, |d, cx| d.resolve_agent_vault_unlocks(cx));
                        if woken > 0 {
                            tracing::info!(woken, "agent_vault_waits_unlocked");
                        }
                    });
                }
            });
        }

        cx.set_global(GlobalAgentCoordinator(entity.clone()));
        entity
    }

    #[must_use]
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalAgentCoordinator>().0.clone()
    }

    #[must_use]
    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalAgentCoordinator>()
            .map(|g| g.0.clone())
    }

    /// True on macOS when the local Agent broker is listening, so closing the terminal window
    /// drops `Shell` without quitting the app.
    #[must_use]
    pub fn stays_resident(cx: &App) -> bool {
        #[cfg(target_os = "macos")]
        {
            Self::try_global(cx).is_some_and(|c| c.read(cx).broker.is_some())
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = cx;
            false
        }
    }

    /// Returns any broker startup error captured during [`Self::install`] so the initial window
    /// can show an Alert once.
    pub fn take_startup_error(&mut self) -> Option<String> {
        self.startup_error.take()
    }

    #[must_use]
    pub fn snapshot(&self) -> AgentSnapshot {
        AgentSnapshot {
            enabled: self.config.enabled,
            paused: self.config.paused,
            bypass_permissions: self.config.bypass_permissions,
            store_error: self.store_error.clone(),
            grants: self.grants.active(),
        }
    }

    #[must_use]
    pub fn paused(&self) -> bool {
        self.config.paused
    }

    #[cfg(all(target_os = "macos", any(debug_assertions, feature = "dev-keys")))]
    pub fn replay_menu(&self, title: &str) {
        if let Some(menu) = &self.menu {
            menu.replay(title);
        }
    }

    fn stop_broker(&mut self) {
        self.broker = None;
        #[cfg(target_os = "macos")]
        {
            self.menu = None;
        }
    }

    #[cfg(target_os = "macos")]
    fn sync_menu(&mut self, cx: &mut Context<Self>) {
        if !self.install_menu {
            return;
        }
        if self.broker.is_some() {
            if self.menu.is_none() {
                self.menu = crate::agent_menu::AgentMenu::new(cx.entity().downgrade(), cx);
            }
            if let Some(menu) = &self.menu {
                menu.set_paused(self.config.paused);
            }
        } else {
            self.menu = None;
        }
    }

    fn load_and_start(&mut self, dir: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        match store::load(dir) {
            Ok(config) => {
                self.config = config;
                self.store_error = None;
                if self.config.enabled && self.broker.is_none() {
                    let sock = socket_path(dir);
                    match BrokerHandle::start(sock, cx.entity().downgrade(), cx) {
                        Ok(handle) => self.broker = Some(handle),
                        Err(e) => {
                            tracing::warn!(error = %e, "agent_broker_start_failed");
                            // Reflect the actual non-listening state in memory without clobbering
                            // `agents.json` so toggling Enable MCP retries binding cleanly.
                            self.config.enabled = false;
                            return Err(format!("Could not start local Agent broker: {e}"));
                        }
                    }
                }
                #[cfg(target_os = "macos")]
                self.sync_menu(cx);
                Ok(())
            }
            Err(e) => {
                tracing::warn!(error = %e, "agents_json_unreadable");
                self.store_error = Some(e.to_string());
                self.stop_broker();
                Ok(())
            }
        }
    }

    /// Single invalidation gate: revokes Grants AND cancels matching pending Agent approval and
    /// vault-unlock Decisions together, leaving clipboard Decisions untouched.
    pub fn invalidate(
        &mut self,
        scope: InvalidateScope<'_>,
        cx: &mut Context<Self>,
    ) -> InvalidationCount {
        let (grants, decisions) = match scope {
            InvalidateScope::All => (
                self.grants.revoke_all(),
                self.decisions.update(cx, |d, cx| d.cancel_agent_all(cx)),
            ),
            InvalidateScope::Host(host) => (
                usize::from(self.grants.revoke(host)),
                self.decisions
                    .update(cx, |d, cx| d.cancel_agent_for_host(host, cx)),
            ),
        };
        if grants > 0 || decisions > 0 {
            cx.notify();
        }
        InvalidationCount { grants, decisions }
    }

    /// Enables or disables local MCP Agent access. Binds `agent.sock` before persisting
    /// `enabled = true` and rolls back on failure; disabling stops the broker and invalidates
    /// all Grants and pending Agent Decisions.
    ///
    /// # Errors
    /// Returns a user-facing message if `agents.json` is unreadable, binding `agent.sock` fails,
    /// or saving `agents.json` fails.
    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let mut next = self.config.clone();
        next.enabled = enabled;
        if enabled {
            if let Some(err) = &self.store_error {
                return Err(StoreError::Unreadable(err.clone()).to_string());
            }
            if self.broker.is_none() {
                let Some(dir_path) = self.dir.as_deref() else {
                    return Err("settings directory is unavailable".to_owned());
                };
                let handle =
                    BrokerHandle::start(socket_path(dir_path), cx.entity().downgrade(), cx)
                        .map_err(|e| {
                            tracing::warn!(error = %e, "agent_broker_start_failed");
                            format!("Could not start local Agent broker: {e}")
                        })?;
                match persist_config(self.dir.as_deref(), &next, self.store_error.as_deref()) {
                    Ok(()) => {
                        self.config = next;
                        self.broker = Some(handle);
                    }
                    Err(e) => {
                        drop(handle);
                        return Err(e.to_string());
                    }
                }
            } else {
                persist_config(self.dir.as_deref(), &next, self.store_error.as_deref())
                    .map_err(|e| e.to_string())?;
                self.config = next;
            }
        } else {
            persist_config(self.dir.as_deref(), &next, self.store_error.as_deref())
                .map_err(|e| e.to_string())?;
            self.config = next;
            self.stop_broker();
            self.invalidate(InvalidateScope::All, cx);
        }
        #[cfg(target_os = "macos")]
        self.sync_menu(cx);
        cx.notify();
        Ok(())
    }

    /// Toggles the `Pause agents` kill switch and persists `paused` in `agents.json`.
    /// Pausing immediately clears all Grants and pending Agent Decisions.
    ///
    /// # Errors
    /// Returns [`StoreError`] if `agents.json` is unreadable or cannot be saved.
    pub fn set_paused(&mut self, paused: bool, cx: &mut Context<Self>) -> Result<(), StoreError> {
        let mut next = self.config.clone();
        next.paused = paused;
        persist_config(self.dir.as_deref(), &next, self.store_error.as_deref())?;
        self.config = next;
        #[cfg(target_os = "macos")]
        self.sync_menu(cx);
        if paused {
            let count = self.invalidate(InvalidateScope::All, cx);
            tracing::info!(
                grants = count.grants,
                decisions = count.decisions,
                "agents_paused"
            );
        } else {
            tracing::info!("agents_resumed");
        }
        cx.notify();
        Ok(())
    }

    /// Toggles local-only approval bypass (`bypass_permissions` in `agents.json`) so Agents can
    /// run commands on Saved connections without approval Decisions, including after sleep or
    /// screen lock. `Pause agents` still blocks all requests.
    ///
    /// # Errors
    /// Returns [`StoreError`] if `agents.json` is unreadable or cannot be saved.
    pub fn set_bypass_permissions(
        &mut self,
        bypass: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), StoreError> {
        let mut next = self.config.clone();
        next.bypass_permissions = bypass;
        persist_config(self.dir.as_deref(), &next, self.store_error.as_deref())?;
        self.config = next;
        tracing::info!(bypass, "agent_bypass_permissions_changed");
        cx.notify();
        Ok(())
    }

    /// Clears all active Grants and pending Agent Decisions.
    pub fn revoke_all(&mut self, cx: &mut Context<Self>) -> InvalidationCount {
        let count = self.invalidate(InvalidateScope::All, cx);
        if count.grants > 0 || count.decisions > 0 {
            tracing::info!(
                grants = count.grants,
                decisions = count.decisions,
                "agent_grants_revoked"
            );
        }
        count
    }

    /// Revokes one host's Grant and cancels any pending Agent Decisions for it.
    pub fn revoke_grant(&mut self, host: &str, cx: &mut Context<Self>) -> InvalidationCount {
        let count = self.invalidate(InvalidateScope::Host(host), cx);
        if count.grants > 0 || count.decisions > 0 {
            tracing::info!(
                host,
                grants = count.grants,
                decisions = count.decisions,
                "agent_grant_revoked"
            );
        }
        count
    }

    /// Unconditionally invalidates all Grants and pending Agent Decisions on sleep, screen lock,
    /// or user session switch.
    pub fn on_sleep_or_lock(&mut self, cause: Cause, cx: &mut Context<Self>) -> InvalidationCount {
        let count = self.invalidate(InvalidateScope::All, cx);
        if count.grants > 0 || count.decisions > 0 {
            tracing::info!(
                ?cause,
                grants = count.grants,
                decisions = count.decisions,
                "agent_grants_cleared_on_lock"
            );
        }
        count
    }

    /// Hears the Saved connections, so a Host that changes in any way (the form, a drag, an
    /// import, Undo or Redo, a sync), with or without a window, is checked here.
    fn follow_saved_connections(&self, cx: &mut Context<Self>) {
        let saved = SavedConnections::global(cx);
        cx.subscribe(&saved, |this, _, changed: &CatalogChanged, cx| {
            this.on_connections_changed(&changed.before, cx);
        })
        .detach();
    }

    /// Invalidates every edited, renamed, deleted, or transitively changed (`ProxyJump`) host
    /// since `before`, comparing with the Saved connections as they are now: revoking both Grants
    /// AND pending Agent Decisions for each affected host.
    fn on_connections_changed(&mut self, before: &[Connection], cx: &mut Context<Self>) {
        let next = Rc::clone(SavedConnections::global(cx).read(cx).list());
        let mut affected: Vec<String> = Vec::new();
        for old in before {
            let old_fp = GrantFingerprint::for_connection(old, before);
            let unchanged = next
                .iter()
                .find(|c| c.name == old.name)
                .is_some_and(|new| GrantFingerprint::for_connection(new, &next) == old_fp);
            if !unchanged && !affected.contains(&old.name) {
                affected.push(old.name.clone());
            }
        }
        for grant in self.grants.active() {
            if !next.iter().any(|c| c.name == grant.host) && !affected.contains(&grant.host) {
                affected.push(grant.host);
            }
        }
        let mut removed_grants = 0;
        let mut cancelled_decisions = 0;
        for host in &affected {
            let count = self.invalidate(InvalidateScope::Host(host), cx);
            removed_grants += count.grants;
            cancelled_decisions += count.decisions;
        }
        removed_grants += self.grants.prune_stale(&next);
        if removed_grants > 0 || cancelled_decisions > 0 {
            tracing::info!(
                removed_grants,
                cancelled_decisions,
                "agent_hosts_invalidated"
            );
        }
        cx.notify();
    }

    // ---- broker-facing seam (replaces the old `AgentHost` trait) ------------------------

    pub(super) fn broker_snapshot(&self, cx: &App) -> BrokerSnapshot {
        BrokerSnapshot {
            dir: self.dir.clone().unwrap_or_default(),
            known_hosts: self.known_hosts.clone(),
            config: self.config.clone(),
            connections: SavedConnections::global(cx).read(cx).list().to_vec(),
        }
    }

    pub(super) fn verify_grant(
        &mut self,
        host: &str,
        fingerprint: GrantFingerprint,
        cx: &mut Context<Self>,
    ) -> bool {
        let valid = self.grants.verify(host, fingerprint);
        if !valid {
            cx.notify();
        }
        valid
    }

    pub(super) fn record_grant(
        &mut self,
        host: &str,
        fingerprint: GrantFingerprint,
        cx: &mut Context<Self>,
    ) {
        self.grants.insert(host, fingerprint, SystemTime::now());
        cx.notify();
    }

    pub(super) fn ask_approval(
        &mut self,
        host: String,
        prompt: DecisionPrompt,
        cue: AttentionCue,
        cx: &mut Context<Self>,
    ) -> Result<PendingDecision, QueueFull> {
        let timeout = self.decision_timeout;
        let pending = self.decisions.update(cx, |d, cx| {
            d.enqueue_agent_approval(host, prompt, Some(timeout), cx)
        })?;
        attention::notify_if_inactive(self.attention.as_ref(), &cue);
        let title = cue.title.clone();
        ActivityLog::raise(cx, |log, cx| log.activity(title, cx));
        cx.emit(AgentEvent::AttentionNeeded(cue));
        Ok(pending)
    }

    pub(super) fn ask_vault_unlock(
        &mut self,
        caller: &str,
        host: &str,
        cx: &mut Context<Self>,
    ) -> Option<PendingDecision> {
        let timeout = self.decision_timeout;
        let pending = self
            .decisions
            .update(cx, |d, cx| {
                d.enqueue_agent_vault_unlock(caller, host, timeout, cx)
            })
            .ok()?;
        let cue = AttentionCue::for_vault_unlock(caller, host);
        attention::notify_if_inactive(self.attention.as_ref(), &cue);
        let title = cue.title.clone();
        ActivityLog::raise(cx, |log, cx| log.activity(title, cx));
        cx.emit(AgentEvent::AttentionNeeded(cue));
        Some(pending)
    }

    pub(super) fn report_outcome(&mut self, outcome: &AgentOutcome, cx: &mut Context<Self>) {
        let text = format_activity(outcome);
        ActivityLog::raise(cx, |log, cx| log.activity(text, cx));
    }

    #[cfg(test)]
    pub(crate) fn install_for_test(
        dir: PathBuf,
        known_hosts: Option<PathBuf>,
        decisions: Entity<DecisionCenter>,
        attention: Arc<dyn AgentAttention>,
        start_broker: bool,
        cx: &mut App,
    ) -> Entity<Self> {
        let entity = cx.new(move |cx| {
            let sock = socket_path(&dir);
            let mut this = Self {
                dir: Some(dir),
                known_hosts,
                config: AgentConfig {
                    enabled: start_broker,
                    paused: false,
                    bypass_permissions: false,
                },
                store_error: None,
                grants: GrantStore::default(),
                decision_timeout: DEFAULT_DECISION_TIMEOUT,
                decisions,
                attention,
                broker: None,
                startup_error: None,
                #[cfg(target_os = "macos")]
                install_menu: false,
                #[cfg(target_os = "macos")]
                menu: None,
            };
            this.follow_saved_connections(cx);
            if start_broker
                && let Ok(handle) = BrokerHandle::start(sock, cx.entity().downgrade(), cx)
            {
                this.broker = Some(handle);
            }
            this
        });

        if cx.has_global::<Keeper>() {
            let weak = entity.downgrade();
            Keeper::subscribe(cx, move |transition, cx| {
                if transition == VaultTransition::Unlocked && Keeper::len(cx).is_some() {
                    let _ = weak.update(cx, |c, cx| {
                        c.decisions
                            .update(cx, |d, cx| d.resolve_agent_vault_unlocks(cx));
                    });
                }
            });
        }

        cx.set_global(GlobalAgentCoordinator(entity.clone()));
        entity
    }

    /// A Grant on each of `saved`, as an Agent would hold after approving them all.
    #[cfg(test)]
    pub(crate) fn grant_all(&mut self, saved: &[Connection], cx: &mut Context<Self>) {
        for conn in saved {
            let fingerprint = GrantFingerprint::for_connection(conn, saved);
            self.record_grant(&conn.name, fingerprint, cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn set_decision_timeout(&mut self, timeout: Duration) {
        self.decision_timeout = timeout;
    }

    #[cfg(test)]
    pub(crate) fn load_and_start_for_test(
        &mut self,
        dir: &Path,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.load_and_start(dir, cx)
    }

    #[cfg(test)]
    pub(crate) fn has_broker(&self) -> bool {
        self.broker.is_some()
    }
}

#[cfg(test)]
#[path = "coordinator_tests.rs"]
mod tests;
