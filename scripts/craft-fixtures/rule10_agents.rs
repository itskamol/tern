// Samples for rule 10 of scripts/check-craft.py, read as a file the palette half leaves out by
// name: there only the opacity half holds.

fn left_out(t: &Theme, s: Surface) {
    div().text_color(t.muted);
    div().text_color(t.text.opacity(0.8)); // craft-fixture: break
    div().text_color(t.text_on(Text::Muted, s).opacity(0.6)); // craft-fixture: break
}
