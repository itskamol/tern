//! The icon button that runs a command: named for the command in the Commands table, and tipped
//! with its chord as the keymap has it now. The hover module keeps the tooltip and `Accessible`,
//! and the keymap the chords; this is where the two meet.

use crate::commands::{self, ShortcutId};
use crate::hover::Accessible;
use crate::keymap::{Keymap, badge};
use crate::theme::Theme;

/// The name of the icon button that runs `id`: the command's name in the Commands table, except
/// the sidebar's gear, which is "Settings" (the table's "Open settings" is the Start page's row).
/// None when `id` is not in the table.
fn button_name(id: ShortcutId) -> Option<&'static str> {
    match id {
        ShortcutId::Settings => Some("Settings"),
        _ => commands::by_id(id).map(|command| command.label),
    }
}

/// An icon button's tip: its `name`, then the chord `id` has in `keymap`, when it has one.
fn command_tip(name: &str, id: ShortcutId, keymap: &Keymap) -> String {
    let combo = keymap.combo(id);
    if combo.is_empty() {
        name.to_owned()
    } else {
        format!("{name} {}", badge(combo))
    }
}

/// An icon button that runs a command, named by the Commands table and tipped with its chord now.
pub trait CommandButton: Accessible {
    /// A command with no name in the table has no button to name, so it is left as it is.
    fn command_button(self, id: ShortcutId, t: &Theme) -> Self {
        let Some(name) = button_name(id) else {
            return self;
        };
        self.live_tip_button(
            name,
            move |cx| command_tip(name, id, cx.global::<Keymap>()),
            t,
        )
    }
}

impl<T: Accessible> CommandButton for T {}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_button_is_named_as_its_command_is_in_the_table_but_the_sidebar_gear() {
        // The four commands the chrome draws a button for.
        assert_eq!(
            button_name(ShortcutId::HostPicker),
            Some("New tab (pick a host)")
        );
        assert_eq!(
            button_name(ShortcutId::NewConnection),
            Some("New connection")
        );
        assert_eq!(
            button_name(ShortcutId::ToggleSidebar),
            Some("Toggle sidebar")
        );
        // The gear reads "Settings", where the table's "Open settings" names the Start page's
        // row.
        assert_eq!(button_name(ShortcutId::Settings), Some("Settings"));
        assert_eq!(
            commands::by_id(ShortcutId::Settings).map(|c| c.label),
            Some("Open settings"),
            "the gear is the one whose name is not the table's"
        );
    }

    /// A button's tip as it reads with `keymap`.
    #[test]
    fn a_button_tip_is_its_name_then_its_chord_now() {
        let mut keymap = Keymap::default();
        let (picker, connection, rebound) = if cfg!(target_os = "macos") {
            (
                "New tab (pick a host) ⌘T",
                "New connection ⌘N",
                "New tab (pick a host) ⌘Y",
            )
        } else {
            (
                "New tab (pick a host) Ctrl+Shift+T",
                "New connection Ctrl+Shift+N",
                "New tab (pick a host) Ctrl+Y",
            )
        };
        let tip = |id, keymap: &Keymap| command_tip(button_name(id).unwrap(), id, keymap);

        assert_eq!(tip(ShortcutId::HostPicker, &keymap), picker);
        assert_eq!(tip(ShortcutId::NewConnection, &keymap), connection);

        let combo = if cfg!(target_os = "macos") {
            "cmd-y"
        } else {
            "ctrl-y"
        };
        keymap.set(ShortcutId::HostPicker, combo);
        assert_eq!(tip(ShortcutId::HostPicker, &keymap), rebound);
        keymap.set(ShortcutId::HostPicker, "");
        assert_eq!(
            tip(ShortcutId::HostPicker, &keymap),
            "New tab (pick a host)"
        );
    }

    #[test]
    fn the_sidebar_gear_is_settings_with_its_chord_after_it() {
        let chord = if cfg!(target_os = "macos") {
            "⌘,"
        } else {
            "Ctrl+,"
        };
        assert_eq!(
            command_tip(
                button_name(ShortcutId::Settings).unwrap(),
                ShortcutId::Settings,
                &Keymap::default()
            ),
            format!("Settings {chord}")
        );
    }
}
