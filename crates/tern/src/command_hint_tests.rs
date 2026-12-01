use crate::commands::ShortcutId;
use crate::keymap::Keymap;

#[test]
fn plus_button_tips_follow_the_current_chord() {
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

    assert_eq!(super::command_tip(ShortcutId::HostPicker, &keymap), picker);
    assert_eq!(
        super::command_tip(ShortcutId::NewConnection, &keymap),
        connection
    );

    let combo = if cfg!(target_os = "macos") {
        "cmd-y"
    } else {
        "ctrl-y"
    };
    keymap.set(ShortcutId::HostPicker, combo);
    assert_eq!(super::command_tip(ShortcutId::HostPicker, &keymap), rebound);
    keymap.set(ShortcutId::HostPicker, "");
    assert_eq!(
        super::command_tip(ShortcutId::HostPicker, &keymap),
        "New tab (pick a host)"
    );
}
