//! The sidebar's layout of the Saved connections: which come first, how groups sort, and how a
//! search ranks them.

use super::*;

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
