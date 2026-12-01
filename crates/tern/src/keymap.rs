// Adapted from zeron crates/ui/src/settings.rs (combo_from_keystroke_on, badge_combo_on) and
// crates/ui/src/settings/shortcuts.rs (record_key, RecordOutcome, refusal) (MIT).
//! Every rebindable shortcut, the user's overrides in `keymap.json`, and the pure helpers the
//! Shortcuts page records with. ⌘ chords belong to tern; everything else reaches the remote
//! shell, so a recorded shortcut must use ⌘, ⌃ or ⌥ (or be a function key).
//!
//! Windows and Linux. ⌘ is the Super key there, which window managers keep, so the defaults
//! are a second table (`other_combo`) built on the rule terminals on those systems follow: plain
//! Ctrl-<letter> belongs to the shell (^C, ^D, ^W, ^K, ^R, ^B, ^N ...), so an app shortcut is
//! Ctrl+Shift-<key>, or Ctrl+Alt-<key> where Ctrl+Shift is already taken (the terminal's own
//! copy, paste and find use Ctrl+Shift+C/V/F). Keys that send nothing to a shell (Ctrl+comma,
//! Ctrl+=, Ctrl+-, Ctrl+0) stay plain Ctrl. The file stores combos in the same `cmd-`/`ctrl-`
//! spelling everywhere; a combo recorded on one system binds as written on the other.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use gpui::{App, Global, KeyBinding};
use serde::{Deserialize, Serialize};

use crate::hover::Accessible;
use crate::theme::Theme;

pub use crate::commands::ShortcutId;

const FILE_NAME: &str = "keymap.json";

/// ⌥⌘ and a digit on macOS, Ctrl+Shift and a digit elsewhere: focus pane `n` (1–9).
pub fn pane_slot(n: usize) -> String {
    pane_slot_on(n, cfg!(target_os = "macos"))
}

fn pane_slot_on(n: usize, mac: bool) -> String {
    // Ctrl+Alt is AltGr on many layouts, where Ctrl+Alt+2 types "@": not taken off macOS.
    let held = if mac { "alt-cmd" } else { "ctrl-shift" };
    format!("{held}-{n}")
}

/// ⌘ and a digit on macOS, Alt and a digit elsewhere: activate tab `n` (1–9).
pub fn tab_slot(n: usize) -> String {
    tab_slot_on(n, cfg!(target_os = "macos"))
}

fn tab_slot_on(n: usize, mac: bool) -> String {
    // Alt+1..9 off macOS: plain Ctrl+digit is the shell's, and Super is the desktop's.
    let held = if mac { "cmd" } else { "alt" };
    format!("{held}-{n}")
}

/// A chord tern keeps for itself: the command table's fixed ones, and the pane and tab slots.
fn reserved_on(combo: &str, mac: bool) -> bool {
    crate::commands::is_fixed_chord(combo, mac)
        || (1..=9).any(|n| pane_slot_on(n, mac) == combo || tab_slot_on(n, mac) == combo)
}

/// The user's overrides; an empty string unbinds. Anything absent uses its default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keymap(pub BTreeMap<ShortcutId, String>);

impl Global for Keymap {}

impl Keymap {
    pub fn combo(&self, id: ShortcutId) -> &str {
        self.combo_on(id, cfg!(target_os = "macos"))
    }

    fn combo_on(&self, id: ShortcutId, mac: bool) -> &str {
        self.0.get(&id).map_or_else(
            || crate::commands::by_id(id).map_or("", |cmd| cmd.default_combo_on(mac)),
            String::as_str,
        )
    }

    pub fn is_default(&self, id: ShortcutId) -> bool {
        crate::commands::by_id(id).is_some_and(|cmd| self.combo(id) == cmd.default_combo())
    }

    /// Sets `id` to `combo`, dropping the override when it equals the default.
    pub fn set(&mut self, id: ShortcutId, combo: &str) {
        if crate::commands::by_id(id).is_some_and(|cmd| combo == cmd.default_combo()) {
            self.0.remove(&id);
        } else {
            self.0.insert(id, combo.to_owned());
        }
    }

    /// Missing file → defaults; a broken one is logged and ignored.
    pub fn load(dir: &Path) -> Self {
        Self::load_on(dir, cfg!(target_os = "macos"))
    }

    fn load_on(dir: &Path, mac: bool) -> Self {
        let mut keymap: Self = match std::fs::read_to_string(dir.join(FILE_NAME)) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "keymap_corrupt_using_defaults");
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        // A file from before a chord became fixed may give it to a shortcut; the fixed one wins.
        // Only a rebindable command keeps a binding.
        keymap.0.retain(|id, combo| {
            crate::commands::by_id(*id).is_some_and(|cmd| cmd.is_rebindable())
                && !reserved_on(combo, mac)
        });
        keymap
    }

    /// Temp file + rename.
    ///
    /// # Errors
    /// When the directory or file cannot be written.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(FILE_NAME);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(
            &tmp,
            serde_json::to_string_pretty(self).map_err(io::Error::other)?,
        )?;
        std::fs::rename(&tmp, &path)
    }

    /// Why `combo` cannot go to `id`, or `None` when it can.
    pub fn refusal(&self, id: ShortcutId, combo: &str) -> Option<String> {
        self.refusal_on(id, combo, cfg!(target_os = "macos"))
    }

    fn refusal_on(&self, id: ShortcutId, combo: &str, mac: bool) -> Option<String> {
        if combo.is_empty() {
            return None;
        }
        if reserved_on(combo, mac) {
            return Some(format!(
                "{} is one of tern's fixed shortcuts",
                badge_for(combo, mac)
            ));
        }
        crate::commands::rebindable()
            .find(|other| other.id != id && self.combo_on(other.id, mac) == combo)
            .map(|other| format!("{} is already “{}”", badge_for(combo, mac), other.label))
    }

    /// Key bindings for every bound shortcut.
    pub fn bindings(&self) -> Vec<KeyBinding> {
        crate::commands::rebindable()
            .filter(|cmd| !self.combo(cmd.id).is_empty())
            .filter_map(|cmd| {
                KeyBinding::load(
                    self.combo(cmd.id),
                    (cmd.action?)(),
                    None,
                    false,
                    None,
                    &gpui::DummyKeyboardMapper,
                )
                .ok()
            })
            .collect()
    }
}

/// Re-installs every binding: the app's fixed ones, then the keymap's.
pub fn apply(cx: &mut App) {
    let keymap = cx.global::<Keymap>().clone();
    cx.clear_key_bindings();
    cx.bind_keys(crate::commands::fixed_bindings());
    cx.bind_keys(crate::tabs::bindings());
    cx.bind_keys(crate::text_input::bindings());
    cx.bind_keys(keymap.bindings());
}

/// Outcome of one keystroke while recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Record {
    /// Escape: keep the old shortcut.
    Cancelled,
    /// Backspace or Delete with no modifier: unbind.
    Cleared,
    /// A bare modifier, or a key that would reach the shell: keep listening.
    Ignored,
    Set(String),
}

pub fn record(key: &str, ctrl: bool, alt: bool, shift: bool, cmd: bool) -> Record {
    let key = key.trim().to_lowercase();
    let any_mod = ctrl || alt || cmd;
    match key.as_str() {
        "escape" if !any_mod && !shift => return Record::Cancelled,
        "backspace" | "delete" if !any_mod && !shift => return Record::Cleared,
        "" | "control" | "ctrl" | "alt" | "shift" | "cmd" | "platform" | "fn" => {
            return Record::Ignored;
        }
        _ => {}
    }
    let function_key = key.len() > 1 && key.starts_with('f') && key[1..].parse::<u8>().is_ok();
    if !any_mod && !function_key {
        return Record::Ignored;
    }
    let mut parts = Vec::new();
    if ctrl {
        parts.push("ctrl");
    }
    if alt {
        parts.push("alt");
    }
    if shift {
        parts.push("shift");
    }
    if cmd {
        parts.push("cmd");
    }
    parts.push(&key);
    Record::Set(parts.join("-"))
}

/// `cmd-shift-]` → `⇧⌘]` on macOS, in its menu order ⌃⌥⇧⌘; `Ctrl+Shift+]` elsewhere.
pub fn badge(combo: &str) -> String {
    badge_for(combo, cfg!(target_os = "macos"))
}

fn badge_for(combo: &str, mac: bool) -> String {
    if combo.is_empty() {
        return "—".into();
    }
    // A trailing "-" is the minus key, not a separator.
    let (mods, key) = match combo.strip_suffix("--") {
        Some(rest) => (rest, "-"),
        None => combo.rsplit_once('-').unwrap_or(("", combo)),
    };
    let parts: Vec<&str> = mods.split('-').collect();
    let mut key_label = String::new();
    let mut chars = key.chars();
    if let Some(first) = chars.next() {
        key_label.extend(first.to_uppercase());
        key_label.push_str(chars.as_str());
    }
    if mac {
        let mut out = String::new();
        for (name, glyph) in [("ctrl", '⌃'), ("alt", '⌥'), ("shift", '⇧'), ("cmd", '⌘')] {
            if parts.contains(&name) {
                out.push(glyph);
            }
        }
        out.push_str(&key_label);
        return out;
    }
    let mut out = String::new();
    for (name, word) in [
        ("ctrl", "Ctrl"),
        ("alt", "Alt"),
        ("shift", "Shift"),
        ("cmd", "Super"),
    ] {
        if parts.contains(&name) {
            out.push_str(word);
            out.push('+');
        }
    }
    out.push_str(&key_label);
    out
}

/// The name of the icon button that runs `id`: the command's name in the Commands table, except
/// the sidebar's gear, which is "Settings" (the table's "Open settings" is the Start page's row).
pub fn button_name(id: ShortcutId) -> &'static str {
    match id {
        ShortcutId::Settings => "Settings",
        _ => crate::commands::by_id(id).map_or("", |command| command.label),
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

/// An icon button that runs a command, named by [`button_name`] and tipped with its chord now.
pub trait CommandButton: Accessible {
    fn command_button(self, id: ShortcutId, t: &Theme) -> Self {
        let name = button_name(id);
        debug_assert!(!name.is_empty(), "{id:?} has no name in the Commands table");
        self.live_tip_button(
            name,
            move |cx| command_tip(name, id, cx.global::<Keymap>()),
            t,
        )
    }
}

impl<T: Accessible> CommandButton for T {}

/// A fixed chord as the settings page shows it: ⌘ on macOS, Ctrl elsewhere.
pub fn primary_hint(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{key}")
    } else {
        format!("Ctrl+{key}")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::commands::COMMANDS;

    #[test]
    fn recording_needs_a_modifier_and_orders_it() {
        assert_eq!(
            record("k", false, false, false, true),
            Record::Set("cmd-k".into())
        );
        assert_eq!(
            record("P", true, true, true, true),
            Record::Set("ctrl-alt-shift-cmd-p".into())
        );
        assert_eq!(record("k", false, false, false, false), Record::Ignored);
        assert_eq!(record("shift", false, false, true, false), Record::Ignored);
        assert_eq!(
            record("f5", false, false, false, false),
            Record::Set("f5".into())
        );
        assert_eq!(
            record("escape", false, false, false, false),
            Record::Cancelled
        );
        assert_eq!(
            record("backspace", false, false, false, false),
            Record::Cleared
        );
    }

    #[test]
    fn badges_read_like_macos_menus() {
        assert_eq!(badge_for("cmd-shift-]", true), "⇧⌘]");
        assert_eq!(badge_for("ctrl-shift-]", false), "Ctrl+Shift+]");
        assert_eq!(badge_for("cmd--", true), "⌘-");
        assert_eq!(badge_for("ctrl--", false), "Ctrl+-");
        assert_eq!(badge_for("ctrl-alt-cmd-k", true), "⌃⌥⌘K");
        assert_eq!(badge_for("ctrl-alt-left", false), "Ctrl+Alt+Left");
        assert_eq!(badge(""), "—");
    }

    #[test]
    fn overrides_fall_back_to_defaults_and_conflicts_name_the_owner() {
        let (picker, quit) = if cfg!(target_os = "macos") {
            ("cmd-t", "cmd-q")
        } else {
            ("ctrl-shift-t", "ctrl-shift-q")
        };
        let mut k = Keymap::default();
        assert_eq!(k.combo(ShortcutId::HostPicker), picker);
        k.set(ShortcutId::HostPicker, "cmd-p");
        assert_eq!(k.combo(ShortcutId::HostPicker), "cmd-p");
        assert!(!k.is_default(ShortcutId::HostPicker));
        let refusal = k.refusal(ShortcutId::Settings, "cmd-p").unwrap();
        assert!(refusal.contains("New tab (pick a host)"), "{refusal}");
        assert!(k.refusal(ShortcutId::Settings, picker).is_none());
        // Re-recording a shortcut's own chord is not a conflict with itself.
        assert!(k.refusal(ShortcutId::HostPicker, "cmd-p").is_none());
        assert!(k.refusal(ShortcutId::Settings, quit).is_some());
        k.set(ShortcutId::HostPicker, picker);
        assert!(k.0.is_empty());
    }

    #[test]
    fn a_keymap_file_that_gave_a_pane_chord_away_loads_without_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = Keymap::default();
        old.0.insert(ShortcutId::Snippets, pane_slot(2));
        old.0.insert(ShortcutId::HostPicker, "cmd-alt-p".into());
        old.save(dir.path()).unwrap();
        let loaded = Keymap::load(dir.path());
        assert!(loaded.is_default(ShortcutId::Snippets));
        assert_eq!(loaded.combo(ShortcutId::HostPicker), "cmd-alt-p");
    }

    #[test]
    fn a_pane_number_chord_cannot_be_given_to_a_shortcut() {
        let k = Keymap::default();
        for n in 1..=9 {
            let chord = pane_slot(n);
            let why = k.refusal(ShortcutId::Snippets, &chord);
            assert!(why.is_some_and(|w| w.contains("fixed")), "{chord}");
        }
        assert_eq!(k.refusal(ShortcutId::Snippets, &pane_slot(0)), None);
    }

    #[test]
    fn recording_cmd_1_for_a_shortcut_is_refused() {
        let recorded = record("1", false, false, false, true);
        assert_eq!(recorded, Record::Set("cmd-1".into()));
        let k = Keymap::default();
        let why = k.refusal_on(ShortcutId::Snippets, "cmd-1", true);
        assert!(why.is_some_and(|w| w.contains("fixed")));
        if cfg!(target_os = "macos") {
            let host_why = k.refusal(ShortcutId::Snippets, "cmd-1");
            assert!(host_why.is_some_and(|w| w.contains("fixed")));
        }
    }

    #[test]
    fn a_tab_slot_chord_cannot_be_given_to_a_shortcut() {
        let k = Keymap::default();
        for n in 1..=9 {
            let digit = n.to_string();
            let mac_chord = format!("cmd-{n}");
            assert_eq!(
                record(&digit, false, false, false, true),
                Record::Set(mac_chord.clone())
            );
            let why_mac = k.refusal_on(ShortcutId::Snippets, &mac_chord, true);
            assert!(
                why_mac
                    .as_deref()
                    .is_some_and(|w| w.contains("fixed") && w.contains(&format!("⌘{n}"))),
                "mac {mac_chord}: {why_mac:?}"
            );

            let other_chord = format!("alt-{n}");
            assert_eq!(
                record(&digit, false, true, false, false),
                Record::Set(other_chord.clone())
            );
            let why_other = k.refusal_on(ShortcutId::Snippets, &other_chord, false);
            assert!(
                why_other
                    .as_deref()
                    .is_some_and(|w| w.contains("fixed") && w.contains(&format!("Alt+{n}"))),
                "other {other_chord}: {why_other:?}"
            );

            let host_chord = tab_slot(n);
            let why_host = k.refusal(ShortcutId::Snippets, &host_chord);
            assert!(
                why_host.is_some_and(|w| w.contains("fixed")),
                "{host_chord}"
            );
        }
        assert!(!reserved_on("cmd-0", true));
        assert_eq!(k.refusal_on(ShortcutId::Snippets, "alt-0", false), None);
        assert_eq!(k.refusal_on(ShortcutId::Snippets, "alt-1", true), None);
        assert_eq!(k.refusal_on(ShortcutId::Snippets, "cmd-1", false), None);
    }

    #[test]
    fn a_keymap_file_that_gave_a_tab_slot_away_loads_without_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = Keymap::default();
        old.0.insert(ShortcutId::Snippets, tab_slot(1));
        old.0.insert(ShortcutId::ZoomPane, tab_slot(9));
        old.0.insert(ShortcutId::HostPicker, "cmd-alt-p".into());
        old.save(dir.path()).unwrap();
        let loaded = Keymap::load(dir.path());
        assert!(loaded.is_default(ShortcutId::Snippets));
        assert!(loaded.is_default(ShortcutId::ZoomPane));
        assert_eq!(loaded.combo(ShortcutId::HostPicker), "cmd-alt-p");

        let mut both = Keymap::default();
        both.0.insert(ShortcutId::Snippets, "cmd-1".into());
        both.0.insert(ShortcutId::ZoomPane, "alt-1".into());
        both.0.insert(ShortcutId::HostPicker, "cmd-9".into());
        both.0.insert(ShortcutId::CloseTab, "alt-9".into());
        both.save(dir.path()).unwrap();

        let mac_loaded = Keymap::load_on(dir.path(), true);
        assert!(!mac_loaded.0.contains_key(&ShortcutId::Snippets));
        assert!(!mac_loaded.0.contains_key(&ShortcutId::HostPicker));
        assert_eq!(mac_loaded.combo_on(ShortcutId::ZoomPane, true), "alt-1");
        assert_eq!(mac_loaded.combo_on(ShortcutId::CloseTab, true), "alt-9");

        let other_loaded = Keymap::load_on(dir.path(), false);
        assert!(!other_loaded.0.contains_key(&ShortcutId::ZoomPane));
        assert!(!other_loaded.0.contains_key(&ShortcutId::CloseTab));
        assert_eq!(other_loaded.combo_on(ShortcutId::Snippets, false), "cmd-1");
        assert_eq!(
            other_loaded.combo_on(ShortcutId::HostPicker, false),
            "cmd-9"
        );
    }

    #[test]
    fn no_two_defaults_share_a_chord_or_take_a_reserved_one() {
        let mut seen = std::collections::BTreeSet::new();
        for cmd in crate::commands::rebindable() {
            let combo = cmd.default_combo();
            assert!(
                combo.is_empty() || seen.insert(combo),
                "{:?} repeats a chord",
                cmd.id
            );
            assert!(
                !reserved_on(combo, cfg!(target_os = "macos")),
                "{:?} is reserved",
                cmd.id
            );
        }
        let (search, snippets) = if cfg!(target_os = "macos") {
            ("cmd-shift-f", "cmd-shift-s")
        } else {
            ("ctrl-alt-f", "ctrl-alt-s")
        };
        assert_eq!(Keymap::default().combo(ShortcutId::SearchHosts), search);
        assert_eq!(Keymap::default().combo(ShortcutId::Snippets), snippets);
    }

    #[test]
    fn each_platform_table_has_distinct_chords() {
        for mac in [true, false] {
            let mut seen = std::collections::BTreeSet::new();
            for cmd in crate::commands::rebindable() {
                let combo = cmd.default_combo_on(mac);
                assert!(
                    combo.is_empty() || seen.insert(combo),
                    "{combo} is bound twice"
                );
                assert!(!reserved_on(combo, mac), "{combo} is reserved");
            }
        }
    }

    #[test]
    fn windows_and_linux_defaults_leave_the_shells_control_keys_alone() {
        for cmd in crate::commands::rebindable() {
            let combo = cmd.other_combo;
            assert!(
                !combo.contains("cmd"),
                "{combo}: Super belongs to the desktop"
            );
            let parts: Vec<&str> = combo.split('-').collect();
            let plain_ctrl_letter = parts.first() == Some(&"ctrl")
                && parts.len() == 2
                && parts[1].len() == 1
                && parts[1].as_bytes()[0].is_ascii_alphabetic();
            assert!(
                !plain_ctrl_letter,
                "{combo} would steal a control character"
            );
            assert!(!reserved_on(combo, false), "{combo} is reserved");
        }
    }

    #[test]
    fn every_default_binds() {
        let k = Keymap::default();
        let expected_count = crate::commands::rebindable()
            .filter(|cmd| !cmd.default_combo().is_empty())
            .count();
        let bindings = k.bindings();
        assert_eq!(bindings.len(), expected_count);
        let bound_actions: Vec<&str> = bindings.iter().map(|b| b.action().name()).collect();
        let table_actions: Vec<&str> = crate::commands::rebindable()
            .filter(|cmd| !cmd.default_combo().is_empty())
            .filter_map(|cmd| Some((cmd.action?)().name()))
            .collect();
        assert_eq!(bound_actions, table_actions);
        let mut k2 = Keymap::default();
        k2.set(ShortcutId::CloseTab, "");
        assert_eq!(k2.bindings().len(), expected_count - 1);
        k2.set(ShortcutId::PortForwards, "cmd-shift-p");
        assert_eq!(k2.bindings().len(), expected_count);
        assert!(k2.refusal(ShortcutId::Theme, "").is_none());
        k2.set(ShortcutId::PortForwards, "");
        assert!(k2.is_default(ShortcutId::PortForwards));
    }

    /// The fixed chords of each platform as they were before the command table listed them:
    /// the menu's, the clipboard's and the terminal's.
    const FIXED_BEFORE_TABLE_MAC: [&str; 10] = [
        "cmd-q",
        "cmd-h",
        "alt-cmd-h",
        "cmd-m",
        "cmd-c",
        "cmd-v",
        "cmd-a",
        "ctrl-cmd-f",
        "cmd-z",
        "shift-cmd-z",
    ];
    const FIXED_BEFORE_TABLE_OTHER: [&str; 4] = [
        "ctrl-shift-q",
        "ctrl-shift-c",
        "ctrl-shift-v",
        "ctrl-shift-f",
    ];

    #[test]
    fn the_fixed_chords_are_what_they_were_before_the_command_table() {
        for (mac, fixed, free) in [
            (
                true,
                FIXED_BEFORE_TABLE_MAC.as_slice(),
                ["", "cmd-x", "cmd-f", "ctrl-tab", "ctrl-shift-tab", "cmd-0"].as_slice(),
            ),
            (
                false,
                FIXED_BEFORE_TABLE_OTHER.as_slice(),
                [
                    "",
                    "ctrl-c",
                    "ctrl-v",
                    "ctrl-a",
                    "ctrl-x",
                    "alt-0",
                    "ctrl-shift-x",
                ]
                .as_slice(),
            ),
        ] {
            for chord in fixed {
                assert!(reserved_on(chord, mac), "{chord} (mac: {mac})");
            }
            for chord in free {
                assert!(!reserved_on(chord, mac), "{chord:?} (mac: {mac})");
            }
            for n in 1..=9 {
                assert!(reserved_on(&pane_slot_on(n, mac), mac));
                assert!(reserved_on(&tab_slot_on(n, mac), mac));
            }
        }
    }

    #[test]
    fn a_keymap_file_that_binds_a_fixed_command_loads_without_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = Keymap::default();
        old.0.insert(ShortcutId::Quit, "cmd-j".into());
        old.0.insert(ShortcutId::Copy, "cmd-j".into());
        old.0.insert(ShortcutId::HostPicker, "cmd-alt-p".into());
        old.save(dir.path()).unwrap();
        let loaded = Keymap::load(dir.path());
        assert_eq!(loaded.0.len(), 1);
        assert_eq!(loaded.combo(ShortcutId::HostPicker), "cmd-alt-p");
    }

    #[test]
    fn keymap_round_trips_through_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut k = Keymap::default();
        k.set(ShortcutId::ToggleSidebar, "cmd-\\");
        k.save(dir.path()).unwrap();
        assert_eq!(Keymap::load(dir.path()), k);
    }

    #[test]
    fn keyboard_document_matches_command_defaults() {
        let document = include_str!("../../../docs/keyboard.md");
        let (_, table) = document
            .split_once("| Action | macOS | Windows / Linux |\n")
            .unwrap();
        let documented: Vec<_> = table
            .lines()
            .skip(1)
            .take_while(|line| line.starts_with('|'))
            .collect();
        let defaults: Vec<_> = COMMANDS
            .iter()
            .filter(|command| !command.mac_combo.is_empty() || !command.other_combo.is_empty())
            .map(|command| {
                let mac = badge_for(command.default_combo_on(true), true).replace('\\', "\\\\");
                let other = badge_for(command.default_combo_on(false), false).replace('\\', "\\\\");
                format!("| {} | {mac} | {other} |", command.label)
            })
            .collect();
        assert_eq!(documented, defaults);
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
        let tip = |id, keymap: &Keymap| command_tip(button_name(id), id, keymap);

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
        let keymap = Keymap::default();
        let chord = if cfg!(target_os = "macos") {
            "⌘,"
        } else {
            "Ctrl+,"
        };
        assert_eq!(
            command_tip(
                button_name(ShortcutId::Settings),
                ShortcutId::Settings,
                &keymap
            ),
            format!("Settings {chord}")
        );
    }

    /// Every icon button's command: `sidebar.rs` and `chrome.rs` give these to `command_button`.
    const BUTTON_COMMANDS: [ShortcutId; 4] = [
        ShortcutId::ToggleSidebar,
        ShortcutId::HostPicker,
        ShortcutId::NewConnection,
        ShortcutId::Settings,
    ];

    #[test]
    fn every_button_has_a_name_to_announce() {
        for id in BUTTON_COMMANDS {
            assert!(!button_name(id).is_empty(), "{id:?}");
        }
    }

    #[test]
    fn a_button_keeps_the_name_it_had_before_the_commands_table() {
        // The names the buttons announced on `main`; the titlebar's "+" is the one that changed.
        assert_eq!(button_name(ShortcutId::ToggleSidebar), "Toggle sidebar");
        assert_eq!(button_name(ShortcutId::NewConnection), "New connection");
        assert_eq!(button_name(ShortcutId::Settings), "Settings");
    }
}
