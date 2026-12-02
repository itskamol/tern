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
    use crate::tabs::TabInfo;

    /// `names` open as Tabs, in order, on idle Sessions: no dial runs. `connections` are saved.
    fn open(dir: &std::path::Path, saved: &[Connection], names: &[&str]) -> TestShell {
        connections::save(dir, saved).unwrap();
        let mut shell = TestShell::open(dir);
        for name in names {
            let spec = crate::shell::testing::spec("deploy@10.0.0.1");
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
        assert_eq!(info.label(), "deploys");
        assert!(info.prod);
    }

    #[test]
    fn a_split_tab_is_marked_by_its_focused_pane_not_by_the_other_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(dir.path(), &catalog(), &["web"]);
        let first = shell.read(|s, _| s.focused_pane().unwrap());
        let spec = crate::shell::testing::spec("deploy@10.0.0.2");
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
            let source = s.tabs.get(0).unwrap().focused();
            let rows = s.broadcast_rows(source, &list, cx);
            assert!(rows.is_empty(), "a Files tab is not a broadcast target");
        });
    }

    #[test]
    fn a_prod_tab_s_title_is_cut_once_in_the_middle_to_eighteen_characters() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(
            dir.path(),
            &[saved("production-database-01", "10.0.0.7", &["prod"])],
            &["production-database-01"],
        );
        let prod = infos(&mut shell).remove(0);
        assert!(prod.prod);
        assert_eq!(prod.title(), "produ…-database-01");
        assert_eq!(prod.title().chars().count(), 18);
    }
}

mod broadcast {
    use super::*;
    use crate::connections;
    use crate::shell::broadcast_ui::BroadcastRow;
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
            let spec = crate::shell::testing::spec("deploy@10.0.0.1");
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
            let source = s.tabs[0].focused();
            s.broadcast_rows(source, &list, cx)
        });
        let seen: Vec<(String, bool, String)> = rows
            .iter()
            .map(|r| (r.label.clone(), r.prod, r.spoken()))
            .collect();
        assert_eq!(
            seen,
            [
                ("web".into(), true, "web, production, not connected".into()),
                ("staging".into(), false, "staging, not connected".into()),
                ("other".into(), false, "other, not connected".into()),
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
            let source = s.tabs[0].focused();
            s.broadcast_rows(source, &list, cx)
        });
        let seen: Vec<String> = rows.iter().map(|r| r.spoken()).collect();
        assert_eq!(
            seen,
            ["staging, production, not connected", "web, not connected"]
        );
    }

    #[test]
    fn two_names_that_differ_only_at_their_end_stay_apart_in_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(dir.path(), &["scratch", "other", "another"]);
        shell.update(|s, _, _| {
            s.tabs.set_title(1, Some("production-database-01".into()));
            s.tabs.set_title(2, Some("production-database-02".into()));
        });
        let rows = shell.update(|s, window, cx| {
            let list = s.chrome_list(window, cx);
            let source = s.tabs[0].focused();
            s.broadcast_rows(source, &list, cx)
        });
        let titles: Vec<String> = rows.iter().map(BroadcastRow::title).collect();
        // Cut once, in the middle, as a Tab cuts it: the end the names differ at stays.
        assert_eq!(titles, ["produ…-database-01", "produ…-database-02"]);
    }

    #[test]
    fn the_source_is_not_listed() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(dir.path(), &["web", "staging"]);
        let rows = shell.update(|s, window, cx| {
            let list = s.chrome_list(window, cx);
            let source = s.tabs[1].focused();
            s.broadcast_rows(source, &list, cx)
        });
        assert_eq!(rows.iter().map(|r| r.ix).collect::<Vec<_>>(), [0]);
        assert_eq!(rows[0].label, "web");
    }

    #[test]
    fn a_row_not_connected_says_so_without_losing_the_mark() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(dir.path(), &["web", "staging"]);
        let rows = shell.update(|s, window, cx| {
            let list = s.chrome_list(window, cx);
            let source = s.tabs[1].focused();
            s.broadcast_rows(source, &list, cx)
        });
        assert_eq!(rows[0].spoken(), "web, production, not connected");
        assert!(rows[0].prod && !rows[0].live);
    }

    #[test]
    fn a_row_that_is_connected_is_read_without_the_words_not_connected() {
        // The Sessions these window tests open are idle, never connected, so the row is built by
        // hand: the value the list draws from.
        let row = |label: &str, prod: bool, live: bool| BroadcastRow {
            id: 0,
            ix: 0,
            label: label.into(),
            prod,
            live,
            on: false,
        };
        assert_eq!(row("web", true, true).spoken(), "web, production");
        assert_eq!(row("staging", false, true).spoken(), "staging");
        assert_eq!(
            row("staging", false, false).spoken(),
            "staging, not connected"
        );
    }

    /// `web` (prod) and `staging` as one Tab split in two, `focus_web` saying which pane holds
    /// the focus, beside a second Tab `scratch` to broadcast from.
    fn split(dir: &std::path::Path, focus_web: bool) -> TestShell {
        let mut shell = open(dir, &["scratch", "web"]);
        let first = shell.read(|s, _| s.focused_pane().unwrap());
        let spec = crate::shell::testing::spec("deploy@10.0.0.2");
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
        if focus_web {
            shell.update(|s, window, cx| s.focus_pane(first, window, cx));
        }
        shell
    }

    #[test]
    fn a_split_tab_lists_each_pane_with_its_own_prod_mark() {
        for focus_web in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let mut shell = split(dir.path(), focus_web);
            let rows = shell.update(|s, window, cx| {
                let list = s.chrome_list(window, cx);
                let source = s.tabs[0].focused();
                s.broadcast_rows(source, &list, cx)
            });
            let seen: Vec<(String, bool)> =
                rows.iter().map(|r| (r.label.clone(), r.prod)).collect();
            assert_eq!(
                seen,
                [("web".into(), true), ("staging".into(), false)],
                "focus on web: {focus_web}"
            );
        }
    }

    #[test]
    fn a_lone_split_tab_lists_its_sibling_pane_and_numbers_duplicate_hosts() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = open(dir.path(), &["web"]);
        let first = shell.read(|s, _| s.focused_pane().unwrap());
        let spec = crate::shell::testing::spec("deploy@10.0.0.2");
        shell.update(|s, window, cx| {
            s.split_with(
                first,
                crate::split::Direction::Right,
                crate::session::Launch::SshIdle(spec),
                "staging",
                window,
                cx,
            );
            s.focus_pane(first, window, cx);
        });
        let rows = shell.update(|s, window, cx| {
            let list = s.chrome_list(window, cx);
            s.broadcast_rows(first, &list, cx)
        });
        assert_eq!(
            rows.iter()
                .map(|r| (r.label.clone(), r.prod))
                .collect::<Vec<_>>(),
            [("staging".into(), false)]
        );

        // Adding a second pane on the same host numbers both in reading order.
        let spec2 = crate::shell::testing::spec("deploy@10.0.0.5");
        shell.update(|s, window, cx| {
            s.split_with(
                first,
                crate::split::Direction::Down,
                crate::session::Launch::SshIdle(spec2),
                "web",
                window,
                cx,
            );
            s.focus_pane(first, window, cx);
        });
        let rows = shell.update(|s, window, cx| {
            let list = s.chrome_list(window, cx);
            s.broadcast_rows(first, &list, cx)
        });
        assert_eq!(
            rows.iter()
                .map(|r| (r.label.clone(), r.prod))
                .collect::<Vec<_>>(),
            [("web #2".into(), true), ("staging".into(), false)]
        );
    }
}

mod status_line {
    use super::*;
    use crate::connections;
    use crate::shell::testing::TestShell;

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
            let spec = crate::shell::testing::spec("deploy@10.0.0.1");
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

    #[test]
    fn the_status_line_of_a_split_tab_asks_the_host_of_its_focused_pane() {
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
        let open = |shell: &mut TestShell, name: &str| {
            let spec = crate::shell::testing::spec("deploy@10.0.0.1");
            shell.update(|s, window, cx| {
                s.open_tab(crate::session::Launch::SshIdle(spec), name, window, cx);
            });
        };
        open(&mut shell, "web");
        let web = shell.read(|s, _| s.focused_pane().unwrap());
        let spec = crate::shell::testing::spec("deploy@10.0.0.2");
        shell.update(|s, window, cx| {
            s.split_with(
                web,
                crate::split::Direction::Right,
                crate::session::Launch::SshIdle(spec),
                "staging",
                window,
                cx,
            );
        });
        let asks = |shell: &mut TestShell| {
            shell.update(|s, window, cx| {
                let list = s.chrome_list(window, cx);
                s.active_host_is_prod(&list)
            })
        };
        assert!(!asks(&mut shell), "the new pane, on staging, has the focus");
        shell.update(|s, window, cx| s.focus_pane(web, window, cx));
        assert!(asks(&mut shell), "the focus is back on web");
    }
}
