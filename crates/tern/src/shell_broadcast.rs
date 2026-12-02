//! Broadcast input: what is typed or pasted in one pane is also written to the open sessions
//! picked from a popover, whether in another tab or another pane of the same split. Every tab
//! that takes part carries a badge; Escape or the tab menu ends it. Input never goes to a closed
//! session (see `Session::send_if_live`).

use crate::theme::surface::{Fill, Ground, Status as TextStatus, Surface, Text};

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Point, Role,
    SharedString, StatefulInteractiveElement, Styled, Toggled, anchored, deferred, div, px,
};

use super::Shell;
use crate::chrome_list::ChromeList;
use crate::host_description::{said, shorten};
use crate::prod_mark;
use crate::session::Status;
use crate::split::PaneId;
use crate::tab_set::Paned as _;

/// A tab's identity for as long as it is open; unlike its slot it survives reordering, and
/// unlike its session it survives a change of the focused pane.
pub(super) use crate::tab_set::TabId;

/// Who is typing and who receives it, by pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Broadcast {
    pub source: PaneId,
    pub targets: Vec<PaneId>,
}

impl Broadcast {
    pub fn new(source: PaneId) -> Self {
        Self {
            source,
            targets: Vec::new(),
        }
    }

    /// Adds the pane, or removes it when it is already a target. The source is never its own
    /// target: it would receive every keystroke twice.
    pub fn toggle(&mut self, id: PaneId) {
        if id == self.source {
            return;
        }
        match self.targets.iter().position(|t| *t == id) {
            Some(at) => {
                self.targets.remove(at);
            }
            None => self.targets.push(id),
        }
    }

    /// Takes part: types here, or receives.
    pub fn involves(&self, id: PaneId) -> bool {
        self.source == id || self.targets.contains(&id)
    }

    /// Drops targets that are no longer open. False once the source is gone, or nothing is
    /// left to receive: the broadcast has ended.
    pub fn retain_open(&mut self, open: &[PaneId]) -> bool {
        self.targets.retain(|t| open.contains(t));
        open.contains(&self.source) && !self.targets.is_empty()
    }
}

/// One row of the receiver list: a Session Pane, and what is known of its Host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BroadcastRow {
    /// The Pane's identity: what a click toggles, whatever the list has become since.
    pub id: PaneId,
    /// The row's slot when it was made; it names the row's element.
    pub ix: usize,
    pub label: String,
    /// The Pane's Host is prod.
    pub prod: bool,
    /// The Pane's Session is connected, so it can take input.
    pub live: bool,
    /// Already a target.
    pub on: bool,
}

impl BroadcastRow {
    /// The name as the list draws it: cut once, in the middle, as the Tab strip cuts it, so two
    /// names that differ at their end still differ here. The row's own `truncate` ends a name
    /// that is still too wide in an ellipsis, as it does on a Tab.
    pub fn title(&self) -> String {
        shorten(&self.label, crate::tabs::TITLE_CHARS)
    }

    /// A row that can be picked draws its tick box; one that cannot keeps the box's place empty,
    /// so names start in one column.
    pub fn shows_tick_box(&self) -> bool {
        self.live
    }

    /// What VoiceOver reads: the Tab's name, then "production" when marked, then "not connected"
    /// when the row cannot be picked.
    pub fn spoken(&self) -> String {
        let name = said(&self.label, self.prod);
        if self.live {
            name
        } else {
            format!("{name}, not connected")
        }
    }
}

/// The popover that picks the receivers, and where it sits.
pub(super) struct BroadcastPicker {
    pub source: PaneId,
    pub position: Point<Pixels>,
}

/// A pane's name in the broadcast picker: a lone pane uses its tab's heading (so a custom title
/// stays); a split tab names each pane by its host, adding `#N` in reading order when the same
/// host appears more than once in the tab.
fn pane_broadcast_label(tab: &super::Tab, pane: &super::Pane, number: usize) -> String {
    if tab.panes().len() == 1 {
        return tab.heading().text;
    }
    let host = pane.host();
    let duplicates = tab.panes().iter().filter(|p| p.host() == host).count();
    if duplicates > 1 {
        format!("{host} #{number}")
    } else {
        host.to_owned()
    }
}

impl Shell {
    /// Opens the receiver list for the Active tab's Focused pane, or ends the broadcast it is in,
    /// or closes the list when it is open.
    pub(super) fn toggle_active_broadcast(&mut self, cx: &mut Context<Self>) {
        let Some(ix) = self.active_session_tab() else {
            return;
        };
        let id = self.tabs[ix].id;
        if self.is_broadcasting(id) || self.is_overlay_open(crate::main_area::Overlay::Broadcast) {
            self.stop_broadcast(cx);
            return;
        }
        let position = self.main_area_popover_origin();
        self.open_broadcast_picker(ix, position, cx);
    }

    pub(crate) fn is_broadcasting(&self, id: TabId) -> bool {
        let Some(broadcast) = self.broadcast.as_ref().filter(|b| !b.targets.is_empty()) else {
            return false;
        };
        self.tabs
            .iter()
            .find(|tab| tab.id == id)
            .is_some_and(|tab| tab.panes().iter().any(|p| broadcast.involves(p.pane_id())))
    }

    /// Opens the receiver list for the focused pane of the tab at `ix`, keeping the choice made
    /// earlier from the same pane.
    pub(crate) fn open_broadcast_picker(
        &mut self,
        ix: usize,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self
            .tabs
            .get(ix)
            .filter(|t| t.session().is_some())
            .map(|t| t.focused())
        else {
            return;
        };
        if !self.open_overlay(crate::main_area::Overlay::Broadcast, cx) {
            return;
        }
        if self.broadcast.as_ref().is_none_or(|b| b.source != source) {
            self.broadcast = Some(Broadcast::new(source));
            self.apply_broadcast(cx);
        }
        self.broadcast_picker = Some(BroadcastPicker { source, position });
        cx.notify();
    }

    pub(super) fn discard_broadcast_picker(&mut self) {
        if self.broadcast_picker.take().is_some()
            && self
                .broadcast
                .as_ref()
                .is_some_and(|b| b.targets.is_empty())
        {
            self.broadcast = None;
        }
    }

    pub(crate) fn toggle_broadcast_target(&mut self, id: PaneId, cx: &mut Context<Self>) {
        // A row drawn for a Pane that has closed since picks nothing.
        if !self
            .tabs
            .iter()
            .flat_map(|t| t.panes())
            .any(|p| p.pane_id() == id && p.session().is_some())
        {
            return;
        }
        if let Some(broadcast) = self.broadcast.as_mut() {
            broadcast.toggle(id);
        }
        self.apply_broadcast(cx);
    }

    pub(crate) fn stop_broadcast(&mut self, cx: &mut Context<Self>) {
        self.broadcast = None;
        if self.broadcast_picker.take().is_some() {
            self.close_overlay(crate::main_area::Overlay::Broadcast);
        }
        self.apply_broadcast(cx);
    }

    /// After tabs or panes closed: forget the ones that are gone.
    pub(crate) fn sync_broadcast(&mut self, cx: &mut Context<Self>) {
        let open: Vec<PaneId> = self
            .tabs
            .iter()
            .flat_map(|t| t.panes())
            .filter(|p| p.session().is_some())
            .map(|p| p.pane_id())
            .collect();
        let picking = self.is_overlay_open(crate::main_area::Overlay::Broadcast);
        if let Some(broadcast) = self.broadcast.as_mut() {
            // While the list is open an empty selection is still a broadcast in the making.
            let alive =
                broadcast.retain_open(&open) || (picking && open.contains(&broadcast.source));
            if !alive {
                self.broadcast = None;
                if self.broadcast_picker.take().is_some() {
                    self.close_overlay(crate::main_area::Overlay::Broadcast);
                }
            }
        }
        self.apply_broadcast(cx);
    }

    /// Points the source pane at its receivers, and every other session at none.
    pub(super) fn apply_broadcast(&mut self, cx: &mut Context<Self>) {
        let mirrors: Vec<_> = self
            .broadcast
            .as_ref()
            .map(|b| {
                self.tabs
                    .iter()
                    .flat_map(|t| t.panes())
                    .filter(|p| b.targets.contains(&p.pane_id()))
                    .filter_map(|p| p.session().map(|s| s.downgrade()))
                    .collect()
            })
            .unwrap_or_default();
        for tab in &self.tabs {
            for pane in tab.panes() {
                let is_source = self
                    .broadcast
                    .as_ref()
                    .is_some_and(|b| b.source == pane.pane_id());
                if let Some(session) = pane.session() {
                    let list = if is_source {
                        mirrors.clone()
                    } else {
                        Vec::new()
                    };
                    session.update(cx, |s, _| s.set_mirrors(list));
                }
            }
        }
        cx.notify();
    }

    /// Escape ends a broadcast (or just closes the list); true when the key was used.
    pub(super) fn on_broadcast_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.is_overlay_open(crate::main_area::Overlay::Broadcast) {
            self.discard_broadcast_picker();
            self.close_overlay(crate::main_area::Overlay::Broadcast);
            cx.notify();
            return true;
        }
        if self.broadcast.is_some() {
            self.stop_broadcast(cx);
            return true;
        }
        false
    }

    /// The receiver list as it is drawn: a row for each open Session Pane except `source`,
    /// in tab order and reading order within a split, marked by its Host.
    pub(super) fn broadcast_rows(
        &self,
        source: PaneId,
        list: &ChromeList,
        cx: &App,
    ) -> Vec<BroadcastRow> {
        let mut rows = Vec::new();
        for tab in &self.tabs {
            for (pos, pane) in tab.in_reading_order().into_iter().enumerate() {
                let Some(session) = pane.session() else {
                    continue;
                };
                let id = pane.pane_id();
                if id == source {
                    continue;
                }
                let ix = rows.len();
                rows.push(BroadcastRow {
                    id,
                    ix,
                    label: pane_broadcast_label(tab, pane, pos + 1),
                    prod: list.is_prod(pane),
                    live: session.read(cx).status() == Status::Connected,
                    on: self
                        .broadcast
                        .as_ref()
                        .is_some_and(|b| b.targets.contains(&id)),
                });
            }
        }
        rows
    }

    fn broadcast_source_label(&self, source: PaneId) -> String {
        for tab in &self.tabs {
            for (pos, pane) in tab.in_reading_order().into_iter().enumerate() {
                if pane.pane_id() == source {
                    return pane_broadcast_label(tab, pane, pos + 1);
                }
            }
        }
        String::new()
    }

    pub(super) fn render_broadcast_picker(
        &self,
        list: &ChromeList,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let picker = self.broadcast_picker.as_ref()?;
        let t = self.theme;
        let source_label = self.broadcast_source_label(picker.source);
        let mut card = div()
            .id("broadcast-picker")
            .occlude()
            .w(px(PICKER_WIDTH))
            .p(px(6.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .rounded(px(12.))
            .border_1()
            .border_color(t.border)
            .bg(t.popup)
            .shadow_lg()
            .text_size(px(13.))
            .text_color(t.text_on(Text::Main, Surface::POPUP))
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                s.on_broadcast_escape(cx);
            }))
            .child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(px(11.))
                    .text_color(t.text_on(Text::Muted, Surface::POPUP))
                    .child(SharedString::from(format!(
                        "What you type in {source_label} also goes to:"
                    ))),
            );
        let rows = self.broadcast_rows(picker.source, list, cx);
        let any = !rows.is_empty();
        for row in rows {
            let BroadcastRow {
                id,
                ix,
                live,
                on,
                prod,
                ..
            } = row;
            let (spoken, title, shows_box) = (row.spoken(), row.title(), row.shows_tick_box());
            card = card.child(
                div()
                    .id(("broadcast-target", ix))
                    // gpui has no disabled state: a row that cannot be picked is read as plain
                    // text that says so, not as a check box that does nothing.
                    .when(live, |el| {
                        el.role(Role::CheckBox).aria_toggled(if on {
                            Toggled::True
                        } else {
                            Toggled::False
                        })
                    })
                    .when(!live, |el| el.role(Role::ListItem))
                    .aria_label(spoken)
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    // A live row takes the active fill under the pointer.
                    .when(live, |el| {
                        el.cursor_pointer()
                            .text_color(t.text_on_each(Text::Main, &POINTED_ROW))
                            .hover(|s| s.bg(t.layer(Fill::Active)))
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.toggle_broadcast_target(id, cx)),
                            )
                    })
                    .child(
                        div()
                            .flex_none()
                            .size(px(14.))
                            // A row that cannot be picked keeps the place, not the box.
                            .when(shows_box, |el| {
                                el.rounded(px(4.)).border_1().border_color(if on {
                                    t.accent
                                } else {
                                    t.muted
                                })
                            })
                            .when(on && shows_box, |el| el.bg(t.layer(Fill::Accent)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(10.))
                            .text_color(
                                t.text_on(Text::OnAccent, Surface::on(Ground::Popup, Fill::Accent)),
                            )
                            .child(if on && shows_box { "✓" } else { "" }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(prod_mark::GAP))
                            .child(div().min_w_0().truncate().child(SharedString::from(title)))
                            .when(prod, |el| el.child(prod_mark::mark(&t))),
                    )
                    .when(!live, |el| {
                        el.child(
                            div()
                                .flex_none()
                                .text_size(px(11.))
                                .text_color(t.text_on(Text::Secondary, Surface::POPUP))
                                .child("not connected"),
                        )
                    }),
            );
        }
        if !any {
            card = card.child(
                div()
                    .px(px(8.))
                    .py(px(6.))
                    .text_color(t.text_on(Text::Muted, Surface::POPUP))
                    .child("No other session is open"),
            );
        }
        if self
            .broadcast
            .as_ref()
            .is_some_and(|b| !b.targets.is_empty())
        {
            card = card.child(
                div()
                    .id("broadcast-stop")
                    .mt(px(4.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    // The active fill under the pointer.
                    .text_color(t.text_on_each(Text::Plain(TextStatus::Danger), &POINTED_ROW))
                    .hover(|s| s.bg(t.layer(Fill::Active)))
                    .on_click(cx.listener(|s, _, _, cx| s.stop_broadcast(cx)))
                    .child("Stop broadcasting"),
            );
        }
        Some(
            deferred(
                anchored()
                    .position(picker.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(card),
            )
            .priority(2)
            .into_any_element(),
        )
    }
}

/// Popover width: room for the 14 pt tick box, an 18-character middle-cut name, the `PROD` mark
/// and "not connected" without cutting a shortened name a second time.
const PICKER_WIDTH: f32 = 340.;

/// A row of the picker that can be clicked: on the popup at rest, on the active fill under the
/// pointer.
const POINTED_ROW: [Surface; 2] = [Surface::POPUP, Surface::on(Ground::Popup, Fill::Active)];

#[cfg(test)]
mod tests {
    use super::{Broadcast, BroadcastRow, PaneId};
    use super::{POINTED_ROW, Text, TextStatus};
    use crate::theme::tests::{every_look, ratio_on};

    fn row(live: bool) -> BroadcastRow {
        BroadcastRow {
            id: 0,
            ix: 0,
            label: "web".into(),
            prod: false,
            live,
            on: false,
        }
    }

    #[test]
    fn only_a_row_that_can_be_picked_draws_a_tick_box() {
        assert!(row(true).shows_tick_box());
        assert!(
            !row(false).shows_tick_box(),
            "its place is kept, not its box"
        );
    }

    #[test]
    fn a_live_row_and_stop_broadcasting_hold_at_rest_and_under_the_pointer() {
        for t in every_look() {
            for text in [Text::Main, Text::Plain(TextStatus::Danger)] {
                let color = t.text_on_each(text, &POINTED_ROW);
                for on in POINTED_ROW {
                    let r = ratio_on(&t, color, on);
                    assert!(r >= 4.5, "{:?} {text:?} on {on:?}: {r:.2}", t.look());
                }
            }
        }
    }

    fn id(n: u32) -> PaneId {
        n
    }

    #[test]
    fn toggling_adds_then_removes_and_never_adds_the_source() {
        let mut b = Broadcast::new(id(1));
        b.toggle(id(2));
        b.toggle(id(3));
        assert_eq!(b.targets, [id(2), id(3)]);
        b.toggle(id(2));
        assert_eq!(b.targets, [id(3)]);
        b.toggle(id(1));
        assert_eq!(b.targets, [id(3)], "the source is not its own receiver");
    }

    #[test]
    fn source_and_receivers_take_part_and_others_do_not() {
        let mut b = Broadcast::new(id(1));
        b.toggle(id(2));
        assert!(b.involves(id(1)));
        assert!(b.involves(id(2)));
        assert!(!b.involves(id(3)));
    }

    #[test]
    fn closed_tabs_drop_out_and_the_broadcast_ends_without_a_source_or_receivers() {
        let mut b = Broadcast::new(id(1));
        b.toggle(id(2));
        b.toggle(id(3));
        assert!(b.retain_open(&[id(1), id(3)]));
        assert_eq!(b.targets, [id(3)]);
        assert!(!b.retain_open(&[id(1)]), "no receiver left");
        let mut b = Broadcast::new(id(1));
        b.toggle(id(2));
        assert!(!b.retain_open(&[id(2)]), "the source closed");
    }
}
