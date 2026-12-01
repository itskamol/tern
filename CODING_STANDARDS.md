# Coding standards

Where tern's standards are written. A review reads these; none is repeated here.

- `CRAFT.md`: the rules every change is held to.
- `docs/testing.md`: what makes a test worth keeping, and what a test must not do.
- `GLOSSARY.md`: the words for things. Code, comments and messages use them.
- `docs/adr/`: decisions that stand. A change that goes against one says so and why.
- `docs/ui.md` and `docs/keyboard.md`: what the app shows and which keys do what.

Already enforced by `scripts/gates.sh`, so not a review's job: formatting, clippy with
`-D warnings`, and the mechanical rules in `scripts/check-craft.sh` (file length, attribution
headers, a bounded `accept()` in tests, a test naming the real home folder, `Debug` on a type
holding a secret).

Left to a reviewer's judgement, because no script can tell:

- Code in a production file that only tests use (`#[cfg(test)] pub`, a widened visibility): can
  the test reach the same thing through the module's interface?
- A test that would stay green with the behaviour broken, or that restates the code it tests.
- A test that reaches the person's home folder, Keychain or network through the code under
  test.
