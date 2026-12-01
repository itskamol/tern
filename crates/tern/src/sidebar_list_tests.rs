//! Tests for the sidebar's unified list in `ChromeList`: order, group headers, folded groups,
//! keyboard ↑/↓ movement, and grouped vs ungrouped row width/address fitting.
#![allow(clippy::unwrap_used)]

use crate::chrome_list::{ChromeList, Fill, SidebarInput};
use crate::connections::{self, Connection};
use crate::host_live::HostLive;
use crate::shell::testing::TestShell;
use crate::tab_set::{TabSet, TabStore};
use crate::tabs_store::SavedTabs;

struct Nowhere;

impl TabStore for Nowhere {
    fn save(&self, _: &SavedTabs) {}
}

fn empty_live() -> HostLive {
    let tabs = TabSet::<crate::tab_set::tests::P>::new(Box::new(Nowhere), false);
    HostLive::of(&tabs, |p| Some(p.state))
}

fn conn(name: &str, host: &str, port: u16, group: Option<&str>) -> Connection {
    Connection {
        name: name.into(),
        host: host.into(),
        port,
        user: "deploy".into(),
        group: group.map(Into::into),
        ..Connection::default()
    }
}

fn input<'a>(
    query: &'a str,
    folded: &'a [String],
    cursor: Option<usize>,
    width: f32,
    low_dpi: bool,
) -> SidebarInput<'a> {
    SidebarInput {
        query,
        folded,
        cursor,
        width,
        low_dpi,
    }
}

#[test]
fn folded_groups_are_left_out_of_both_the_drawn_list_and_arrow_order() {
    let all = [
        conn("web", "10.0.0.1", 22, Some("prod")),
        conn("laptop", "10.0.0.2", 22, None),
        conn("db", "10.0.0.3", 22, Some("prod")),
        conn("ci", "10.0.0.4", 22, Some("build")),
    ];
    let live = empty_live();

    // Nothing folded: ungrouped first, then groups sorted by name, hosts in saved order.
    let open = ChromeList::of(&all, &live, &input("", &[], None, 256., false));
    assert!(!open.sidebar.searching);
    assert_eq!(
        open.sidebar
            .rows()
            .map(|r| r.host.name.as_str())
            .collect::<Vec<_>>(),
        ["laptop", "ci", "web", "db"]
    );
    assert_eq!(open.sidebar.visible_order(), [1, 3, 0, 2]);
    assert_eq!(
        open.sidebar
            .groups
            .iter()
            .map(|g| (g.name.as_str(), g.count, g.folded, g.rows.len()))
            .collect::<Vec<_>>(),
        [("build", 1, false, 1), ("prod", 2, false, 2)]
    );

    // Fold "prod": header keeps its count, rows are omitted from both drawing and ↑/↓ order.
    let folded_prod = [String::from("prod")];
    let list = ChromeList::of(&all, &live, &input("", &folded_prod, None, 256., false));
    assert_eq!(
        list.sidebar
            .rows()
            .map(|r| r.host.name.as_str())
            .collect::<Vec<_>>(),
        ["laptop", "ci"]
    );
    assert_eq!(list.sidebar.visible_order(), [1, 3]);
    assert_eq!(
        list.sidebar
            .groups
            .iter()
            .map(|g| (g.name.as_str(), g.count, g.folded, g.rows.len()))
            .collect::<Vec<_>>(),
        [("build", 1, false, 1), ("prod", 2, true, 0)]
    );

    // Fold "build" and put ↑/↓ cursor at position 1: skips folded "build" and lights "web".
    let folded_build = [String::from("build")];
    let list = ChromeList::of(&all, &live, &input("", &folded_build, Some(1), 256., false));
    assert_eq!(list.sidebar.visible_order(), [1, 0, 2]);
    assert_eq!(
        list.sidebar
            .rows()
            .map(|r| (r.host.name.as_str(), r.fill))
            .collect::<Vec<_>>(),
        [
            ("laptop", Fill::None),
            ("web", Fill::Selected),
            ("db", Fill::None),
        ]
    );

    // With a search query: matches inside a folded group show in a flat list, and all saved
    // hosts remain in `hosts` for the host picker.
    let searched = ChromeList::of(
        &all,
        &live,
        &input("web", &folded_prod, Some(0), 256., false),
    );
    assert!(searched.sidebar.searching);
    assert!(searched.sidebar.groups.is_empty());
    assert_eq!(searched.sidebar.visible_order(), [0]);
    assert_eq!(searched.sidebar.ungrouped[0].fill, Fill::Selected);
    assert_eq!(searched.hosts.len(), 4);
}

#[test]
fn up_and_down_arrows_in_the_window_walk_the_drawn_list_skipping_folded_groups() {
    let dir = tempfile::tempdir().unwrap();
    connections::save(
        dir.path(),
        &[
            conn("web", "10.0.0.1", 22, Some("prod")),
            conn("laptop", "10.0.0.2", 22, None),
            conn("db", "10.0.0.3", 22, Some("prod")),
            conn("ci", "10.0.0.4", 22, Some("build")),
        ],
    )
    .unwrap();

    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| {
        s.toggle_group("build", cx);
        s.focus_search(window, cx);
    });
    shell.draw();

    let selected_name = |shell: &mut TestShell| {
        shell.update(|s, window, cx| {
            s.chrome_list(window, cx)
                .sidebar
                .rows()
                .find(|r| r.fill == Fill::Selected)
                .map(|r| r.host.name.clone())
        })
    };

    assert_eq!(selected_name(&mut shell).as_deref(), Some("laptop"));

    // Down skips the folded "build" group and moves straight to "web" in "prod".
    shell.dispatch_keystroke("down");
    assert_eq!(selected_name(&mut shell).as_deref(), Some("web"));

    shell.dispatch_keystroke("down");
    assert_eq!(selected_name(&mut shell).as_deref(), Some("db"));

    // Past the last visible row stays at the end.
    shell.dispatch_keystroke("down");
    assert_eq!(selected_name(&mut shell).as_deref(), Some("db"));

    // Up returns to "web".
    shell.dispatch_keystroke("up");
    assert_eq!(selected_name(&mut shell).as_deref(), Some("web"));
}
