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
        "alt-cmd-d",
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

/// A chord as gpui writes it back, so `shift-cmd-z` and `cmd-shift-z` compare equal.
fn unparsed(combo: &str) -> String {
    gpui::Keystroke::parse(combo).unwrap().unparse()
}

/// The macOS app menu before the table built it: each line is name | action | chord | OS role.
/// A chord is the table's macOS default; the text field binds Cut's, which the table leaves
/// empty so that ⌘X stays free to record, as it was.
const MENU_BEFORE_TABLE: &[(&str, &[&str])] = &[
    (
        "tern",
        &[
            "About tern | tern::ShowAbout |  | -",
            "Check for Updates… | tern::CheckForUpdates |  | -",
            "-",
            "Settings… | tern::OpenSettings | cmd-, | -",
            "-",
            "Services",
            "-",
            "Hide tern | tern::Hide | cmd-h | -",
            "Hide Others | tern::HideOthers | alt-cmd-h | -",
            "Show All | tern::ShowAll |  | -",
            "-",
            "Quit tern | tern::Quit | cmd-q | -",
        ],
    ),
    (
        "File",
        &[
            "New Connection… | tern::NewConnection | cmd-n | -",
            "New Tab… | tern::ToggleHostPicker | cmd-t | -",
            "-",
            "Close Tab | tern::CloseTab | cmd-w | -",
        ],
    ),
    (
        "Edit",
        &[
            "Undo | tern::UndoHosts | cmd-z | undo",
            "Redo | tern::RedoHosts | cmd-shift-z | redo",
            "-",
            "Cut | text_input::Cut |  | cut",
            "Copy | text_input::Copy | cmd-c | copy",
            "Paste | text_input::Paste | cmd-v | paste",
            "Select All | text_input::SelectAll | cmd-a | select-all",
            "-",
            "Clear Scrollback | tern::ClearTerminal | cmd-k | -",
            "Find Host… | tern::FocusHostSearch | cmd-shift-f | -",
            "Command History… | tern::ToggleCommandHistory | cmd-r | -",
        ],
    ),
    (
        "View",
        &[
            "Show or Hide Sidebar | tern::ToggleSidebar | cmd-b | -",
            "Files Panel | tern::ToggleFilesPanel | cmd-shift-o | -",
            "Files Tab | tern::OpenFiles | alt-cmd-o | -",
            "-",
            "Bigger Text | tern::IncreaseFontSize | cmd-= | -",
            "Smaller Text | tern::DecreaseFontSize | cmd-- | -",
            "Actual Size | tern::ResetFontSize | cmd-0 | -",
            "-",
            "Enter Full Screen | tern::ToggleFullScreen | ctrl-cmd-f | -",
        ],
    ),
    (
        "Shell",
        &[
            "Split Right | tern::SplitRight | cmd-d | -",
            "Split Down | tern::SplitDown | cmd-shift-d | -",
            "Split Right with Host… | tern::SplitRightWithHost | alt-cmd-d | -",
            "Split Down with Host… | tern::SplitDownWithHost |  | -",
            "-",
            "Focus Pane Left | tern::FocusPaneLeft | alt-cmd-left | -",
            "Focus Pane Right | tern::FocusPaneRight | alt-cmd-right | -",
            "Focus Pane Up | tern::FocusPaneUp | alt-cmd-up | -",
            "Focus Pane Down | tern::FocusPaneDown | alt-cmd-down | -",
            "Close Pane | tern::ClosePane |  | -",
            "Equalize Panes | tern::EqualizePanes |  | -",
            "Zoom Pane | tern::ZoomPane | cmd-shift-enter | -",
            "-",
            "Snippets… | tern::ToggleSnippets | cmd-shift-s | -",
            "Fill Password | tern::FillPassword | cmd-\\ | -",
        ],
    ),
    (
        "Window",
        &[
            "Minimize | tern::Minimize | cmd-m | -",
            "Zoom | tern::Zoom |  | -",
            "-",
            "Show Next Tab | tern::NextTab | cmd-shift-] | -",
            "Show Previous Tab | tern::PrevTab | cmd-shift-[ | -",
            "-",
            "Bring All to Front | tern::BringAllToFront |  | -",
        ],
    ),
    ("Help", &["tern Help | tern::OpenHelp |  | -"]),
];

#[test]
fn the_app_menu_is_the_table_in_its_old_order_names_and_chords() {
    let role = |role: Option<OsRole>| match role {
        None => "-",
        Some(OsRole::Cut) => "cut",
        Some(OsRole::Copy) => "copy",
        Some(OsRole::Paste) => "paste",
        Some(OsRole::SelectAll) => "select-all",
        Some(OsRole::Undo) => "undo",
        Some(OsRole::Redo) => "redo",
    };
    let actual: Vec<(String, Vec<String>)> = menu_layout()
        .into_iter()
        .map(|(menu, entries)| {
            let lines = entries
                .into_iter()
                .map(|entry| match entry {
                    MenuEntry::Separator => "-".to_owned(),
                    MenuEntry::Services => "Services".to_owned(),
                    MenuEntry::Item(cmd) => {
                        let chord = match cmd.mac_combo {
                            "" => String::new(),
                            combo => unparsed(combo),
                        };
                        format!(
                            "{} | {} | {chord} | {}",
                            cmd.menu_label(),
                            (cmd.action.unwrap())().name(),
                            role(cmd.os_role)
                        )
                    }
                })
                .collect();
            (menu.name().to_owned(), lines)
        })
        .collect();
    let expected: Vec<(String, Vec<String>)> = MENU_BEFORE_TABLE
        .iter()
        .map(|(name, items)| {
            (
                (*name).to_owned(),
                items.iter().map(|line| (*line).to_owned()).collect(),
            )
        })
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn a_menu_item_and_a_rebindable_command_always_have_an_action() {
    for cmd in COMMANDS {
        if cmd.menu.is_some() || cmd.is_rebindable() {
            assert!(cmd.action.is_some(), "{:?} has no action", cmd.id);
        }
    }
}

/// The chords tern kept for itself before the table listed them: the menu's, the clipboard's
/// and the terminal's.
const FIXED_BEFORE_TABLE: [(bool, &[&str]); 2] = [
    (
        true,
        &[
            "alt-cmd-h",
            "cmd-a",
            "cmd-c",
            "cmd-h",
            "cmd-m",
            "cmd-q",
            "cmd-v",
            "cmd-z",
            "ctrl-cmd-f",
            "shift-cmd-z",
        ],
    ),
    (
        false,
        &[
            "ctrl-shift-c",
            "ctrl-shift-f",
            "ctrl-shift-q",
            "ctrl-shift-v",
        ],
    ),
];

#[test]
fn the_fixed_chords_come_from_the_table_and_are_what_they_were() {
    for (mac, expected) in FIXED_BEFORE_TABLE {
        let mut actual: Vec<&str> = COMMANDS
            .iter()
            .filter(|cmd| !cmd.is_rebindable())
            .map(|cmd| cmd.default_combo_on(mac))
            .filter(|combo| !combo.is_empty())
            .collect();
        actual.sort_unstable();
        assert_eq!(actual, expected, "mac: {mac}");
        for combo in expected {
            assert!(is_fixed_chord(combo, mac), "{combo} (mac: {mac})");
        }
    }
    for (mac, combo) in [(true, ""), (false, ""), (true, "cmd-x"), (true, "cmd-f")] {
        assert!(!is_fixed_chord(combo, mac), "{combo:?} (mac: {mac})");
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
