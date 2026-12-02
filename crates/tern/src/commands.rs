//! The command table: one row per command (`command_rows`) holds its identity, its names, its
//! default chords, whether the person can rebind it, its place in the app menu and its action.
//! Settings → Shortcuts, the key bindings, the app menu and the list of fixed chords are all
//! read from it, so a command is added by one row and cannot be given in a second place.
//! Handlers stay where they are.
//!
//! Deliberately outside the table, bound where they are used:
//! - The chords the text field (`text_input.rs`) and the terminal bind themselves. Their `Held`
//!   rows state the chord (⌘C, ⌘V, ⌘A, Ctrl+Shift+F) so Settings → Shortcuts refuses it to a
//!   shortcut; the binding stays with the view that reads it, in its own key context. Cut has no
//!   chord in its row: ⌘X is not fixed today, so it stays free to record.
//! - `ctrl-tab` and `ctrl-shift-tab`, the second chords for the next and previous tab, bound in
//!   `tabs.rs` beside the tab slots; the slots are fixed chords of their own, not rows.

use gpui::{Action, KeyBinding, KeyBindingContextPredicate};
use serde::{Deserialize, Serialize};

/// Stable identity of a command, serialized as the key in `keymap.json`. Only a rebindable
/// command's identity is ever kept from that file (`Keymap::load`).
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
    PortForwards,
    BroadcastInput,
    SessionLogging,
    RenameTab,
    Theme,
    // Fixed commands: the menu's own, the clipboard's and the terminal's.
    Quit,
    Hide,
    HideOthers,
    Minimize,
    FullScreen,
    Undo,
    Redo,
    About,
    CheckForUpdates,
    ShowAll,
    ZoomWindow,
    BringAllToFront,
    Help,
    SplitDownWithHost,
    ClosePane,
    EqualizePanes,
    Cut,
    Copy,
    Paste,
    SelectAll,
    TerminalFind,
}

/// Who binds a command's default chord, and whether the person can change it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chord {
    /// The keymap binds it and Settings → Shortcuts can change it.
    Rebindable,
    /// tern binds it for good, in this key context (`None` is everywhere).
    Fixed(Option<&'static str>),
    /// tern keeps the chord from the keymap, but the text field or the terminal reads it.
    Held,
}

/// The menus of the macOS menu bar, in bar order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMenu {
    App,
    File,
    Edit,
    View,
    Shell,
    Window,
    Help,
}

impl AppMenu {
    const ALL: [Self; 7] = [
        Self::App,
        Self::File,
        Self::Edit,
        Self::View,
        Self::Shell,
        Self::Window,
        Self::Help,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::App => "tern",
            Self::File => "File",
            Self::Edit => "Edit",
            Self::View => "View",
            Self::Shell => "Shell",
            Self::Window => "Window",
            Self::Help => "Help",
        }
    }
}

/// Where a command sits in the app menu: its menu, its group (a separator lies between groups)
/// and its rank within the group.
#[derive(Debug, Clone, Copy)]
pub struct MenuPlace {
    pub menu: AppMenu,
    pub group: u8,
    pub rank: u8,
}

pub const fn place(menu: AppMenu, group: u8, rank: u8) -> MenuPlace {
    MenuPlace { menu, group, rank }
}

/// What the system does with a menu item beyond running its action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsRole {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// One row of the command table.
#[derive(Debug, Clone, Copy)]
pub struct Command {
    pub id: ShortcutId,
    /// Its name in Settings → Shortcuts and in conflict messages.
    pub label: &'static str,
    /// Its name in the app menu, where that differs from `label`.
    pub menu_name: Option<&'static str>,
    /// Default chord on macOS; empty when none.
    pub mac_combo: &'static str,
    /// Default chord elsewhere; empty when none.
    pub other_combo: &'static str,
    pub chord: Chord,
    pub menu: Option<MenuPlace>,
    pub os_role: Option<OsRole>,
    /// What it dispatches; `None` for a chord a view reads by itself.
    pub action: Option<fn() -> Box<dyn Action>>,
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

    /// Whether it has a default chord on macOS (`mac = true`) or on other platforms: a
    /// rebindable row with none starts unbound.
    pub fn has_default_on(&self, mac: bool) -> bool {
        !self.default_combo_on(mac).is_empty()
    }

    pub fn is_rebindable(&self) -> bool {
        self.chord == Chord::Rebindable
    }

    /// Its name in the app menu.
    pub fn menu_label(&self) -> &'static str {
        self.menu_name.unwrap_or(self.label)
    }
}

pub use crate::command_rows::COMMANDS;

/// Every command shown in Settings → Shortcuts and bound through `Keymap`.
pub fn rebindable() -> impl Iterator<Item = &'static Command> {
    COMMANDS.iter().filter(|cmd| cmd.is_rebindable())
}

/// Looks up one command row by its shortcut identity.
pub fn by_id(id: ShortcutId) -> Option<&'static Command> {
    COMMANDS.iter().find(|cmd| cmd.id == id)
}

/// Whether `combo` is a chord tern keeps for itself outside the keymap, on macOS (`mac`) or
/// elsewhere: the menu's, the clipboard's and the terminal's. The slot chords are the keymap's.
pub fn is_fixed_chord(combo: &str, mac: bool) -> bool {
    !combo.is_empty()
        && COMMANDS
            .iter()
            .any(|cmd| !cmd.is_rebindable() && cmd.default_combo_on(mac) == combo)
}

/// The key bindings tern installs for the fixed commands, in table order.
pub fn fixed_bindings_on(mac: bool) -> Vec<KeyBinding> {
    COMMANDS
        .iter()
        .filter_map(|cmd| {
            let Chord::Fixed(context) = cmd.chord else {
                return None;
            };
            if !cmd.has_default_on(mac) {
                return None;
            }
            let combo = cmd.default_combo_on(mac);
            let context = match context {
                Some(text) => Some(std::rc::Rc::new(
                    KeyBindingContextPredicate::parse(text).ok()?,
                )),
                None => None,
            };
            KeyBinding::load(
                combo,
                (cmd.action?)(),
                context,
                false,
                None,
                &gpui::DummyKeyboardMapper,
            )
            .ok()
        })
        .collect()
}

/// [`fixed_bindings_on`] for this platform.
pub fn fixed_bindings() -> Vec<KeyBinding> {
    fixed_bindings_on(cfg!(target_os = "macos"))
}

/// One line of an app menu.
#[derive(Debug, Clone, Copy)]
pub enum MenuEntry {
    Separator,
    /// The system's Services submenu: not a command.
    Services,
    Item(&'static Command),
}

/// The group of the tern menu that holds the system's Services submenu.
const SERVICES_GROUP: u8 = 2;

/// The app menu: every menu in bar order, its commands in rank order, groups apart by a
/// separator.
pub fn menu_layout() -> Vec<(AppMenu, Vec<MenuEntry>)> {
    AppMenu::ALL
        .iter()
        .map(|&menu| {
            let mut placed: Vec<(u8, u8, MenuEntry)> = COMMANDS
                .iter()
                .filter_map(|cmd| {
                    let at = cmd.menu.filter(|at| at.menu == menu)?;
                    Some((at.group, at.rank, MenuEntry::Item(cmd)))
                })
                .collect();
            if menu == AppMenu::App {
                placed.push((SERVICES_GROUP, 0, MenuEntry::Services));
            }
            placed.sort_by_key(|&(group, rank, _)| (group, rank));
            let mut entries = Vec::new();
            let mut last_group = None;
            for (group, _, entry) in placed {
                if last_group.is_some_and(|last| last != group) {
                    entries.push(MenuEntry::Separator);
                }
                last_group = Some(group);
                entries.push(entry);
            }
            (menu, entries)
        })
        .collect()
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
