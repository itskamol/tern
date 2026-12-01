#![allow(clippy::unwrap_used)]

use super::*;
use crate::connections::Connection;

fn saved(name: &str, port: u16) -> Connection {
    Connection {
        name: name.into(),
        host: "10.0.0.5".into(),
        port,
        user: "deploy".into(),
        ..Connection::default()
    }
}

fn tagged(group: Option<&str>, tags: &[&str]) -> Connection {
    Connection {
        group: group.map(Into::into),
        tags: tags.iter().map(|t| (*t).into()).collect(),
        ..saved("web", 22)
    }
}

#[test]
fn the_address_is_user_at_host_with_the_port_only_when_it_is_not_22() {
    let d = HostDescription::saved(&saved("web", 22), None);
    assert_eq!(d.address, "deploy@10.0.0.5");
    assert_eq!(d.short_address, "10.0.0.5");
    let d = HostDescription::saved(&saved("web", 2222), None);
    assert_eq!(d.address, "deploy@10.0.0.5:2222");
    assert_eq!(d.short_address, "10.0.0.5:2222");
    assert_eq!(d.host, "10.0.0.5");
}

#[test]
fn a_host_with_no_user_is_written_without_one() {
    let d = HostDescription::unsaved("web", None, "10.0.0.5", 2222, None);
    assert_eq!(d.address, "10.0.0.5:2222");
    let mut c = saved("web", 22);
    c.user = String::new();
    assert_eq!(HostDescription::saved(&c, None).address, "10.0.0.5");
}

#[test]
fn the_short_address_is_empty_when_it_only_repeats_the_name() {
    let mut c = saved("web", 22);
    c.host = "web".into();
    let d = HostDescription::saved(&c, None);
    assert_eq!(d.short_address, "");
    assert_eq!(d.address, "deploy@web");
    // With a port it says something the name does not.
    c.port = 2222;
    assert_eq!(HostDescription::saved(&c, None).short_address, "web:2222");
}

#[test]
fn a_saved_connection_brings_its_name_group_tags_and_state() {
    let c = tagged(Some("eu"), &["db", "nginx"]);
    let d = HostDescription::saved(&c, Some(Dot::Connected));
    assert_eq!(d.name, "web");
    assert_eq!(d.group.as_deref(), Some("eu"));
    assert_eq!(d.tags, ["db", "nginx"]);
    assert_eq!(d.state, Some(Dot::Connected));
}

#[test]
fn a_whole_word_prod_or_production_in_the_group_or_a_tag_whatever_its_case_marks_prod() {
    let tags = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
    assert!(marks_prod(None, &tags(&["eu", "prod"])));
    assert!(marks_prod(None, &tags(&["Production"])));
    assert!(marks_prod(Some("PrOd"), &[]));
    assert!(marks_prod(Some("production"), &tags(&["eu"])));
    assert!(marks_prod(Some("eu"), &tags(&["PRODUCTION"])));
    assert!(!marks_prod(
        None,
        &tags(&["preprod", "prod-eu", "non-prod", "product"])
    ));
    assert!(!marks_prod(Some("preprod"), &tags(&["eu"])));
    assert!(!marks_prod(Some("production-eu"), &[]));
    assert!(!marks_prod(Some("staging"), &tags(&["eu"])));
}

#[test]
fn a_saved_connection_is_prod_by_its_group_and_tags_never_by_its_name() {
    assert!(HostDescription::saved(&tagged(None, &["prod"]), None).prod);
    for name in ["prod", "production"] {
        let mut named = tagged(None, &[]);
        named.name = name.into();
        assert!(!HostDescription::saved(&named, None).prod, "{name}");
    }
}

#[test]
fn a_pane_with_no_saved_connection_is_described_from_the_pane_and_its_session() {
    // A typed address, and names no Saved connection has: never prod, with no group or tags.
    for name in ["deploy@10.0.0.9:2222", "prod", "production", "preprod"] {
        let d =
            HostDescription::unsaved(name, Some("deploy"), "10.0.0.9", 2222, Some(Dot::Connected));
        assert_eq!(d.name, name);
        assert_eq!(d.address, "deploy@10.0.0.9:2222");
        assert_eq!(d.state, Some(Dot::Connected));
        assert!(!d.prod, "{name}");
        assert_eq!(d.group, None);
        assert!(d.tags.is_empty());
    }
}

#[test]
fn a_long_name_loses_its_middle_and_keeps_its_distinct_end() {
    assert_eq!(shorten("short", 18), "short");
    let a = shorten("production-database-replica-01", 18);
    let b = shorten("production-database-replica-02", 18);
    assert_ne!(a, b);
    assert_eq!(a, "produ…e-replica-01");
    assert_eq!(a.chars().count(), 18);
    assert_eq!(
        shorten("production-database-replica-01", 26)
            .chars()
            .count(),
        26
    );
}

#[test]
fn a_name_already_shortened_is_not_cut_again() {
    let once = shorten("production-database-replica-01", 18);
    assert_eq!(shorten(&once, 18), once);
}
