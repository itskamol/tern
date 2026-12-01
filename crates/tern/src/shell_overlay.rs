//! What every overlay that is an entity of its own shares: the entity held together with the
//! subscription to its events, and the sequence that opens one.

use gpui::{AppContext as _, Context, Entity, EventEmitter, Subscription, Window};

use super::Shell;
use crate::main_area::Overlay;

/// An overlay's entity and the subscription to its events: they are dropped together.
pub(super) struct Mounted<T: 'static> {
    pub(super) entity: Entity<T>,
    _sub: Subscription,
}

impl Shell {
    /// Claims the overlay slot for `overlay` and, unless a blocking overlay refused it, builds
    /// the entity, listens to its events with `on_event`, hands it to `keep` and moves the focus.
    pub(super) fn mount_overlay<T: EventEmitter<E> + 'static, E: 'static>(
        &mut self,
        overlay: Overlay,
        window: &mut Window,
        cx: &mut Context<Self>,
        build: impl FnOnce(&mut Context<T>) -> T,
        on_event: impl Fn(&mut Self, &E, &mut Window, &mut Context<Self>) + 'static,
        keep: impl FnOnce(&mut Self, Mounted<T>),
    ) {
        if !self.open_overlay(overlay, cx) {
            return;
        }
        let entity = cx.new(build);
        let sub = cx.subscribe_in(&entity, window, move |shell, _, event, window, cx| {
            on_event(shell, event, window, cx);
        });
        keep(self, Mounted { entity, _sub: sub });
        self.apply_focus(window, cx);
    }
}
