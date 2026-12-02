//! Thin UI adapter between [`Shell`] and the app-global [`AgentCoordinator`] / [`DecisionCenter`].
//!
//! `AgentCoordinator` owns `agents.json`, `agent.sock`, Grants, and the macOS menu bar item so
//! closing the window drops `Shell` cleanly without interrupting Agents. This file only wires
//! window subscriptions (Activity, Settings → Agents repaint, contextual Unlock Vault prompt)
//! and delegates Settings actions to `AgentCoordinator`.

use gpui::{App, Context, Subscription};

use super::Shell;
use super::agent_vault_ui::AgentVaultPromptUi;
use crate::agents::attention::AttentionKind;
use crate::agents::coordinator::{AgentCoordinator, AgentEvent, AgentSnapshot, InvalidationCount};
use crate::agents::store::StoreError;
use crate::decision_center::DecisionCenter;
use crate::keeper::{Keeper, VaultTransition};

/// Routes every vault transition to the main window, when there is one: the one app-level hook
/// the window's reaction to a lock hangs on (a revealed secret is hidden).
pub(crate) fn route_vault_transitions(cx: &mut App) {
    Keeper::subscribe(cx, |transition, cx| {
        if let Some(window) = super::main_window(cx) {
            let _ = window.update(cx, |shell, _, cx| {
                shell.on_vault_transition(transition, cx);
            });
        }
    });
}

/// Window-local Agent UI state owned by [`Shell`].
#[derive(Debug, Default)]
pub(super) struct AgentsUi {
    /// In-window contextual `Unlock Vault` card fields while a vault-unlock Decision is queued.
    pub(super) vault_prompt: Option<AgentVaultPromptUi>,
    _subs: Vec<Subscription>,
}

impl Shell {
    /// Subscribes this window to the app-global [`DecisionCenter`] and [`AgentCoordinator`].
    pub(super) fn attach_agents(&mut self, cx: &mut Context<Self>) {
        let decisions = DecisionCenter::global(cx);
        let coordinator = AgentCoordinator::global(cx);
        self.agents._subs = vec![
            cx.observe(&decisions, |s, d, cx| {
                if !d.read(cx).has_agent_vault_unlocks() {
                    s.clear_agent_vault_prompt(cx);
                }
                cx.notify();
            }),
            cx.observe(&coordinator, |_, _, cx| cx.notify()),
            cx.subscribe(&coordinator, |s, _, event: &AgentEvent, cx| {
                s.on_agent_event(event, cx);
            }),
        ];
        // If an Agent vault-unlock Decision was already queued while the window was closed,
        // prepare its input fields immediately on reopen.
        if decisions.read(cx).has_agent_vault_unlocks() {
            self.prepare_agent_vault_prompt(cx);
        }
    }

    /// Reacts to Vault transitions routed from the single app-level `Keeper::subscribe` hook.
    pub(crate) fn on_vault_transition(
        &mut self,
        transition: VaultTransition,
        cx: &mut Context<Self>,
    ) {
        match transition {
            VaultTransition::Unlocked => {
                if Keeper::len(cx).is_some() {
                    self.clear_agent_vault_prompt(cx);
                    cx.notify();
                }
            }
            VaultTransition::Locked => {
                if Keeper::len(cx).is_none()
                    && let Some(ui) = self.vault_ui.as_mut()
                {
                    ui.shown_key = None;
                }
                cx.notify();
            }
        }
    }

    fn on_agent_event(&mut self, event: &AgentEvent, cx: &mut Context<Self>) {
        let AgentEvent::AttentionNeeded(cue) = event;
        if cue.kind == AttentionKind::Vault {
            self.prepare_agent_vault_prompt(cx);
        }
    }

    pub(crate) fn agent_snapshot(&self, cx: &Context<Self>) -> AgentSnapshot {
        AgentCoordinator::global(cx).read(cx).snapshot()
    }

    pub(crate) fn set_agents_enabled(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        AgentCoordinator::global(cx).update(cx, |c, cx| c.set_enabled(enabled, cx))
    }

    pub(crate) fn set_agents_paused(
        &mut self,
        paused: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), StoreError> {
        AgentCoordinator::global(cx).update(cx, |c, cx| c.set_paused(paused, cx))
    }

    pub(crate) fn set_agents_bypass_permissions(
        &mut self,
        bypass: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), StoreError> {
        AgentCoordinator::global(cx).update(cx, |c, cx| c.set_bypass_permissions(bypass, cx))
    }

    pub(crate) fn revoke_all_agent_grants(&mut self, cx: &mut Context<Self>) -> InvalidationCount {
        AgentCoordinator::global(cx).update(cx, |c, cx| c.revoke_all(cx))
    }

    pub(crate) fn revoke_agent_grant(
        &mut self,
        host: &str,
        cx: &mut Context<Self>,
    ) -> InvalidationCount {
        AgentCoordinator::global(cx).update(cx, |c, cx| c.revoke_grant(host, cx))
    }
}
