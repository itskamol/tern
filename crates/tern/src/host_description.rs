//! Host description: what the window shows of a Host (its name, address, short address,
//! group, tags, prod and state), from a Saved connection, or from a name and an address when
//! no Saved connection is behind it. Each place that draws a Host keeps its own layout and
//! width; the words come from here, so an address is written by one rule and a name is
//! shortened by one. Reading `~/.ssh/config` is the caller's: this module is given values.

use crate::connections::Connection;
use crate::indicator::Dot;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostDescription {
    pub name: String,
    /// `user@host`, with `:port` only when the port is not 22.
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

    /// A Host with no Saved connection behind it: one only in `~/.ssh/config`, or a Pane
    /// opened under a name no Saved connection has, described from the address it dialled.
    /// It has no group and no tags, so it is never prod.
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
        let mut label = crate::prod_mark::said(&self.name, self.prod);
        if self.address != self.name {
            label.push_str(", ");
            label.push_str(&self.address);
        }
        label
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
/// `prod` or `production`. The one place the rule is written; the connection form asks it of
/// what is typed before anything is saved.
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
/// A name already shortened to `max_chars` comes back as it is.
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
#[path = "host_description_tests.rs"]
mod tests;
