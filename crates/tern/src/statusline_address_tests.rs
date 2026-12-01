//! The address shown for the Session's dialled endpoint.

use super::host_label;

#[test]
fn the_status_line_shows_the_port_only_when_it_is_not_22() {
    assert_eq!(host_label("me", "example.org", 22), "me@example.org");
    assert_eq!(host_label("root", "10.0.0.5", 2222), "root@10.0.0.5:2222");
}
