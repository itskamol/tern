// Samples for rule 10 of scripts/check-craft.py, read as the Alert's file, whose colours are its
// own and named like the palette's: only the opacity half holds there.

fn own(colors: &Colors, t: &Theme) {
    div().text_color(colors.text);
    div().text_color(t.muted.opacity(0.5)); // craft-fixture: break
}
