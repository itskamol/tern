//! What VoiceOver reads for the sidebar's rows and group headers. AccessKit's macOS adapter
//! does not pass `expanded` on, so a group's state is spoken in its label.

use crate::host_description::HostDescription;

/// A host row: the name, "production" when it is marked, where it connects, and the Host's state, from the same answer as its dot.
pub(super) fn host_label(host: &HostDescription) -> String {
    let mut label = host.name.clone();
    if host.prod {
        label.push_str(", production");
    }
    if host.address != host.name {
        label.push_str(", ");
        label.push_str(&host.address);
    }
    if let Some(words) = host.state.and_then(crate::tabs::status_words) {
        label.push_str(", ");
        label.push_str(words);
    }
    label
}

/// A group header: its name, how many hosts it holds, and whether they are showing.
pub(super) fn group_label(name: &str, hosts: usize, collapsed: bool) -> String {
    let count = match hosts {
        1 => "1 host".to_owned(),
        n => format!("{n} hosts"),
    };
    let state = if collapsed { "collapsed" } else { "expanded" };
    format!("{name}, {count}, {state}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indicator::Dot;

    /// A Host on port 22, described with the state `status`.
    fn lit(name: &str, host_name: &str, user: Option<&str>, status: Option<Dot>) -> String {
        host_label(&HostDescription::unsaved(name, user, host_name, 22, status))
    }

    #[test]
    fn a_host_is_read_as_name_then_address_then_status() {
        let h = |status| lit("web", "10.0.0.5", Some("deploy"), status);
        assert_eq!(h(None), "web, deploy@10.0.0.5");
        assert_eq!(h(Some(Dot::Connected)), "web, deploy@10.0.0.5, Connected");
    }

    #[test]
    fn an_address_that_repeats_the_name_is_not_read_twice() {
        assert_eq!(lit("web", "web", None, None), "web");
    }

    #[test]
    fn a_host_that_is_not_connected_says_nothing_about_it() {
        let h = |status| lit("web", "web", None, status);
        assert_eq!(h(Some(Dot::Idle)), "web");
        assert_eq!(
            h(Some(Dot::WaitingForInput)),
            "web, Waiting for your answer"
        );
    }

    #[test]
    fn a_host_is_read_with_the_words_of_its_state() {
        let h = |status| lit("web", "web", None, status);
        let words = [
            Dot::Idle,
            Dot::Connecting,
            Dot::WaitingForInput,
            Dot::Connected,
            Dot::Closed,
        ]
        .map(|dot| h(Some(dot)));
        assert_eq!(
            words,
            [
                "web",
                "web, Connecting…",
                "web, Waiting for your answer",
                "web, Connected",
                "web, Disconnected",
            ]
        );
        assert_eq!(h(None), "web", "a Host with no Session");
    }

    #[test]
    fn a_group_says_how_many_hosts_and_whether_they_show() {
        assert_eq!(group_label("prod", 3, true), "prod, 3 hosts, collapsed");
        assert_eq!(group_label("prod", 1, false), "prod, 1 host, expanded");
    }
}
