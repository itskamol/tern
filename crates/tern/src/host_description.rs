//! Host description: what the window shows of a Host (its name, address, short address,
//! group, tags, prod and state), from a Saved connection, or from a name and an address when
//! no Saved connection is behind it (the import sheet's rows). Each place that draws a Host keeps
//! its own layout and width; the words come from here, so an address is written by one rule and a
//! name is shortened by one. Reading `~/.ssh/config` is the caller's: this module is given values.

use crate::connections::Connection;
use crate::indicator::Dot;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostDescription {
    pub name: String,
    /// `user@host`, or the bare `host` when there is no user (no `@` then), with `:port` only when
    /// the port is not 22.
    pub address: String,
    /// The host, with `:port` only when the port is not 22; empty when it is the name.
    pub short_address: String,
    /// The host alone, for a place too narrow for the short address.
    pub host: String,
    pub group: Option<String>,
    pub tags: Vec<String>,
    /// A tag, or the group, is named `prod` or `production`.
    pub prod: bool,
    /// The Host's state; none when it has no Session.
    pub state: Option<Dot>,
}

impl HostDescription {
    pub fn saved(c: &Connection, state: Option<Dot>) -> Self {
        Self {
            prod: marks_prod(c.group.as_deref(), &c.tags),
            group: c.group.clone(),
            tags: c.tags.clone(),
            ..Self::unsaved(&c.name, Some(&c.user), &c.host, c.port, state)
        }
    }

    /// A Host with no Saved connection behind it: a row of the import sheet, read from
    /// `~/.ssh/config`. It has no group and no tags, so it is never prod.
    pub fn unsaved(
        name: &str,
        user: Option<&str>,
        host: &str,
        port: u16,
        state: Option<Dot>,
    ) -> Self {
        let short_address = format_address(None, host, port);
        let address = format_address(user, host, port);
        Self {
            name: name.to_owned(),
            address,
            short_address: if short_address == name {
                String::new()
            } else {
                short_address
            },
            host: host.to_owned(),
            group: None,
            tags: Vec::new(),
            prod: false,
            state,
        }
    }
}

impl HostDescription {
    /// What VoiceOver reads for a row that lists the Host: its name, "production" when marked,
    /// then its address (left out when it repeats the name). The state is the caller's to add.
    pub fn label(&self) -> String {
        let mut label = said(&self.name, self.prod);
        if self.address != self.name {
            label.push_str(", ");
            label.push_str(&self.address);
        }
        label
    }
}

/// What VoiceOver reads for a Host's name: the name, then "production" when the Host is marked.
/// The one place the word is written, so a row, a Tab and a broadcast row say it alike.
pub fn said(name: &str, prod: bool) -> String {
    if prod {
        format!("{name}, production")
    } else {
        name.to_owned()
    }
}

/// Writes an SSH address, omitting the user when absent and the port when it is 22.
pub fn format_address(user: Option<&str>, host: &str, port: u16) -> String {
    let mut address = match user.filter(|user| !user.is_empty()) {
        Some(user) => format!("{user}@{host}"),
        None => host.to_owned(),
    };
    if port != 22 {
        use std::fmt::Write as _;
        let _ = write!(address, ":{port}");
    }
    address
}

/// Whether a group and tags make a Host prod: one of them, whole and whatever its case, is
/// `prod` or `production`. The window's rule, written once here: every place the chrome marks a
/// Host asks it, and the connection form asks it of what is typed before anything is saved. The
/// Agent Decision card is outside it.
pub fn marks_prod(group: Option<&str>, tags: &[String]) -> bool {
    let is_prod =
        |word: &str| word.eq_ignore_ascii_case("prod") || word.eq_ignore_ascii_case("production");
    group
        .into_iter()
        .chain(tags.iter().map(String::as_str))
        .any(is_prod)
}

/// A name longer than `max_chars` loses its middle, not its end: Hosts named alike
/// ("db-replica-01", "db-replica-02") usually differ at the end, which an end cut would drop.
/// A name already shortened to `max_chars` comes back as it is, and so does any name when
/// `max_chars` is under five: there is no room for a head, an ellipsis and a tail.
pub fn shorten(name: &str, max_chars: usize) -> String {
    let count = name.chars().count();
    if count <= max_chars || max_chars < 5 {
        return name.to_owned();
    }
    // A third for the head, the rest for the tail, where names like these differ.
    let keep = max_chars - 1;
    let head = keep / 3;
    let tail = keep - head;
    let start: String = name.chars().take(head).collect();
    let end: String = name.chars().skip(count - tail).collect();
    format!("{start}…{end}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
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
    fn a_saved_connection_is_prod_by_its_group_through_the_description() {
        let prod = |group: &str| HostDescription::saved(&tagged(Some(group), &["eu"]), None).prod;
        assert!(prod("Production"));
        assert!(prod("prod"));
        assert!(!prod("preprod"));
        assert!(!prod("production-eu"));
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
    fn a_name_of_exactly_the_limit_is_left_whole_and_one_more_character_is_cut() {
        let name = "db-replica-01-prod";
        assert_eq!(name.chars().count(), 18);
        assert_eq!(shorten(name, 18), name);
        let longer = format!("{name}x");
        assert_eq!(shorten(&longer, 18), "db-re…ica-01-prodx");
    }

    #[test]
    fn a_name_already_shortened_is_not_cut_again() {
        let once = shorten("production-database-replica-01", 18);
        assert_eq!(shorten(&once, 18), once);
    }

    #[test]
    fn a_marked_host_is_read_as_production_after_its_name() {
        assert_eq!(said("web", false), "web");
        assert_eq!(said("web", true), "web, production");
    }
}
