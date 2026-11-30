//! App-global GPUI driver for the unified **Decision** queue ([`DecisionQueue`]).
//!
//! Lives at the `App` level (not inside `Shell`) so Agent approval Decisions and Vault unlock
//! waits continue counting down, reacting to MCP cancellations, and answering while no window
//! is open. Any `Shell` window observes this entity to render the front Decision card.

use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Context, Entity, Global, Task, WeakEntity};

use crate::activity_log::ActivityLog;
use crate::agents::broker::VAULT_UNLOCKED_CHOICE;
use crate::decisions::{
    DecisionChoice, DecisionId, DecisionPrompt, DecisionQueue, DecisionRequest, PendingDecision,
    QueueFull, QueuePosition, sanitize_display_text,
};
use crate::session::Session;

/// What a queued Decision represents across the app.
#[derive(Debug, Clone)]
pub enum DecisionKind {
    Clipboard {
        session: WeakEntity<Session>,
        who: String,
    },
    AgentApproval {
        host: String,
    },
    AgentVaultUnlock {
        caller: String,
        host: String,
    },
}

/// Owned snapshot of the front Decision for rendering without holding a borrow across UI calls.
#[derive(Debug, Clone)]
pub struct FrontDecisionSnapshot {
    pub id: DecisionId,
    pub kind: DecisionKind,
    pub prompt: DecisionPrompt,
    pub position: QueuePosition,
    pub remaining_secs: Option<u64>,
}

struct GlobalDecisionCenter(Entity<DecisionCenter>);
impl Global for GlobalDecisionCenter {}

/// App-global unified FIFO Decision queue and its idle-when-empty timer & cancel watcher.
#[derive(Debug, Default)]
pub struct DecisionCenter {
    queue: DecisionQueue<DecisionKind>,
    timer: Option<Task<()>>,
    cancel_watch: Option<Task<()>>,
}

impl DecisionCenter {
    /// Installs the single app-global [`DecisionCenter`] and returns its entity handle.
    pub fn install(cx: &mut App) -> Entity<Self> {
        let entity = cx.new(|_| Self::default());
        cx.set_global(GlobalDecisionCenter(entity.clone()));
        entity
    }

    #[must_use]
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalDecisionCenter>().0.clone()
    }

    #[must_use]
    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalDecisionCenter>().map(|g| g.0.clone())
    }

    /// Enqueues a session clipboard Decision if that session does not already have one waiting.
    pub fn enqueue_clipboard(
        &mut self,
        session: WeakEntity<Session>,
        who: String,
        question: String,
        choices: Vec<DecisionChoice>,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        self.prune_stale(now, cx);
        let already_waiting = self.queue.has_matching(
            |kind| matches!(kind, DecisionKind::Clipboard { session: s, .. } if *s == session),
        );
        if !already_waiting {
            let request = DecisionRequest::new(
                DecisionKind::Clipboard { session, who },
                DecisionPrompt::new(question.clone(), choices),
            );
            match self.queue.enqueue(request, now) {
                Ok(_) => {
                    if let Some(log) = ActivityLog::try_global(cx) {
                        log.update(cx, |log, cx| log.keep_decision(question, cx));
                    }
                    self.sync_tasks(cx);
                }
                Err(QueueFull) => tracing::warn!("decision_queue_full"),
            }
        }
        cx.notify();
    }

    /// Enqueues an Agent `run_command` approval Decision bound to `host`.
    ///
    /// # Errors
    /// Returns [`QueueFull`] when the Decision queue is already at its pending limit.
    pub fn enqueue_agent_approval(
        &mut self,
        host: String,
        prompt: DecisionPrompt,
        timeout: Option<Duration>,
        cx: &mut Context<Self>,
    ) -> Result<PendingDecision, QueueFull> {
        let now = Instant::now();
        self.prune_stale(now, cx);
        let question = prompt.question.clone();
        let mut request = DecisionRequest::new(DecisionKind::AgentApproval { host }, prompt);
        if let Some(timeout) = timeout {
            request = request.with_timeout(timeout);
        }
        let pending = self.queue.enqueue(request, now)?;
        if let Some(log) = ActivityLog::try_global(cx) {
            log.update(cx, |log, cx| log.keep_decision(question, cx));
        }
        self.sync_tasks(cx);
        cx.notify();
        Ok(pending)
    }

    /// Enqueues an Agent Vault unlock Decision; its `timeout` starts when it reaches the front.
    ///
    /// # Errors
    /// Returns [`QueueFull`] when the Decision queue is already at its pending limit.
    pub fn enqueue_agent_vault_unlock(
        &mut self,
        caller: &str,
        host: &str,
        timeout: Duration,
        cx: &mut Context<Self>,
    ) -> Result<PendingDecision, QueueFull> {
        let now = Instant::now();
        self.prune_stale(now, cx);
        let caller = sanitize_display_text(caller);
        let raw_host = host.to_owned();
        let display_host = sanitize_display_text(host);
        let question = format!("Unlock vault for {display_host}");
        let request = DecisionRequest::new(
            DecisionKind::AgentVaultUnlock {
                caller,
                host: raw_host,
            },
            DecisionPrompt::new(question.clone(), Vec::new()),
        )
        .with_timeout(timeout);
        let pending = self.queue.enqueue(request, now)?;
        if let Some(log) = ActivityLog::try_global(cx) {
            log.update(cx, |log, cx| log.keep_decision(question, cx));
        }
        self.sync_tasks(cx);
        cx.notify();
        Ok(pending)
    }

    /// Returns a snapshot of the front pending Decision without triggering GPUI notifications
    /// (safe to call from a view's `render`).
    pub fn front_snapshot(&mut self, now: Instant, cx: &App) -> Option<FrontDecisionSnapshot> {
        self.prune_stale(now, cx);
        let front = self.queue.front(now)?;
        Some(FrontDecisionSnapshot {
            id: front.id,
            kind: front.kind.clone(),
            prompt: front.prompt.clone(),
            position: front.position,
            remaining_secs: front.remaining_secs,
        })
    }

    /// Delivers the person's click on `id` if it is still the front Decision.
    pub fn answer(
        &mut self,
        id: DecisionId,
        choice: &str,
        cx: &mut Context<Self>,
    ) -> Option<DecisionKind> {
        let now = Instant::now();
        self.prune_stale(now, cx);
        let resolved = self.queue.answer(id, choice, now);
        self.sync_tasks(cx);
        cx.notify();
        resolved
    }

    #[must_use]
    pub fn has_agent_vault_unlocks(&self) -> bool {
        self.queue
            .has_matching(|kind| matches!(kind, DecisionKind::AgentVaultUnlock { .. }))
    }

    /// Resolves every queued Agent Vault unlock Decision once the Vault opens.
    pub fn resolve_agent_vault_unlocks(&mut self, cx: &mut Context<Self>) -> usize {
        let resolved = self.queue.resolve_where(
            |kind| matches!(kind, DecisionKind::AgentVaultUnlock { .. }),
            VAULT_UNLOCKED_CHOICE,
            Instant::now(),
        );
        if resolved > 0 {
            self.sync_tasks(cx);
            cx.notify();
        }
        resolved
    }

    /// Cancels every queued Agent Vault unlock Decision (e.g. Cancel button on card).
    pub fn cancel_agent_vault_unlocks(&mut self, cx: &mut Context<Self>) -> usize {
        let cancelled = self
            .queue
            .cancel_where(|kind| matches!(kind, DecisionKind::AgentVaultUnlock { .. }));
        if cancelled > 0 {
            self.sync_tasks(cx);
            cx.notify();
        }
        cancelled
    }

    /// Cancels every pending Agent Decision (both approval cards and vault-unlock waits),
    /// leaving clipboard Decisions intact.
    pub fn cancel_agent_all(&mut self, cx: &mut Context<Self>) -> usize {
        let cancelled = self.queue.cancel_where(|kind| {
            matches!(
                kind,
                DecisionKind::AgentApproval { .. } | DecisionKind::AgentVaultUnlock { .. }
            )
        });
        if cancelled > 0 {
            self.sync_tasks(cx);
            cx.notify();
        }
        cancelled
    }

    /// Cancels every pending Agent Decision (approval card or vault-unlock wait) targeting `host`,
    /// leaving other hosts and clipboard Decisions intact.
    pub fn cancel_agent_for_host(&mut self, host: &str, cx: &mut Context<Self>) -> usize {
        let cancelled = self.queue.cancel_where(|kind| match kind {
            DecisionKind::AgentApproval { host: h }
            | DecisionKind::AgentVaultUnlock { host: h, .. } => h == host,
            DecisionKind::Clipboard { .. } => false,
        });
        if cancelled > 0 {
            self.sync_tasks(cx);
            cx.notify();
        }
        cancelled
    }

    /// Drops pending clipboard Decisions belonging to sessions of `alias`.
    pub fn forget_clipboard_of(&mut self, alias: &str, cx: &mut Context<Self>) {
        let removed = self.queue.cancel_where(|kind| match kind {
            DecisionKind::Clipboard { session, .. } => session
                .upgrade()
                .is_none_or(|s| s.read(cx).alias() == alias),
            DecisionKind::AgentApproval { .. } | DecisionKind::AgentVaultUnlock { .. } => false,
        });
        if removed > 0 {
            self.sync_tasks(cx);
            cx.notify();
        }
    }

    fn prune_stale(&mut self, now: Instant, cx: &App) -> usize {
        let swept = self.queue.sweep(now);
        let stale = self.queue.cancel_where(|kind| match kind {
            DecisionKind::Clipboard { session, .. } => session
                .upgrade()
                .and_then(|s| s.read(cx).clipboard_waiting())
                .is_none(),
            DecisionKind::AgentApproval { .. } | DecisionKind::AgentVaultUnlock { .. } => false,
        });
        swept + stale
    }

    fn on_wake(&mut self, cx: &mut Context<Self>) {
        self.prune_stale(Instant::now(), cx);
        self.schedule_timer(cx);
        cx.notify();
    }

    fn on_tick(&mut self, cx: &mut Context<Self>) {
        self.prune_stale(Instant::now(), cx);
        self.sync_tasks(cx);
        cx.notify();
    }

    /// Keeps background tasks strictly idle when no Decision is waiting.
    fn sync_tasks(&mut self, cx: &mut Context<Self>) {
        self.schedule_timer(cx);
        if self.queue.is_empty() {
            self.cancel_watch = None;
            return;
        }
        if self.cancel_watch.is_none() {
            let wake_rx = self.queue.cancel_wake();
            self.cancel_watch = Some(cx.spawn(async move |this, cx| {
                while wake_rx.recv().await.is_ok() {
                    let keep = this
                        .update(cx, |center, cx| {
                            center.on_wake(cx);
                            if center.queue.is_empty() {
                                center.cancel_watch = None;
                                false
                            } else {
                                true
                            }
                        })
                        .unwrap_or(false);
                    if !keep {
                        break;
                    }
                }
            }));
        }
    }

    fn schedule_timer(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.queue.sweep(now);
        let Some(wake_at) = self.queue.next_wake(now) else {
            self.timer = None;
            return;
        };
        let wait = wake_at
            .saturating_duration_since(now)
            .max(Duration::from_millis(1));
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |center, cx| {
                center.on_tick(cx);
            });
        }));
    }

    #[cfg(test)]
    pub(crate) fn sweep_at(&mut self, now: Instant, cx: &mut Context<Self>) -> usize {
        let swept = self.queue.sweep(now);
        if swept > 0 {
            self.sync_tasks(cx);
            cx.notify();
        }
        swept
    }

    #[cfg(test)]
    pub(crate) fn has_matching(&self, pred: impl Fn(&DecisionKind) -> bool) -> bool {
        self.queue.has_matching(pred)
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}
