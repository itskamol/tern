//! Single command table feeding Settings → Shortcuts and key bindings.
//! Every rebindable command's identity, Settings label, per-platform default chords,
//! rebindability and action live in one row here so they cannot drift.

use gpui::Action;
use serde::{Deserialize, Serialize};

/// Stable identity of a rebindable command, serialized as the key in `keymap.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutId {
    HostPicker,
    SearchHosts,
    Snippets,
    NewConnection,
    SplitRight,
    SplitDown,
    SplitRightWithHost,
    PaneLeft,
    PaneRight,
    PaneUp,
    PaneDown,
    ResizeLeft,
    ResizeRight,
    ResizeUp,
    ResizeDown,
    Settings,
    ToggleSidebar,
    BrowseFiles,
    FilesPanel,
    CloseTab,
    NextTab,
    PrevTab,
    FontBigger,
    FontSmaller,
    FontReset,
    FillPassword,
    ClearTerminal,
    CommandHistory,
    ZoomPane,
}

/// One row of the command table.
#[derive(Debug, Clone, Copy)]
pub struct Command {
    pub id: ShortcutId,
    pub label: &'static str,
    pub mac_combo: &'static str,
    pub other_combo: &'static str,
    pub rebindable: bool,
    pub action: fn() -> Box<dyn Action>,
}

impl Command {
    /// Default chord for the current platform.
    pub fn default_combo(&self) -> &'static str {
        self.default_combo_on(cfg!(target_os = "macos"))
    }

    /// Default chord for macOS (`mac = true`) or other platforms (`mac = false`).
    pub fn default_combo_on(&self, mac: bool) -> &'static str {
        if mac {
            self.mac_combo
        } else {
            self.other_combo
        }
    }
}

fn action<A: Action + Default>() -> Box<dyn Action> {
    Box::new(A::default())
}

/// All commands in display order for Settings → Shortcuts.
pub const COMMANDS: &[Command] = &[
    Command {
        id: ShortcutId::HostPicker,
        label: "New tab (pick a host)",
        mac_combo: "cmd-t",
        other_combo: "ctrl-shift-t",
        rebindable: true,
        action: action::<crate::picker::ToggleHostPicker>,
    },
    Command {
        id: ShortcutId::SearchHosts,
        label: "Search hosts",
        mac_combo: "cmd-shift-f",
        other_combo: "ctrl-alt-f",
        rebindable: true,
        action: action::<crate::shell::FocusHostSearch>,
    },
    Command {
        id: ShortcutId::Snippets,
        label: "Snippets",
        mac_combo: "cmd-shift-s",
        other_combo: "ctrl-alt-s",
        rebindable: true,
        action: action::<crate::shell::ToggleSnippets>,
    },
    Command {
        id: ShortcutId::NewConnection,
        label: "New connection",
        mac_combo: "cmd-n",
        other_combo: "ctrl-shift-n",
        rebindable: true,
        action: action::<crate::shell::NewConnection>,
    },
    Command {
        id: ShortcutId::SplitRight,
        label: "Split right",
        mac_combo: "cmd-d",
        other_combo: "ctrl-shift-d",
        rebindable: true,
        action: action::<crate::shell::SplitRight>,
    },
    Command {
        id: ShortcutId::SplitDown,
        label: "Split down",
        mac_combo: "cmd-shift-d",
        other_combo: "ctrl-alt-d",
        rebindable: true,
        action: action::<crate::shell::SplitDown>,
    },
    Command {
        id: ShortcutId::SplitRightWithHost,
        label: "Split right with host",
        mac_combo: "alt-cmd-d",
        other_combo: "ctrl-shift-alt-d",
        rebindable: true,
        action: action::<crate::shell::SplitRightWithHost>,
    },
    Command {
        id: ShortcutId::PaneLeft,
        label: "Focus pane left",
        mac_combo: "alt-cmd-left",
        other_combo: "ctrl-alt-left",
        rebindable: true,
        action: action::<crate::shell::FocusPaneLeft>,
    },
    Command {
        id: ShortcutId::PaneRight,
        label: "Focus pane right",
        mac_combo: "alt-cmd-right",
        other_combo: "ctrl-alt-right",
        rebindable: true,
        action: action::<crate::shell::FocusPaneRight>,
    },
    Command {
        id: ShortcutId::PaneUp,
        label: "Focus pane up",
        mac_combo: "alt-cmd-up",
        other_combo: "ctrl-alt-up",
        rebindable: true,
        action: action::<crate::shell::FocusPaneUp>,
    },
    Command {
        id: ShortcutId::PaneDown,
        label: "Focus pane down",
        mac_combo: "alt-cmd-down",
        other_combo: "ctrl-alt-down",
        rebindable: true,
        action: action::<crate::shell::FocusPaneDown>,
    },
    Command {
        id: ShortcutId::ResizeLeft,
        label: "Move divider left",
        mac_combo: "ctrl-cmd-left",
        other_combo: "ctrl-shift-alt-left",
        rebindable: true,
        action: action::<crate::shell::ResizePaneLeft>,
    },
    Command {
        id: ShortcutId::ResizeRight,
        label: "Move divider right",
        mac_combo: "ctrl-cmd-right",
        other_combo: "ctrl-shift-alt-right",
        rebindable: true,
        action: action::<crate::shell::ResizePaneRight>,
    },
    Command {
        id: ShortcutId::ResizeUp,
        label: "Move divider up",
        mac_combo: "ctrl-cmd-up",
        other_combo: "ctrl-shift-alt-up",
        rebindable: true,
        action: action::<crate::shell::ResizePaneUp>,
    },
    Command {
        id: ShortcutId::ResizeDown,
        label: "Move divider down",
        mac_combo: "ctrl-cmd-down",
        other_combo: "ctrl-shift-alt-down",
        rebindable: true,
        action: action::<crate::shell::ResizePaneDown>,
    },
    Command {
        id: ShortcutId::Settings,
        label: "Open settings",
        mac_combo: "cmd-,",
        other_combo: "ctrl-,",
        rebindable: true,
        action: action::<crate::shell::OpenSettings>,
    },
    Command {
        id: ShortcutId::ToggleSidebar,
        label: "Toggle sidebar",
        mac_combo: "cmd-b",
        other_combo: "ctrl-shift-b",
        rebindable: true,
        action: action::<crate::shell::ToggleSidebar>,
    },
    // The panel took ⇧⌘O (#37); the tab keeps its place in the menu.
    Command {
        id: ShortcutId::BrowseFiles,
        label: "Files tab",
        mac_combo: "alt-cmd-o",
        other_combo: "ctrl-shift-alt-o",
        rebindable: true,
        action: action::<crate::shell::OpenFiles>,
    },
    Command {
        id: ShortcutId::FilesPanel,
        label: "Files panel",
        mac_combo: "cmd-shift-o",
        other_combo: "ctrl-alt-o",
        rebindable: true,
        action: action::<crate::shell::ToggleFilesPanel>,
    },
    Command {
        id: ShortcutId::CloseTab,
        label: "Close tab",
        mac_combo: "cmd-w",
        other_combo: "ctrl-shift-w",
        rebindable: true,
        action: action::<crate::tabs::CloseTab>,
    },
    Command {
        id: ShortcutId::NextTab,
        label: "Next tab",
        mac_combo: "cmd-shift-]",
        other_combo: "ctrl-shift-]",
        rebindable: true,
        action: action::<crate::tabs::NextTab>,
    },
    Command {
        id: ShortcutId::PrevTab,
        label: "Previous tab",
        mac_combo: "cmd-shift-[",
        other_combo: "ctrl-shift-[",
        rebindable: true,
        action: action::<crate::tabs::PrevTab>,
    },
    Command {
        id: ShortcutId::FontBigger,
        label: "Bigger text",
        mac_combo: "cmd-=",
        other_combo: "ctrl-=",
        rebindable: true,
        action: action::<crate::shell::IncreaseFontSize>,
    },
    Command {
        id: ShortcutId::FontSmaller,
        label: "Smaller text",
        mac_combo: "cmd--",
        other_combo: "ctrl--",
        rebindable: true,
        action: action::<crate::shell::DecreaseFontSize>,
    },
    Command {
        id: ShortcutId::FontReset,
        label: "Default text size",
        mac_combo: "cmd-0",
        other_combo: "ctrl-0",
        rebindable: true,
        action: action::<crate::shell::ResetFontSize>,
    },
    // Ctrl+\ alone is SIGQUIT in a terminal.
    Command {
        id: ShortcutId::FillPassword,
        label: "Fill password",
        mac_combo: "cmd-\\",
        other_combo: "ctrl-shift-\\",
        rebindable: true,
        action: action::<crate::shell::FillPassword>,
    },
    Command {
        id: ShortcutId::ClearTerminal,
        label: "Clear scrollback",
        mac_combo: "cmd-k",
        other_combo: "ctrl-shift-k",
        rebindable: true,
        action: action::<crate::shell::ClearTerminal>,
    },
    // Free in the workspace; cmd-shift-r if it is ever taken. Ctrl+R alone is shell reverse search.
    Command {
        id: ShortcutId::CommandHistory,
        label: "Command history",
        mac_combo: "cmd-r",
        other_combo: "ctrl-shift-r",
        rebindable: true,
        action: action::<crate::shell::ToggleCommandHistory>,
    },
    Command {
        id: ShortcutId::ZoomPane,
        label: "Zoom pane",
        mac_combo: "shift-cmd-enter",
        other_combo: "ctrl-shift-enter",
        rebindable: true,
        action: action::<crate::shell::ZoomPane>,
    },
];

/// Every command shown in Settings → Shortcuts and bound through `Keymap`.
pub fn rebindable() -> impl Iterator<Item = &'static Command> {
    COMMANDS.iter().filter(|cmd| cmd.rebindable)
}

/// Looks up one command row by its shortcut identity.
pub fn by_id(id: ShortcutId) -> Option<&'static Command> {
    COMMANDS.iter().find(|cmd| cmd.id == id)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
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
                    cmd.rebindable,
                    (cmd.action)().name(),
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
}
