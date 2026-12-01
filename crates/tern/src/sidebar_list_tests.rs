//! Tests for the sidebar's unified list in `ChromeList`: order, group headers, folded groups,
//! keyboard ↑/↓ movement, and grouped vs ungrouped row width/address fitting.
#![allow(clippy::unwrap_used)]

use crate::chrome_list::tests::chrome_list as chrome;
use crate::chrome_list::{RowFill, SidebarInput};
use crate::connections::{self, Connection};
use crate::host_live::HostLive;
use crate::shell::testing::TestShell;

fn empty_live() -> HostLive {
    HostLive::default()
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
    let open = chrome(&all, &live, &input("", &[], None, 256., false));
    assert!(!open.sidebar.searching);
    assert_eq!(
        open.sidebar
            .rows()
            .map(|r| open.host(r).name.as_str())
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
    let list = chrome(&all, &live, &input("", &folded_prod, None, 256., false));
    assert_eq!(
        list.sidebar
            .rows()
            .map(|r| list.host(r).name.as_str())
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
    let list = chrome(&all, &live, &input("", &folded_build, Some(1), 256., false));
    assert_eq!(list.sidebar.visible_order(), [1, 0, 2]);
    assert_eq!(
        list.sidebar
            .rows()
            .map(|r| (list.host(r).name.as_str(), r.fill))
            .collect::<Vec<_>>(),
        [
            ("laptop", RowFill::None),
            ("web", RowFill::Selected),
            ("db", RowFill::None),
        ]
    );

    // With a search query: matches inside a folded group show in a flat list, and all saved
    // hosts remain in `hosts` for the host picker.
    let searched = chrome(
        &all,
        &live,
        &input("web", &folded_prod, Some(0), 256., false),
    );
    assert!(searched.sidebar.searching);
    assert!(searched.sidebar.groups.is_empty());
    assert_eq!(searched.sidebar.visible_order(), [0]);
    assert_eq!(searched.sidebar.ungrouped[0].fill, RowFill::Selected);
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
            let list = s.chrome_list(window, cx);
            list.sidebar
                .rows()
                .find(|r| r.fill == RowFill::Selected)
                .map(|r| list.host(r).name.clone())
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

#[test]
fn a_grouped_row_drops_an_address_that_fits_ungrouped_at_the_same_sidebar_width() {
    let live = empty_live();

    // Narrowest sidebar width (224 px), 2x (11 px meta):
    // ungrouped inner = 224 - 61 = 163 (55% = 89.65), grouped inner = 163 - 12 = 151 (55% = 83.05).
    // "103.50.20.106" is 13 chars = 85.8 px: fits ungrouped, does not fit grouped.
    let narrow = [
        conn("plain", "103.50.20.106", 22, None),
        conn("nested", "103.50.20.106", 22, Some("ops")),
    ];
    let list = chrome(&narrow, &live, &input("", &[], None, 224., false));
    let plain = &list.sidebar.ungrouped[0];
    let nested = &list.sidebar.groups[0].rows[0];
    assert_eq!(plain.address.as_deref(), Some("103.50.20.106"));
    assert_eq!(plain.tip, None);
    assert_eq!(nested.address, None);
    assert_eq!(nested.tip.as_deref(), Some("deploy@103.50.20.106"));

    // Default sidebar width (256 px), 1x (12 px meta):
    // ungrouped inner = 195 (55% = 107.25), grouped inner = 183 (55% = 100.65).
    // "103.50.205.106" is 14 chars = 100.8 px: fits ungrouped, dropped grouped so the long name keeps room.
    // Two Saved connections never share a name, so the grouped one's ends in 02.
    let long = "production-database-replica-01";
    let long_grouped = "production-database-replica-02";
    let wide = [
        conn(long, "103.50.205.106", 22, None),
        conn(long_grouped, "103.50.205.106", 22, Some("ops")),
    ];
    let list = chrome(&wide, &live, &input("", &[], None, 256., true));
    let plain = &list.sidebar.ungrouped[0];
    let nested = &list.sidebar.groups[0].rows[0];
    assert_eq!(plain.address.as_deref(), Some("103.50.205.106"));
    assert_eq!(nested.address, None);
    assert!(
        nested.name.chars().count() > plain.name.chars().count(),
        "dropping the address lets the grouped name keep room: grouped={:?} ungrouped={:?}",
        nested.name,
        plain.name
    );

    // When a short address still fits grouped, the grouped name shortens further for the 12 px indent.
    let short_addr = [
        conn(long, "10.0.0.5", 22, None),
        conn(long_grouped, "10.0.0.5", 22, Some("ops")),
    ];
    let list = chrome(&short_addr, &live, &input("", &[], None, 256., false));
    assert_eq!(list.sidebar.ungrouped[0].name, "produ…e-replica-01");
    assert_eq!(list.sidebar.groups[0].rows[0].name, "produ…replica-02");
}

#[test]
fn a_grouped_row_drops_its_port_before_its_host_and_never_cuts_an_address() {
    let live = empty_live();
    let hosts = [
        conn("plain", "10.0.0.100", 22222, None),
        conn("nested", "10.0.0.100", 22222, Some("ops")),
    ];

    // At 256 px (2x): "10.0.0.100:22222" (16 chars = 105.6 px) fits ungrouped (107.25)
    // but exceeds grouped (100.65), so the grouped row falls back to the bare host.
    let list = chrome(&hosts, &live, &input("", &[], None, 256., false));
    assert_eq!(
        list.sidebar.ungrouped[0].address.as_deref(),
        Some("10.0.0.100:22222")
    );
    assert_eq!(list.sidebar.ungrouped[0].tip, None);
    assert_eq!(
        list.sidebar.groups[0].rows[0].address.as_deref(),
        Some("10.0.0.100")
    );
    assert_eq!(
        list.sidebar.groups[0].rows[0].tip.as_deref(),
        Some("deploy@10.0.0.100:22222")
    );

    // Narrow enough that even the bare host ("10.0.0.100" = 66 px) exceeds grouped budget (58.85):
    // dropped completely, never truncated.
    let tighter = chrome(&hosts, &live, &input("", &[], None, 180., false));
    assert_eq!(tighter.sidebar.groups[0].rows[0].address, None);
    assert_eq!(
        tighter.sidebar.groups[0].rows[0].tip.as_deref(),
        Some("deploy@10.0.0.100:22222")
    );
}

#[test]
fn a_search_match_for_a_grouped_host_is_unindented_and_gets_the_ungrouped_width() {
    let live = empty_live();
    let hosts = [conn("nested", "103.50.20.106", 22, Some("ops"))];
    let list = chrome(&hosts, &live, &input("nested", &[], None, 224., false));
    assert!(list.sidebar.searching);
    assert_eq!(
        list.sidebar.ungrouped[0].address.as_deref(),
        Some("103.50.20.106")
    );
}

#[test]
fn a_query_of_only_spaces_lists_the_hosts_as_if_nothing_was_typed() {
    let live = empty_live();
    let all = [
        conn("web", "10.0.0.1", 22, Some("prod")),
        conn("laptop", "10.0.0.2", 22, None),
    ];
    let blank = chrome(&all, &live, &input("  ", &[], None, 256., false));
    let untouched = chrome(&all, &live, &input("", &[], None, 256., false));
    assert!(!blank.sidebar.searching, "spaces are not a search");
    assert_eq!(blank.sidebar, untouched.sidebar);
    assert_eq!(blank.sidebar.groups.len(), 1, "the groups are still shown");
}
