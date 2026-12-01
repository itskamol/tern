#[test]
fn quit_hide_and_minimise_display_the_chords_a_person_reads() {
    let expected = if cfg!(target_os = "macos") {
        "⌘Q  ⌘H  ⌘M"
    } else {
        // Hide and Minimize have no chord off a Mac.
        "Ctrl+Shift+Q"
    };
    assert_eq!(super::system_command_chords(), expected);
}
