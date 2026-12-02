//! The command table's own rules, each shown on both platforms' tables whatever this host is.
#![allow(clippy::unwrap_used)]

use super::*;

/// Literal snapshot of the 29 commands before the parallel tables were merged into `COMMANDS`.
const EXPECTED_COMMANDS: &[(ShortcutId, &str, &str, &str, bool, &str)] = &[
    (
        ShortcutId::HostPicker,
        "New tab (pick a host)",
        "cmd-t",
        "ctrl-shift-t",
        true,
        "tern::ToggleHostPicker",
    ),
    (
        ShortcutId::SearchHosts,
        "Search hosts",
        "cmd-shift-f",
        "ctrl-alt-f",
        true,
        "tern::FocusHostSearch",
    ),
    (
        ShortcutId::Snippets,
        "Snippets",
        "cmd-shift-s",
        "ctrl-alt-s",
        true,
        "tern::ToggleSnippets",
    ),
    (
        ShortcutId::NewConnection,
        "New connection",
        "cmd-n",
        "ctrl-shift-n",
        true,
        "tern::NewConnection",
    ),
    (
        ShortcutId::SplitRight,
        "Split right",
        "cmd-d",
        "ctrl-shift-d",
        true,
        "tern::SplitRight",
    ),
    (
        ShortcutId::SplitDown,
        "Split down",
        "cmd-shift-d",
        "ctrl-alt-d",
        true,
        "tern::SplitDown",
    ),
    (
        ShortcutId::SplitRightWithHost,
        "Split right with host",
        "alt-shift-cmd-d",
        "ctrl-shift-alt-d",
        true,
        "tern::SplitRightWithHost",
    ),
    (
        ShortcutId::PaneLeft,
        "Focus pane left",
        "alt-cmd-left",
        "ctrl-alt-left",
        true,
        "tern::FocusPaneLeft",
    ),
    (
        ShortcutId::PaneRight,
        "Focus pane right",
        "alt-cmd-right",
        "ctrl-alt-right",
        true,
        "tern::FocusPaneRight",
    ),
    (
        ShortcutId::PaneUp,
        "Focus pane up",
        "alt-cmd-up",
        "ctrl-alt-up",
        true,
        "tern::FocusPaneUp",
    ),
    (
        ShortcutId::PaneDown,
        "Focus pane down",
        "alt-cmd-down",
        "ctrl-alt-down",
        true,
        "tern::FocusPaneDown",
    ),
    (
        ShortcutId::ResizeLeft,
        "Move divider left",
        "ctrl-cmd-left",
        "ctrl-shift-alt-left",
        true,
        "tern::ResizePaneLeft",
    ),
    (
        ShortcutId::ResizeRight,
        "Move divider right",
        "ctrl-cmd-right",
        "ctrl-shift-alt-right",
        true,
        "tern::ResizePaneRight",
    ),
    (
        ShortcutId::ResizeUp,
        "Move divider up",
        "ctrl-cmd-up",
        "ctrl-shift-alt-up",
        true,
        "tern::ResizePaneUp",
    ),
    (
        ShortcutId::ResizeDown,
        "Move divider down",
        "ctrl-cmd-down",
        "ctrl-shift-alt-down",
        true,
        "tern::ResizePaneDown",
    ),
    (
        ShortcutId::Settings,
        "Open settings",
        "cmd-,",
        "ctrl-,",
        true,
        "tern::OpenSettings",
    ),
    (
        ShortcutId::ToggleSidebar,
        "Toggle sidebar",
        "cmd-b",
        "ctrl-shift-b",
        true,
        "tern::ToggleSidebar",
    ),
    (
        ShortcutId::BrowseFiles,
        "Files tab",
        "alt-cmd-o",
        "ctrl-shift-alt-o",
        true,
        "tern::OpenFiles",
    ),
    (
        ShortcutId::FilesPanel,
        "Files panel",
        "cmd-shift-o",
        "ctrl-alt-o",
        true,
        "tern::ToggleFilesPanel",
    ),
    (
        ShortcutId::CloseTab,
        "Close tab",
        "cmd-w",
        "ctrl-shift-w",
        true,
        "tern::CloseTab",
    ),
    (
        ShortcutId::NextTab,
        "Next tab",
        "cmd-shift-]",
        "ctrl-shift-]",
        true,
        "tern::NextTab",
    ),
    (
        ShortcutId::PrevTab,
        "Previous tab",
        "cmd-shift-[",
        "ctrl-shift-[",
        true,
        "tern::PrevTab",
    ),
    (
        ShortcutId::FontBigger,
        "Bigger text",
        "cmd-=",
        "ctrl-=",
        true,
        "tern::IncreaseFontSize",
    ),
    (
        ShortcutId::FontSmaller,
        "Smaller text",
        "cmd--",
        "ctrl--",
        true,
        "tern::DecreaseFontSize",
    ),
    (
        ShortcutId::FontReset,
        "Default text size",
        "cmd-0",
        "ctrl-0",
        true,
        "tern::ResetFontSize",
    ),
    (
        ShortcutId::FillPassword,
        "Fill password",
        "cmd-\\",
        "ctrl-shift-\\",
        true,
        "tern::FillPassword",
    ),
    (
        ShortcutId::ClearTerminal,
        "Clear scrollback",
        "cmd-k",
        "ctrl-shift-k",
        true,
        "tern::ClearTerminal",
    ),
    (
        ShortcutId::CommandHistory,
        "Command history",
        "cmd-r",
        "ctrl-shift-r",
        true,
        "tern::ToggleCommandHistory",
    ),
    (
        ShortcutId::ZoomPane,
        "Zoom pane",
        "shift-cmd-enter",
        "ctrl-shift-enter",
        true,
        "tern::ZoomPane",
    ),
    (
        ShortcutId::PortForwards,
        "Port forwards",
        "",
        "",
        true,
        "tern::OpenPortForwards",
    ),
    (
        ShortcutId::BroadcastInput,
        "Broadcast input",
        "",
        "",
        true,
        "tern::ToggleBroadcast",
    ),
    (
        ShortcutId::SessionLogging,
        "Session logging",
        "",
        "",
        true,
        "tern::ToggleSessionLogging",
    ),
    (
        ShortcutId::RenameTab,
        "Rename tab",
        "",
        "",
        true,
        "tern::RenameTab",
    ),
    (
        ShortcutId::Theme,
        "Theme",
        "",
        "",
        true,
        "tern::OpenThemePicker",
    ),
];

#[test]
fn command_table_matches_pre_change_literal() {
    let actual: Vec<_> = rebindable()
        .map(|cmd| {
            (
                cmd.id,
                cmd.label,
                cmd.mac_combo,
                cmd.other_combo,
                cmd.is_rebindable(),
                (cmd.action.unwrap())().name(),
            )
        })
        .collect();
    assert_eq!(actual.as_slice(), EXPECTED_COMMANDS);
}

#[test]
fn every_command_has_a_unique_id_and_lookup_finds_it() {
    let mut seen = std::collections::BTreeSet::new();
    for cmd in COMMANDS {
        assert!(
            seen.insert(cmd.id),
            "{:?} appears twice in COMMANDS",
            cmd.id
        );
        let found = by_id(cmd.id).unwrap();
        assert_eq!(found.label, cmd.label);
        assert_eq!(found.mac_combo, cmd.mac_combo);
        assert_eq!(found.other_combo, cmd.other_combo);
    }
}

#[test]
fn a_menu_item_and_a_rebindable_command_always_have_an_action() {
    for cmd in COMMANDS {
        if cmd.menu.is_some() || cmd.is_rebindable() {
            assert!(cmd.action.is_some(), "{:?} has no action", cmd.id);
        }
    }
}

#[test]
fn no_fixed_chord_is_a_default_of_a_command_the_person_can_rebind() {
    for mac in [true, false] {
        let mut seen = std::collections::BTreeSet::new();
        for cmd in COMMANDS.iter().filter(|cmd| !cmd.is_rebindable()) {
            let combo = cmd.default_combo_on(mac);
            assert!(
                combo.is_empty() || seen.insert(combo),
                "{combo} is fixed twice"
            );
            assert!(
                !rebindable()
                    .any(|other| other.default_combo_on(mac) == combo && !combo.is_empty()),
                "{combo} is a default and a fixed chord"
            );
        }
    }
}

#[test]
fn the_fixed_bindings_are_the_fixed_rows_with_a_chord_on_each_platform() {
    let describe = |mac| {
        fixed_bindings_on(mac)
            .iter()
            .map(|b| {
                (
                    b.keystrokes()[0].unparse(),
                    b.action().name(),
                    b.predicate().is_some(),
                )
            })
            .collect::<Vec<_>>()
    };
    let mac_expected = [
        ("cmd-q", "tern::Quit", false),
        ("cmd-h", "tern::Hide", false),
        ("alt-cmd-h", "tern::HideOthers", false),
        ("cmd-m", "tern::Minimize", false),
        ("ctrl-cmd-f", "tern::ToggleFullScreen", false),
        ("cmd-z", "tern::UndoHosts", true),
        ("cmd-shift-z", "tern::RedoHosts", true),
    ];
    assert_eq!(
        describe(true),
        mac_expected.map(|(c, a, p)| (c.to_owned(), a, p)).to_vec()
    );
    assert_eq!(
        describe(false),
        vec![("ctrl-shift-q".to_owned(), "tern::Quit", false)]
    );
}

/// Command rows that the main window is intentionally not responsible for handling, with the
/// reason each lives elsewhere. Every other row in `COMMANDS` must have a handler on the main
/// window so a new command cannot be added without wiring one.
const NOT_HANDLED_BY_MAIN_WINDOW: &[(ShortcutId, &str)] = &[
    // App-wide menu and window-management commands, wired in `chrome::init_menus`.
    (ShortcutId::Quit, "handled app-wide in chrome::init_menus"),
    (ShortcutId::Hide, "handled app-wide in chrome::init_menus"),
    (
        ShortcutId::HideOthers,
        "handled app-wide in chrome::init_menus",
    ),
    (
        ShortcutId::ShowAll,
        "handled app-wide in chrome::init_menus",
    ),
    (
        ShortcutId::Minimize,
        "handled app-wide in chrome::init_menus",
    ),
    (
        ShortcutId::ZoomWindow,
        "handled app-wide in chrome::init_menus",
    ),
    (
        ShortcutId::FullScreen,
        "handled app-wide in chrome::init_menus",
    ),
    (
        ShortcutId::BringAllToFront,
        "handled app-wide in chrome::init_menus",
    ),
    (ShortcutId::Help, "handled app-wide in chrome::init_menus"),
    // Held chords, handled by focused child views rather than the main window.
    (
        ShortcutId::Cut,
        "held chord handled by TextInput when a text field is focused",
    ),
    (
        ShortcutId::Copy,
        "held chord handled by TextInput or the terminal when focused",
    ),
    (
        ShortcutId::Paste,
        "held chord handled by TextInput or the terminal when focused",
    ),
    (
        ShortcutId::SelectAll,
        "held chord handled by TextInput when a text field is focused",
    ),
    (
        ShortcutId::TerminalFind,
        "held chord with no GPUI action, handled directly by the terminal view",
    ),
];

#[test]
fn every_command_row_has_a_handler_in_the_main_window_or_a_named_exception() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = crate::shell::testing::TestShell::open(dir.path());
    shell.draw();

    let mut exceptions = std::collections::BTreeMap::new();
    for &(id, reason) in NOT_HANDLED_BY_MAIN_WINDOW {
        assert!(!reason.is_empty(), "{id:?} exception has an empty reason");
        assert!(
            exceptions.insert(id, reason).is_none(),
            "{id:?} appears twice in NOT_HANDLED_BY_MAIN_WINDOW"
        );
        assert!(
            by_id(id).is_some(),
            "{id:?} is listed in NOT_HANDLED_BY_MAIN_WINDOW but is not in COMMANDS"
        );
    }

    let (missing, unexpected) = shell.update(|_, window, cx| {
        let mut missing = Vec::new();
        let mut unexpected = Vec::new();
        for cmd in COMMANDS {
            let handled = cmd
                .action
                .is_some_and(|make| window.is_action_available(&*make(), cx));
            if let Some(&reason) = exceptions.get(&cmd.id) {
                if handled {
                    unexpected.push((cmd.id, reason));
                }
            } else if !handled {
                missing.push(cmd.id);
            }
        }
        (missing, unexpected)
    });

    assert!(
        missing.is_empty(),
        "commands without a handler in the main window: {missing:?}"
    );
    assert!(
        unexpected.is_empty(),
        "exceptions that are actually handled by the main window (remove from NOT_HANDLED_BY_MAIN_WINDOW): {unexpected:?}"
    );
}
