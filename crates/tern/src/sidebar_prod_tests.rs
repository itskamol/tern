//! A prod Host on the sidebar: the word VoiceOver reads after its name, and the room the `PROD`
//! mark takes from the address and the name of a narrow row.
#![allow(clippy::unwrap_used)]

use super::a11y::host_label;
use crate::chrome_list::{HostRow, SidebarInput};
use crate::connections::Connection;
use crate::host_description::HostDescription;
use crate::indicator::Dot;
use crate::tab_set::stand_in::{chrome_list, live_of, tabs_of};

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

/// The one row of a sidebar `width` wide listing `c`, and whether the list marks its Host prod.
fn row(c: &Connection, width: f32) -> (HostRow, bool) {
    let live = live_of(&tabs_of([]));
    let input = SidebarInput {
        query: "",
        folded: &[],
        cursor: None,
        width,
        low_dpi: false,
    };
    let list = chrome_list(std::slice::from_ref(c), &live, &input);
    let row = list.sidebar.rows().next().unwrap().clone();
    let prod = list.host(&row).prod;
    (row, prod)
}

#[test]
fn a_prod_host_is_read_as_production_straight_after_its_name() {
    let prod = HostDescription::saved(&conn("web", "10.0.0.5", &["prod"]), Some(Dot::Connected));
    assert_eq!(
        host_label(&prod),
        "web, production, deploy@10.0.0.5, Connected"
    );
    let plain = HostDescription::saved(&conn("web", "10.0.0.5", &["eu"]), Some(Dot::Connected));
    assert_eq!(host_label(&plain), "web, deploy@10.0.0.5, Connected");
    // Whatever the case of the tag, and with no state to read after it.
    let cased = HostDescription::saved(&conn("web", "10.0.0.5", &["Production"]), None);
    assert_eq!(host_label(&cased), "web, production, deploy@10.0.0.5");
}

#[test]
fn the_mark_takes_the_room_of_the_address_on_a_narrow_row() {
    // 224 is the narrowest sidebar. Beside the plain host's name `10.20.30.40` fits; the same
    // row marked prod has less room, so the address goes.
    let (plain, prod_plain) = row(&conn("web", "10.20.30.40", &["eu"]), 224.);
    assert_eq!(plain.address.as_deref(), Some("10.20.30.40"));
    assert!(!prod_plain);

    let (prod, marked) = row(&conn("web", "10.20.30.40", &["prod"]), 224.);
    assert!(marked);
    assert_eq!(prod.address, None);

    // Wide enough for both: both show.
    let (wide, marked) = row(&conn("web", "10.20.30.40", &["prod"]), 400.);
    assert!(marked);
    assert_eq!(wide.address.as_deref(), Some("10.20.30.40"));
}

#[test]
fn the_mark_takes_room_from_a_long_name_before_it_is_shortened() {
    let name = "production-database-replica-01";
    let (plain, _) = row(&conn(name, name, &[]), 224.);
    let (prod, marked) = row(&conn(name, name, &["prod"]), 224.);
    assert!(marked);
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
    assert!(row(&in_group("Production"), 400.).1);
    assert!(!row(&in_group("staging"), 400.).1);
}
