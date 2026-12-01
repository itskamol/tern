#![allow(clippy::unwrap_used)]

use crate::commands::{self, ShortcutId};
use crate::keymap::badge;

#[test]
fn quit_hide_and_minimise_display_the_commands_table_chords() {
    let quit = commands::by_id(ShortcutId::Quit).unwrap().default_combo();
    let hide = commands::by_id(ShortcutId::Hide).unwrap().default_combo();
    let minimise = commands::by_id(ShortcutId::Minimize)
        .unwrap()
        .default_combo();
    let expected = if cfg!(target_os = "macos") {
        format!("{}  {}  {}", badge(quit), badge(hide), badge(minimise))
    } else {
        badge(quit)
    };
    assert_eq!(super::system_command_chords(), expected);
}
