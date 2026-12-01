use super::*;

fn entry(name: &str, host: &str, port: u16) -> HostDescription {
    HostDescription::unsaved(name, Some("deploy"), host, port, None)
}

#[test]
fn meta_is_dropped_to_the_host_and_then_to_nothing_never_cut() {
    let ip = entry("prod", "103.50.205.106", 2022);
    // Wide row: the whole address.
    assert_eq!(
        fit_meta(&ip, 400., 12.).as_deref(),
        Some("103.50.205.106:2022")
    );
    // The default 256 sidebar: the port goes first.
    assert_eq!(
        fit_meta(&ip, 256. - 61., 12.).as_deref(),
        Some("103.50.205.106")
    );
    // Too narrow for even the host.
    assert_eq!(fit_meta(&ip, 120., 12.), None);
    // Nothing to say when the host only repeats the name.
    assert_eq!(fit_meta(&entry("web", "web", 22), 400., 12.), None);
}

#[test]
fn the_hover_tip_gives_the_full_address_whenever_the_row_does_not_show_it_whole() {
    let ip = entry("prod", "103.50.205.106", 2022);
    let tip_at = |inner: f32| tip(&ip, fit_meta(&ip, inner, 12.).as_deref());
    assert_eq!(tip_at(400.), None, "the whole address is on the row");
    assert_eq!(tip_at(256. - 61.), Some("deploy@103.50.205.106:2022"));
    assert_eq!(tip_at(120.), Some("deploy@103.50.205.106:2022"));
    let web = entry("web", "web", 22);
    assert_eq!(
        tip(&web, fit_meta(&web, 400., 12.).as_deref()),
        Some("deploy@web")
    );
}

#[test]
fn a_long_name_is_shortened_once_to_what_the_row_has_beside_its_address() {
    let name = "production-database-replica-01";
    // A wide row: the 26 a row keeps at most.
    assert_eq!(
        fit_name(name, 400., Some("10.0.0.5"), 11.),
        "producti…tabase-replica-01"
    );
    // The default sidebar, beside an address: (195 - 8 x 6.6) / 7.8 = 18 characters. The
    // gap before the address is already out of the inner width.
    assert_eq!(
        fit_name(name, 256. - 61., Some("10.0.0.5"), 11.),
        "produ…e-replica-01"
    );
    // With no address it takes the whole row.
    assert_eq!(fit_name(name, 256. - 61., None, 11.).chars().count(), 25);
    // A name that fits is left whole.
    assert_eq!(fit_name("web", 120., Some("10.0.0.5"), 11.), "web");
}

fn conn(name: &str, group: Option<&str>, tags: &[&str]) -> Connection {
    Connection {
        name: name.into(),
        host: "10.0.0.5".into(),
        port: 22,
        user: "deploy".into(),
        identity_file: None,
        group: group.map(Into::into),
        tags: tags.iter().map(|t| (*t).into()).collect(),
        ..Connection::default()
    }
}

#[test]
fn ungrouped_come_first_and_groups_sort_by_name_keeping_host_order() {
    let list = [
        conn("a", Some("Zeta"), &[]),
        conn("b", None, &[]),
        conn("c", Some("alpha"), &[]),
        conn("d", Some("Zeta"), &[]),
    ];
    let l = layout(&list);
    assert_eq!(l.ungrouped, vec![1]);
    assert_eq!(
        l.groups,
        vec![
            ("alpha".to_owned(), vec![2]),
            ("Zeta".to_owned(), vec![0, 3])
        ]
    );
}

#[test]
fn search_matches_tags_and_group_and_ranks_the_name_first() {
    let list = [
        conn("billing", Some("prod"), &["eu", "postgres"]),
        conn("postgres-main", None, &[]),
        conn("web", Some("staging"), &["nginx"]),
    ];
    // A tag finds a host whose name lacks it.
    assert_eq!(search("nginx", &list), vec![2]);
    assert_eq!(search("staging", &list), vec![2]);
    // A name match and a tag-only match are both found; the name match comes first.
    let list2 = [
        conn("db", Some("prod"), &["web"]),
        conn("web-frontend", None, &[]),
    ];
    assert_eq!(search("web", &list2), vec![1, 0]);
    let mut found = search("postgres", &list);
    found.sort_unstable();
    assert_eq!(found, vec![0, 1]);
    assert_eq!(search("zzz", &list), Vec::<usize>::new());
    assert_eq!(search("", &list), vec![0, 1, 2]);
}
