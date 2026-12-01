//! The `PROD` mark in the places beyond the sidebar: what a host picker row, a Start page
//! recent row, a Tab, a broadcast row and the status line say of a prod Host, asked of the
//! values they are drawn from.
#![allow(clippy::unwrap_used)]

use crate::connections::Connection;
use crate::host_description::HostDescription;
use crate::indicator::Dot;

fn saved(name: &str, host: &str, tags: &[&str]) -> Connection {
    Connection {
        name: name.into(),
        host: host.into(),
        port: 22,
        user: "deploy".into(),
        tags: tags.iter().map(|t| (*t).into()).collect(),
        ..Connection::default()
    }
}

mod host_rows {
    use super::*;

    #[test]
    fn a_picker_row_and_a_recent_row_read_the_name_then_production_then_the_address() {
        let prod = HostDescription::saved(&saved("web", "10.0.0.5", &["Prod"]), None);
        assert_eq!(prod.label(), "web, production, deploy@10.0.0.5");
        let plain = HostDescription::saved(&saved("web", "10.0.0.5", &["eu"]), None);
        assert_eq!(plain.label(), "web, deploy@10.0.0.5");
    }

    #[test]
    fn an_address_that_repeats_the_name_is_read_once_and_the_state_is_left_out() {
        let bare = HostDescription::unsaved("web", None, "web", 22, Some(Dot::Connected));
        assert_eq!(bare.label(), "web");
        let prod = HostDescription::saved(&saved("web", "web", &["prod"]), Some(Dot::Connected));
        assert_eq!(prod.label(), "web, production, deploy@web");
    }
}

mod tabs {
    use super::*;
    use crate::connections;
    use crate::shell::testing::TestShell;
    use crate::tabs::{self, TabInfo};

    /// `names` open as Tabs, in order, on idle Sessions: no dial runs. `connections` are saved.
    fn open(dir: &std::path::Path, saved: &[Connection], names: &[&str]) -> TestShell {
        connections::save(dir, saved).unwrap();
        let mut shell = TestShell::open(dir);
        for name in names {
            let spec = tern_ssh::ConnectSpec::parse("deploy@10.0.0.1").unwrap();
            shell.update(|s, window, cx| {
                s.open_tab(crate::session::Launch::SshIdle(spec), name, window, cx);
            });
        }
        shell.draw();
        shell
    }

    fn infos(shell: &mut TestShell) -> Vec<TabInfo> {
        shell.update(|s, window, cx| {
            let list = s.chrome_list(window, cx);
            s.tab_infos(&list, cx)
        })
    }

    fn catalog() -> Vec<Connection> {
        vec![
            saved("web", "10.0.0.5", &["prod"]),
            saved("staging", "10.0.0.6", &["preprod"]),
            saved("production-database-01", "10.0.0.7", &["PRODUCTION"]),
        ]
    }

    #[test]
    fn a_tab_is_prod_when_its_focused_panes_host_is_a_saved_prod_connection() {
        let dir = tempfile::tempdir().unwrap();
        // `scratch` was opened from an address typed into the picker: no Saved connection.
        let mut shell = open(dir.path(), &catalog(), &["web", "staging", "scratch"]);
        let prod: Vec<bool> = infos(&mut shell).iter().map(|i| i.prod).collect();
        assert_eq!(prod, [true, false, false]);
    }

    #[test]
    fn a_tab_named_by_the_person_is_still_prod_by_its_host() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(dir.path(), &catalog(), &["web"]);
        shell.update(|s, _, _| s.tabs.set_title(0, Some("deploys".into())));
        let info = infos(&mut shell).remove(0);
        assert!(info.prod);
        assert_eq!(tabs::tab_label(&info), "deploys, production");
    }

    #[test]
    fn a_split_tab_is_marked_by_its_focused_pane_not_by_the_other_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(dir.path(), &catalog(), &["web"]);
        let first = shell.read(|s, _| s.focused_pane().unwrap());
        let spec = tern_ssh::ConnectSpec::parse("deploy@10.0.0.2").unwrap();
        shell.update(|s, window, cx| {
            s.split_with(
                first,
                crate::split::Direction::Right,
                crate::session::Launch::SshIdle(spec),
                "staging",
                window,
                cx,
            );
        });
        // The new pane, on `staging`, has the focus; `web` is prod but out of focus.
        assert!(!infos(&mut shell)[0].prod);
    }

    #[test]
    fn a_prod_saved_connection_named_files_marks_no_files_tab() {
        let dir = tempfile::tempdir().unwrap();
        let catalog = [
            saved("Files", "10.0.0.8", &["prod"]),
            saved("staging", "10.0.0.6", &[]),
        ];
        let mut shell = open(dir.path(), &catalog, &["staging"]);
        shell.update(|s, window, cx| s.open_files_tab(None, window, cx));
        shell.update(|s, window, cx| {
            let list = s.chrome_list(window, cx);
            assert!(!s.active_host_is_prod(&list), "the status line");
            let prod: Vec<bool> = s.tab_infos(&list, cx).iter().map(|i| i.prod).collect();
            assert_eq!(prod, [false, false], "the Tab strip");
            let source = s.tabs.get(0).unwrap().id;
            let rows: Vec<bool> = s
                .broadcast_rows(source, &list, cx)
                .iter()
                .map(|r| r.prod)
                .collect();
            assert_eq!(rows, [false], "the broadcast list");
        });
    }

    #[test]
    fn a_prod_tab_says_production_straight_after_its_title() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(dir.path(), &catalog(), &["web", "staging"]);
        let labels: Vec<String> = infos(&mut shell).iter().map(tabs::tab_label).collect();
        assert_eq!(labels, ["web, production", "staging"]);
    }

    #[test]
    fn the_title_shortens_to_leave_room_for_the_mark() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(
            dir.path(),
            &[saved("production-database-01", "10.0.0.7", &["prod"])],
            &["production-database-01"],
        );
        let prod = infos(&mut shell).remove(0);
        assert_eq!(prod.title(), "pro…base-01");
        // The same name on a Host that is not prod keeps what it had.
        let plain = TabInfo {
            prod: false,
            ..prod
        };
        assert_eq!(plain.title(), "produ…-database-01");
    }
}

mod broadcast {
    use super::*;
    use crate::connections;
    use crate::shell::testing::TestShell;

    fn open(dir: &std::path::Path, names: &[&str]) -> TestShell {
        connections::save(
            dir,
            &[
                saved("web", "10.0.0.5", &["prod"]),
                saved("staging", "10.0.0.6", &["preprod"]),
            ],
        )
        .unwrap();
        let mut shell = TestShell::open(dir);
        for name in names {
            let spec = tern_ssh::ConnectSpec::parse("deploy@10.0.0.1").unwrap();
            shell.update(|s, window, cx| {
                s.open_tab(crate::session::Launch::SshIdle(spec), name, window, cx);
            });
        }
        shell.draw();
        shell
    }

    #[test]
    fn a_row_names_the_tab_then_production_when_its_focused_pane_is_on_a_prod_host() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(dir.path(), &["scratch", "web", "staging", "other"]);
        let rows = shell.update(|s, window, cx| {
            let list = s.chrome_list(window, cx);
            let source = s.tabs[0].id;
            s.broadcast_rows(source, &list, cx)
        });
        let seen: Vec<(String, bool, String)> = rows
            .iter()
            .map(|r| (r.label.clone(), r.prod, r.spoken()))
            .collect();
        assert_eq!(
            seen,
            [
                ("web".into(), true, "web, production".into()),
                ("staging".into(), false, "staging".into()),
                ("other".into(), false, "other".into()),
            ]
        );
    }

    #[test]
    fn a_row_is_marked_by_the_host_not_by_the_name_the_person_gave_the_tab() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(dir.path(), &["scratch", "web", "staging"]);
        shell.update(|s, _, _| {
            s.tabs.set_title(1, Some("staging".into()));
            s.tabs.set_title(2, Some("web".into()));
        });
        let rows = shell.update(|s, window, cx| {
            let list = s.chrome_list(window, cx);
            let source = s.tabs[0].id;
            s.broadcast_rows(source, &list, cx)
        });
        let seen: Vec<String> = rows.iter().map(|r| r.spoken()).collect();
        assert_eq!(seen, ["staging, production", "web"]);
    }

    #[test]
    fn the_source_is_not_listed_and_a_row_not_connected_says_so_without_losing_the_mark() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(dir.path(), &["web", "staging"]);
        let rows = shell.update(|s, window, cx| {
            let list = s.chrome_list(window, cx);
            let source = s.tabs[1].id;
            s.broadcast_rows(source, &list, cx)
        });
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].prod, rows[0].live), (true, false));
    }
}

mod status_line {
    use super::*;
    use crate::connections;
    use crate::shell::testing::TestShell;
    use crate::statusline;
    use crate::theme::Theme;
    use gpui::prelude::*;
    use gpui::{Context, IntoElement, Render, TestAppContext, VisualTestContext, Window, div};

    /// The status line over a terminal background, as the window draws it.
    struct Line {
        prod: bool,
    }

    impl Render for Line {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let t = Theme::zeron_dark();
            div().size_full().child(statusline::render(
                &t,
                statusline::Address {
                    label: "deploy@10.0.0.5",
                    prod: self.prod,
                },
                Dot::Connected,
                None,
                None,
                None,
                t.terminal_background,
            ))
        }
    }

    fn drawn(cx: &mut TestAppContext, prod: bool) -> Option<gpui::Bounds<gpui::Pixels>> {
        let window = cx.add_window(|_, _| Line { prod });
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        vcx.simulate_resize(gpui::size(gpui::px(600.), gpui::px(100.)));
        vcx.debug_bounds("status-line-prod")
    }

    #[gpui::test]
    fn a_prod_hosts_status_line_draws_the_mark_and_another_does_not(cx: &mut TestAppContext) {
        let mark = drawn(cx, true).unwrap();
        assert!(mark.size.width > gpui::px(0.));
        assert!(drawn(cx, false).is_none());
    }

    #[test]
    fn the_status_line_asks_the_active_tabs_focused_pane_host() {
        let dir = tempfile::tempdir().unwrap();
        connections::save(
            dir.path(),
            &[
                saved("web", "10.0.0.5", &["prod"]),
                saved("staging", "10.0.0.6", &["preprod"]),
            ],
        )
        .unwrap();
        let mut shell = TestShell::open(dir.path());
        for name in ["web", "staging", "scratch"] {
            let spec = tern_ssh::ConnectSpec::parse("deploy@10.0.0.1").unwrap();
            shell.update(|s, window, cx| {
                s.open_tab(crate::session::Launch::SshIdle(spec), name, window, cx);
            });
        }
        let mut answers = Vec::new();
        for slot in [0, 1, 2] {
            answers.push(shell.update(|s, window, cx| {
                s.tabs.activate(slot);
                let list = s.chrome_list(window, cx);
                s.active_host_is_prod(&list)
            }));
        }
        assert_eq!(answers, [true, false, false]);
        // A name the person gave a Tab says nothing of its Host.
        shell.update(|s, window, cx| {
            s.tabs.set_title(1, Some("web".into()));
            s.tabs.set_title(0, Some("staging".into()));
            s.tabs.activate(0);
            let list = s.chrome_list(window, cx);
            assert!(s.active_host_is_prod(&list));
            s.tabs.activate(1);
            assert!(!s.active_host_is_prod(&list));
        });
    }
}
