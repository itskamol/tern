//! A prod Host on the sidebar: the word VoiceOver reads after its name, and the `PROD` mark
//! kept on a row too narrow for the mark and the address.
#![allow(clippy::unwrap_used)]

use super::a11y::host_label;
use crate::chrome_list::{ChromeList, HostRow, SidebarInput, SyncPill};
use crate::connections::Connection;
use crate::host_description::HostDescription;
use crate::host_live::HostLive;
use crate::indicator::Dot;
use crate::sync_module::SyncOutcome;
use crate::tab_set::{TabSet, TabStore};
use crate::tabs_store::SavedTabs;

struct Nowhere;

impl TabStore for Nowhere {
    fn save(&self, _: &SavedTabs) {}
}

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

/// The one row of a sidebar `width` wide listing `c`.
fn row(c: &Connection, width: f32) -> HostRow {
    let tabs = TabSet::<crate::tab_set::tests::P>::new(Box::new(Nowhere), false);
    let live = HostLive::of(&tabs, |p| Some(p.state));
    let input = SidebarInput {
        query: "",
        folded: &[],
        cursor: None,
        width,
        low_dpi: false,
    };
    let list = ChromeList::of(
        std::slice::from_ref(c),
        &live,
        &input,
        SyncPill::of(false, &SyncOutcome::None),
        None,
    );
    list.sidebar.rows().next().unwrap().clone()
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
fn a_narrow_row_drops_the_address_before_the_mark() {
    // 224 is the narrowest sidebar. Beside the plain host's name `10.20.30.40` fits; the same
    // row marked prod has less room, so the address goes and the mark stays.
    let plain = row(&conn("web", "10.20.30.40", &["eu"]), 224.);
    assert_eq!(plain.address.as_deref(), Some("10.20.30.40"));
    assert!(!plain.host.prod);

    let prod = row(&conn("web", "10.20.30.40", &["prod"]), 224.);
    assert!(prod.host.prod, "the mark stays");
    assert_eq!(prod.address, None);

    // Wide enough for both: both show.
    let wide = row(&conn("web", "10.20.30.40", &["prod"]), 400.);
    assert!(wide.host.prod);
    assert_eq!(wide.address.as_deref(), Some("10.20.30.40"));
}

#[test]
fn the_mark_takes_room_from_a_long_name_before_it_is_shortened() {
    let name = "production-database-replica-01";
    let plain = row(&conn(name, name, &[]), 224.);
    let prod = row(&conn(name, name, &["prod"]), 224.);
    assert!(prod.host.prod);
    assert!(
        prod.name.chars().count() < plain.name.chars().count(),
        "{} vs {}",
        prod.name,
        plain.name
    );
}
