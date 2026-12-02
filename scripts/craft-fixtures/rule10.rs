// Samples for rule 10 of scripts/check-craft.py, read as a draw site of the app. Not compiled:
// `check-craft.py --self-test` checks that it finds a break on each line marked as one at its
// end, and on no other line.

fn breaks(t: &Theme, s: Surface) {
    // A colour the theme hands out, given an opacity (story 52).
    div().text_color(t.text_on(Text::Muted, s).opacity(0.6)); // craft-fixture: break
    // The same, wrapped over lines: the break is on the line the call starts.
    div().text_color(
        t.text_on(Text::Muted, s) // craft-fixture: break
            .opacity(0.6),
    );
    div().text_color(t.text_on_hover(Text::Main, s, s).opacity(0.5)); // craft-fixture: break
    div().text_color(t.mark_on(Mark::Icon, s).opacity(0.5)); // craft-fixture: break
    // A palette text colour given an opacity, wherever it goes.
    let c = t.muted.opacity(0.5); // craft-fixture: break
    // A palette colour read in a text colour, past a parenthesis in a string or a character.
    div().text_color(if label == ")" { t.muted } else { t.text }); // craft-fixture: break
    div().text_color(if c == ')' { t.text } else { t.muted }); // craft-fixture: break
    div().text_color(if label == r#")"# { th.danger } else { th.text }); // craft-fixture: break
    HighlightStyle { color: Some(t.text), ..Default::default() }; // craft-fixture: break
    // Whatever the receiver is called.
    div().text_color(palette.muted); // craft-fixture: break
    div().text_color(self.palette.accent); // craft-fixture: break
    div().text_color(themes[0].text); // craft-fixture: break
    div().text_color(shell.theme().danger); // craft-fixture: break
}

fn holds(t: &Theme, s: Surface) {
    div().text_color(t.text_on(Text::Muted, s));
    div().text_color(t.text_on(Text::Main, pick(")", s)));
    // An element given an opacity, not its colour: outside the rule (docs/ui.md).
    div().text_color(t.text_on(Text::Main, s)).opacity(0.5);
    // A fill, not a text colour.
    div().bg(t.accent.opacity(0.22));
    // .text_color(t.muted) in a comment.
    // A field that is not a palette colour, and a method of that name.
    div().text_color(colors.cursor);
    div().text_color(t.text_on(Text::Main, s.accent()));
}
