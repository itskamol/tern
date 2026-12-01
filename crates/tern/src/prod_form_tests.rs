//! The connection form's own idea of prod: it follows what is typed, before anything is saved.
#![allow(clippy::unwrap_used)]

use crate::connections::Connection;
use crate::shell::testing::TestShell;

/// Whether the form, once `typed` (group, tags) is in its fields, says its Host is prod.
fn says_prod(group: &str, tags: &str) -> bool {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| {
        let draft = Connection {
            name: "web".into(),
            host: "10.0.0.5".into(),
            port: 22,
            user: "deploy".into(),
            ..Connection::default()
        };
        s.open_form(None, Some(draft), window, cx);
        let form = s.form.as_ref().unwrap();
        form.group
            .update(cx, |i, cx| i.set_text(group.to_owned(), cx));
        form.tags
            .update(cx, |i, cx| i.set_text(tags.to_owned(), cx));
        s.form.as_ref().unwrap().is_prod(cx)
    })
}

#[test]
fn the_form_says_prod_as_soon_as_a_tag_or_the_group_typed_makes_the_host_one() {
    assert!(!says_prod("", ""));
    assert!(says_prod("", "eu, prod"));
    assert!(says_prod("", "Production"));
    assert!(says_prod("PROD", ""));
    assert!(says_prod("  production ", "eu"));
}

#[test]
fn the_form_does_not_say_prod_for_a_name_that_only_contains_it() {
    assert!(!says_prod("", "preprod, prod-eu"));
    assert!(!says_prod("preprod", "eu"));
    assert!(!says_prod("staging", ""));
}
