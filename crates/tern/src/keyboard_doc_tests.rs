//! Keeps the published defaults in step with the command table on both platforms.

#![allow(clippy::unwrap_used)]

use super::badge_for;
use crate::commands::COMMANDS;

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
