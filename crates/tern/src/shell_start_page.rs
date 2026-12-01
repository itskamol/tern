//! The Start page in the window: worked out from the window's own state, drawn from that value,
//! and what a click on each of its rows does. A recent row connects as a host picker row does;
//! a command row dispatches the command's own action, so it runs what its chord runs.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use super::{Shell, connections_ui};
use crate::commands::{self, ShortcutId};
use crate::host_description::HostDescription;
use crate::hover::HoverFade as _;
use crate::keymap::Keymap;
use crate::prod_mark;
use crate::start_page::{StartPage, size};
use crate::theme::surface::{Fill, Ground};
use crate::theme::{Surface, TITLEBAR_HEIGHT, Text};

/// The width of the recent and command lists, when the Main area has room for it: the width of
/// the sheets tern lays over the Main area (quitting while copies run, a name that is taken).
const LIST_WIDTH: f32 = 420.;

impl Shell {
    /// The Start page as it is drawn now; none while a Tab is open.
    pub(super) fn start_page(&self, window: &Window, cx: &App) -> Option<StartPage> {
        if self.tabs.active_tab().is_some() {
            return None;
        }
        let recent: Vec<&str> = self.hostlist.recent.aliases().collect();
        Some(StartPage::of(
            Self::saved(cx).list(),
            &recent,
            cx.global::<Keymap>(),
            f32::from(window.viewport_size().height) - TITLEBAR_HEIGHT,
            self.error.as_deref(),
        ))
    }

    /// A click on a recent row: the Host is connected to, as a click in the host picker does.
    pub(super) fn connect_recent(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(host) = self.hosts(cx).iter().find(|h| h.alias == name).cloned() {
            self.pick_host(&host, window, cx);
        }
    }

    /// A click on a command row: the command runs as its chord runs it.
    pub(super) fn run_start_command(id: ShortcutId, window: &mut Window, cx: &mut App) {
        if let Some(action) = commands::by_id(id).and_then(|c| c.action) {
            window.dispatch_action(action(), cx);
        }
    }

    /// The Main area with no Tab open: the heading, the two buttons when nothing is saved, the
    /// recent Hosts and the commands.
    pub(super) fn render_start_page(&self, page: StartPage, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let heading = page.heading;
        let detail_lines = heading.detail_lines();
        let recent = page
            .recent
            .iter()
            .enumerate()
            .map(|(ix, host)| self.recent_row(ix, host, cx))
            .collect::<Vec<_>>();
        let shown_recent = !page.recent.is_empty();
        // A command row is a sidebar row made a button: the filled row's layer under the
        // pointer, so its texts are asked on that surface.
        let command_surface = Surface::on(Ground::Terminal, Fill::Filled);
        let commands = page
            .commands
            .into_iter()
            .enumerate()
            .map(|(ix, row)| {
                let id = row.id;
                div()
                    .id(("start-command", ix))
                    .role(Role::Button)
                    .aria_label(row.name)
                    .h(px(size::COMMAND_ROW))
                    .px(px(8.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .cursor_pointer()
                    .hover_fade(
                        format!("start-command-{ix}"),
                        gpui::transparent_black(),
                        t.layer(Fill::Filled),
                    )
                    .on_click(cx.listener(move |_, _, w, cx| Self::run_start_command(id, w, cx)))
                    .child(
                        div()
                            .min_w(px(44.))
                            .flex()
                            .justify_end()
                            .text_sm()
                            .text_color(t.text_on(Text::Main, command_surface))
                            .child(SharedString::from(row.chord)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(t.text_on(Text::Muted, command_surface))
                            .child(row.name),
                    )
            })
            .collect::<Vec<_>>();
        let list = || {
            div()
                .w(px(LIST_WIDTH))
                .max_w_full()
                .flex()
                .flex_col()
                .flex_shrink_0()
        };
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(size::GAP))
            .py(px(size::MARGIN))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(size::HEADING_GAP))
                    .child(
                        div()
                            .text_size(px(15.))
                            .line_height(px(size::TITLE_LINE))
                            .text_color(t.text_on(Text::Main, Surface::TERMINAL))
                            .child(heading.title),
                    )
                    .when_some(heading.detail, |el, d| {
                        el.child(
                            div()
                                .text_sm()
                                .line_height(px(size::DETAIL_LINE))
                                .line_clamp(detail_lines)
                                .text_ellipsis()
                                .text_color(t.text_on(Text::Muted, Surface::TERMINAL))
                                .child(SharedString::from(d)),
                        )
                    }),
            )
            .when(Self::saved(cx).hosts().is_empty(), |el| {
                el.child(
                    div()
                        .h(px(size::BUTTON))
                        .flex()
                        .gap(px(8.))
                        .child(
                            connections_ui::button_on(
                                Ground::Terminal,
                                "start-page-new",
                                "New connection",
                                true,
                                &t,
                            )
                            .on_click(cx.listener(|s, _, w, cx| s.open_form(None, None, w, cx))),
                        )
                        .child(
                            connections_ui::button_on(
                                Ground::Terminal,
                                "start-page-import",
                                "Import from ~/.ssh/config…",
                                false,
                                &t,
                            )
                            .on_click(cx.listener(|s, _, w, cx| s.open_import(w, cx))),
                        ),
                )
            })
            .when(shown_recent, |el| {
                el.child(
                    list()
                        .flex_shrink(1.)
                        .min_h_0()
                        .overflow_hidden()
                        .gap(px(size::RECENT_GAP))
                        .children(recent),
                )
            })
            .child(list().gap(px(size::COMMAND_GAP)).children(commands))
            .into_any_element()
    }

    /// A recent Host, drawn as its host picker row, on the Main area's ground.
    fn recent_row(
        &self,
        ix: usize,
        host: &HostDescription,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let under_pointer = Surface::on(Ground::Terminal, Fill::Active);
        let name = host.name.clone();
        div()
            .id(("start-recent", ix))
            .role(Role::Button)
            .aria_label(host.label())
            .px(px(12.))
            .py(px(size::RECENT_PAD_Y))
            .min_h(px(size::RECENT_MIN))
            .rounded(px(10.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .hover_fade(
                format!("start-recent-{ix}"),
                gpui::transparent_black(),
                t.row_active,
            )
            .on_click(cx.listener(move |s, _, w, cx| s.connect_recent(&name, w, cx)))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(prod_mark::GAP))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text_on(Text::Main, under_pointer))
                            .child(SharedString::from(host.name.clone())),
                    )
                    .when(host.prod, |el| el.child(prod_mark::mark(&t))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(t.text_on(Text::Muted, under_pointer))
                    .child(SharedString::from(host.address.clone())),
            )
    }
}

#[cfg(test)]
#[path = "shell_start_page_tests.rs"]
mod tests;
