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

    /// The window on `seed`'s folder after the command of the row `id` ran, with the folder it
    /// keeps its files in, which lives as long as the window.
    fn after_command(id: ShortcutId) -> (TestShell, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        let mut shell = TestShell::open(dir.path());
        shell.draw();
        shell.update(|_, window, cx| Shell::run_start_command(id, window, cx));
        (shell, dir)
    }

    #[test]
    fn the_new_tab_row_s_command_opens_the_host_picker() {
        let (shell, _dir) = after_command(ShortcutId::HostPicker);
        assert!(shell.read(|s, _| s.picker.is_some()));
    }

    #[test]
    fn the_new_connection_row_s_command_opens_the_connection_form() {
        let (shell, _dir) = after_command(ShortcutId::NewConnection);
        assert!(shell.read(|s, _| s.form.is_some()));
    }

    #[test]
    fn the_files_tab_row_s_command_opens_the_files_tab() {
        let (shell, _dir) = after_command(ShortcutId::BrowseFiles);
        assert!(shell.read(|s, _| s.tabs.active_tab().is_some_and(|t| !t.is_session())));
    }

    #[test]
    fn the_open_settings_row_s_command_opens_settings() {
        let (shell, _dir) = after_command(ShortcutId::Settings);
        assert!(shell.read(|s, _| s.in_settings()));
    }

    #[test]
    fn connecting_a_recent_host_opens_a_tab_on_it_and_makes_it_the_newest() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        let mut shell = TestShell::open(dir.path());
        shell.update(|s, window, cx| s.connect_recent("db", window, cx));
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
}
