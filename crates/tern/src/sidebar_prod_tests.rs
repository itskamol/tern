//! A prod Host on the sidebar: the word VoiceOver reads after its name, and the room the `PROD`
//! mark takes from the address and the name of a narrow row.
#![allow(clippy::unwrap_used)]

use super::a11y::row_label;
use crate::chrome_list::tests::chrome_list;
use crate::chrome_list::{ChromeList, HostRow, SidebarInput};
use crate::connections::Connection;
use crate::host_description::HostDescription;
use crate::indicator::Dot;

fn conn(name: &str, host: &str, tags: &[&str]) -> Connection {
    Connection {
        name: name.into(),
        host: host.into(),
        port: 22,
        user: "deploy".into(),
        tags: tags.iter().map(|t| (*t).into()).collect(),
        ..Connection::default()
    }
}

/// The chrome list of a sidebar `width` wide listing `c` alone.
fn list(c: &Connection, width: f32) -> ChromeList {
    let live = crate::host_live::HostLive::default();
    let input = SidebarInput {
        query: "",
        folded: &[],
        cursor: None,
        width,
        low_dpi: false,
    };
    chrome_list(std::slice::from_ref(c), &live, &input)
}

/// The one row of a sidebar `width` wide listing `c`.
fn row(c: &Connection, width: f32) -> HostRow {
    list(c, width).sidebar.rows().next().unwrap().clone()
}

#[test]
fn a_prod_host_is_read_as_production_straight_after_its_name() {
    let prod = HostDescription::saved(&conn("web", "10.0.0.5", &["prod"]), Some(Dot::Connected));
    assert_eq!(
        row_label(&prod),
        "web, production, deploy@10.0.0.5, Connected"
    );
    let plain = HostDescription::saved(&conn("web", "10.0.0.5", &["eu"]), Some(Dot::Connected));
    assert_eq!(row_label(&plain), "web, deploy@10.0.0.5, Connected");
    // Whatever the case of the tag, and with no state to read after it.
    let cased = HostDescription::saved(&conn("web", "10.0.0.5", &["Production"]), None);
    assert_eq!(row_label(&cased), "web, production, deploy@10.0.0.5");
}

#[test]
fn the_mark_takes_the_room_of_the_address_on_a_narrow_row() {
    // 224 is the narrowest sidebar. Beside the plain host's name `10.20.30.40` fits; the same
    // row marked prod has less room, so the address goes.
    let plain = row(&conn("web", "10.20.30.40", &["eu"]), 224.);
    assert_eq!(plain.address.as_deref(), Some("10.20.30.40"));

    let narrow = list(&conn("web", "10.20.30.40", &["prod"]), 224.);
    assert_eq!(narrow.sidebar.rows().next().unwrap().address, None);
    assert!(narrow.hosts[0].prod, "the row still carries the mark");

    // Wide enough for both: both show.
    let wide = row(&conn("web", "10.20.30.40", &["prod"]), 400.);
    assert_eq!(wide.address.as_deref(), Some("10.20.30.40"));
}

#[test]
fn the_mark_takes_room_from_a_long_name_before_it_is_shortened() {
    let name = "production-database-replica-01";
    let plain = row(&conn(name, name, &[]), 224.);
    let prod = row(&conn(name, name, &["prod"]), 224.);
    assert!(
        prod.name.chars().count() < plain.name.chars().count(),
        "{} vs {}",
        prod.name,
        plain.name
    );
}

#[test]
fn a_host_is_prod_on_the_sidebar_by_its_group_as_by_a_tag() {
    let in_group = |group: &str| Connection {
        group: Some(group.into()),
        ..conn("web", "10.20.30.40", &[])
    };
    let marked = |c: &Connection| list(c, 400.).hosts[0].prod;
    assert!(marked(&in_group("Production")));
    assert!(!marked(&in_group("staging")));
}
