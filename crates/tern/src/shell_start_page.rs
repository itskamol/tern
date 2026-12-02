//! The Start page in the window: worked out from the window's own state, drawn from that value,
//! and what a click on each of its rows does. A recent row connects as a host picker row does;
//! a command row dispatches the command's own action, so it runs what its chord runs.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use super::{Shell, connections_ui};
use crate::chrome_list::StartInput;
use crate::commands::{self, ShortcutId};
use crate::host_description::HostDescription;
use crate::hover::{Accessible as _, HoverFade as _};
use crate::keymap::Keymap;
use crate::picker::host_row;
use crate::start_page::{StartPage, size};
use crate::theme::surface::{Fill, Ground};
use crate::theme::{Surface, TITLEBAR_HEIGHT, Text};

/// The width of the recent and command lists, when the Main area has room for it: the width of
/// the sheets tern lays over the Main area (quitting while copies run, a name that is taken).
const LIST_WIDTH: f32 = 420.;

impl Shell {
    /// What the Start page is worked out from, besides the Host descriptions: none while a Tab
    /// is open.
    pub(super) fn start_input<'a>(
        &'a self,
        recent: &'a [&'a str],
        window: &Window,
        cx: &'a App,
    ) -> Option<StartInput<'a>> {
        if self.tabs.active_tab().is_some() {
            return None;
        }
        Some(StartInput {
            recent,
            keymap: cx.global::<Keymap>(),
            height: f32::from(window.viewport_size().height) - TITLEBAR_HEIGHT,
            error: self.error.as_deref(),
        })
    }

    /// A click on a command row: the command runs as its chord runs it.
    pub(super) fn run_start_command(id: ShortcutId, window: &mut Window, cx: &mut App) {
        if let Some(action) = commands::by_id(id).and_then(|c| c.action) {
            window.dispatch_action(action(), cx);
        }
    }

    /// The Main area with no Tab open: the heading, the two buttons when the page says nothing is saved, the
    /// recent Hosts and the commands.
    pub(super) fn render_start_page(&self, page: &StartPage, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let heading = &page.heading;
        let detail_lines = heading.detail_lines();
        let recent = page
            .recent
            .iter()
            .enumerate()
            .map(|(ix, host)| self.recent_row(ix, host, cx))
            .collect::<Vec<_>>();
        let shown_recent = !page.recent.is_empty();
        // A command row is a sidebar row made a button: the filled row's layer under the
        // pointer.
        let command_surfaces = COMMAND_ROW;
        let commands = page
            .commands
            .iter()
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
                            .text_color(t.text_on_each(Text::Main, &command_surfaces))
                            .child(SharedString::from(row.chord.clone())),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(t.text_on_each(Text::Muted, &command_surfaces))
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
                    // Held to the lists' column, and centred in it, so a long reason wraps there.
                    .w(px(LIST_WIDTH))
                    .max_w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_center()
                    .gap(px(size::HEADING_GAP))
                    .child(
                        div()
                            .text_size(px(15.))
                            .line_height(px(size::TITLE_LINE))
                            .text_color(t.text_on(Text::Main, Surface::TERMINAL))
                            .child(heading.title),
                    )
                    .when_some(heading.detail.as_deref(), |el, d| {
                        el.child(
                            div()
                                .id("start-detail")
                                // Full column width: shrink-wrapping with `max_w_full()` +
                                // `text_ellipsis()` rounds the box down below the shaped line and
                                // truncates short single-line copy that fits inside 420 pt.
                                .w_full()
                                .text_sm()
                                .line_height(px(size::DETAIL_LINE))
                                .line_clamp(detail_lines)
                                .text_ellipsis()
                                .text_color(t.text_on(Text::Muted, Surface::TERMINAL))
                                // The reason is cut to the lines counted for it; the tip has it
                                // whole.
                                .when_some(heading.tip(), |el, tip| el.hint(tip.to_owned(), &t))
                                .child(SharedString::from(d.to_owned())),
                        )
                    }),
            )
            .when(page.nothing_saved, |el| {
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
        let name = host.name.clone();
        host_row(
            ("start-recent", ix),
            format!("start-recent-{ix}"),
            host,
            false,
            Ground::Terminal,
            &t,
        )
        .flex_shrink_0()
        .on_click(cx.listener(move |s, _, w, cx| s.pick_host_named(&name, w, cx)))
    }
}

/// A command row: on the Main area's ground at rest, the filled row's layer under the pointer.
const COMMAND_ROW: [Surface; 2] = [
    Surface::TERMINAL,
    Surface::on(Ground::Terminal, Fill::Filled),
];

#[cfg(test)]
mod colour_tests {
    use super::{COMMAND_ROW, Text};
    use crate::theme::tests::{every_look, ratio_on};

    #[test]
    fn a_command_rows_chord_and_name_hold_at_rest_and_under_the_pointer() {
        for t in every_look() {
            for text in [Text::Main, Text::Muted] {
                let color = t.text_on_each(text, &COMMAND_ROW);
                for on in COMMAND_ROW {
                    let r = ratio_on(&t, color, on);
                    assert!(r >= 4.5, "{:?} {text:?} on {on:?}: {r:.2}", t.look());
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    //! The Start page through the main window, opened on a folder the test passes in with Saved
    //! connections and a recent list: what it lists, and what a click on each row does.

    use std::path::Path;

    use gpui::{px, size};

    use super::super::Shell;
    use super::super::hostlist::Recent;
    use super::super::testing::TestShell;
    use crate::commands::ShortcutId;
    use crate::connections::{self, Connection};
    use crate::host_description::HostDescription;
    use crate::keymap::Keymap;
    use crate::start_page::StartPage;
    use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};

    /// A Host nothing answers at: a Session opened on it fails at once.
    fn host(name: &str) -> Connection {
        Connection {
            name: name.into(),
            host: "127.0.0.1".into(),
            port: 1,
            user: "deploy".into(),
            ..Connection::default()
        }
    }

    /// `web` and `db` are saved; `db` was opened first, then a Host since removed, then `web`.
    fn seed(dir: &Path) {
        connections::save(dir, &[host("web"), host("db")]).unwrap();
        let mut recent = Recent::default();
        recent.touch("db", 1);
        recent.touch("removed", 2);
        recent.touch("web", 3);
        recent.save(dir).unwrap();
    }

    fn page(shell: &mut TestShell) -> Option<StartPage> {
        shell.update(|s, window, cx| s.chrome_list(window, cx).start_page)
    }

    fn recent(page: &StartPage) -> Vec<String> {
        page.recent.iter().map(HostDescription::label).collect()
    }

    #[test]
    fn with_no_tab_the_start_page_lists_the_saved_recent_hosts_newest_first_and_the_commands() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        let mut shell = TestShell::open(dir.path());
        let page = page(&mut shell).unwrap();
        assert_eq!(
            recent(&page),
            ["web, deploy@127.0.0.1:1", "db, deploy@127.0.0.1:1"]
        );
        assert_eq!(
            page.commands.iter().map(|c| c.name).collect::<Vec<_>>(),
            [
                "New tab (pick a host)",
                "New connection",
                "Files tab",
                "Open settings"
            ]
        );
    }

    #[test]
    fn with_a_tab_open_there_is_no_start_page() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        SavedTabs {
            tabs: vec![SavedTab {
                kind: SavedKind::Ssh {
                    alias: "web".into(),
                },
                title: None,
            }],
            active: 0,
        }
        .save(dir.path())
        .unwrap();
        let mut shell = TestShell::open(dir.path());
        assert_eq!(page(&mut shell), None);
    }

    #[test]
    fn a_window_too_short_for_one_recent_row_lists_none_and_keeps_every_command() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        let mut shell = TestShell::open(dir.path());
        shell.resize(size(px(900.), px(250.)));
        let height = shell.update(|_, window, _| window.viewport_size().height);
        assert_eq!(height, px(250.));
        let page = page(&mut shell).unwrap();
        assert_eq!(recent(&page), Vec::<String>::new());
        assert_eq!(page.commands.len(), 4);
    }

    #[test]
    fn the_page_shows_a_chord_rebound_in_the_keymap_file() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        let mut keymap = Keymap::default();
        keymap.set(ShortcutId::HostPicker, "ctrl-alt-p");
        keymap.save(dir.path()).unwrap();
        let mut shell = TestShell::open(dir.path());
        let shown = if cfg!(target_os = "macos") {
            "⌃⌥P"
        } else {
            "Ctrl+Alt+P"
        };
        assert_eq!(page(&mut shell).unwrap().commands[0].chord, shown);
    }

    /// The window on `seed`'s folder after the command of the page's row `at` ran, with the folder
    /// it keeps its files in, which lives as long as the window. The command is the one the row
    /// carries, as a click on it runs it.
    fn after_command(at: usize) -> (TestShell, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        let mut shell = TestShell::open(dir.path());
        shell.draw();
        let id = page(&mut shell).unwrap().commands[at].id;
        shell.update(|_, window, cx| Shell::run_start_command(id, window, cx));
        (shell, dir)
    }

    #[test]
    fn the_new_tab_row_s_command_opens_the_host_picker() {
        let (shell, _dir) = after_command(0);
        assert!(shell.read(|s, _| s.picker.is_some()));
    }

    #[test]
    fn the_new_connection_row_s_command_opens_the_connection_form() {
        let (shell, _dir) = after_command(1);
        assert!(shell.read(|s, _| s.form.is_some()));
    }

    #[test]
    fn the_files_tab_row_s_command_opens_the_files_tab() {
        let (shell, _dir) = after_command(2);
        assert!(shell.read(|s, _| s.tabs.active_tab().is_some_and(|t| !t.is_session())));
    }

    #[test]
    fn the_open_settings_row_s_command_opens_settings() {
        let (shell, _dir) = after_command(3);
        assert!(shell.read(|s, _| s.in_settings()));
    }

    #[test]
    fn a_prod_host_among_the_recent_ones_is_marked_and_read_as_production() {
        let dir = tempfile::tempdir().unwrap();
        let prod = Connection {
            tags: vec!["prod".into()],
            ..host("web")
        };
        connections::save(dir.path(), &[prod, host("db")]).unwrap();
        let mut opened = Recent::default();
        opened.touch("db", 1);
        opened.touch("web", 2);
        opened.save(dir.path()).unwrap();
        let mut shell = TestShell::open(dir.path());
        let page = page(&mut shell).unwrap();
        assert_eq!(
            page.recent.iter().map(|h| h.prod).collect::<Vec<_>>(),
            [true, false]
        );
        assert_eq!(
            recent(&page),
            [
                "web, production, deploy@127.0.0.1:1",
                "db, deploy@127.0.0.1:1"
            ]
        );
    }

    #[test]
    fn connecting_a_recent_host_opens_a_tab_on_it_and_makes_it_the_newest() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        let mut shell = TestShell::open(dir.path());
        shell.update(|s, window, cx| s.pick_host_named("db", window, cx));
        assert_eq!(
            shell.read(|s, _| s
                .tabs
                .iter()
                .map(|t| t.front().host.clone())
                .collect::<Vec<_>>()),
            ["db"]
        );
        assert_eq!(shell.read(|s, _| s.recent_aliases())[0], "db");
    }

    #[test]
    fn a_row_finds_its_host_by_name_wherever_the_list_holds_it_by_the_time_of_the_click() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        let mut shell = TestShell::open(dir.path());
        let place = |shell: &mut TestShell, name: &str| {
            shell.read(|s, cx| s.host_named(name, cx).map(|(ix, host)| (ix, host.alias)))
        };
        assert_eq!(place(&mut shell, "db"), Some((1, "db".into())));
        // The first Host is dragged below the second between the frame and the click.
        shell.update(|s, _, cx| s.move_host(0, &connections::Spot::EndOf(None), cx));
        assert_eq!(place(&mut shell, "db"), Some((0, "db".into())));
        assert_eq!(place(&mut shell, "web"), Some((1, "web".into())));
        assert_eq!(place(&mut shell, "removed"), None);
    }
}
