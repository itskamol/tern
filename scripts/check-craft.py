#!/usr/bin/env python3
"""Rules 6 to 10 of scripts/check-craft.sh: five things a reviewer used to find by reading.

Test code is a *_tests.rs file, a file under tests/, or what follows `#[cfg(test)] mod` (or a
longer form such as `#[cfg(all(test, unix))] mod`) in any other file.

6. A test that awaits one connection on a fake server bounds the wait (docs/testing.md):
   `listener.accept().await` has `timeout(` on its line or the two before it. A server loop
   (`while let ... = listener.accept().await`) is not a wait and is left alone.
7. No test names the person's home folder: no `home_dir()` and no `load_ssh_config_hosts()`
   in test code, unless the line or the one before it says `craft: allow(real-home)` and why.
   Only a direct call is seen: a test that reaches the home folder through the code under
   test is still for a reviewer to find.
8. A type holding a secret keeps `Debug` out (CRAFT.md): no `#[derive(.. Debug ..)]` on a type
   with a field named passphrase, password, secret, pin or token that is a plain string. A
   `SecretString` hides itself and is fine.

9. The `cheap-seals` feature of tern-vault, which seals at a work factor no shipped tern may
   use, is named in a Cargo.toml only by a `[dev-dependencies]` table (or its target-specific
   form) and by its own line in tern-vault's `[features]`. Never a `[dependencies]` or
   `[build-dependencies]` table, `[workspace.dependencies]`, another crate's `[features]`
   (which would make it a flag of a shipped build) or `default`.

10. No text colour is made at a draw site (docs/ui.md, Text at a draw site): no main, muted,
   faint or on-accent colour given an opacity outside the theme (`theme.rs`,
   `theme_surface.rs`) and test code, nor any colour the theme hands out (`text_on(..)`,
   `mark_on(..)` and their `_hover` and `_each` forms), the call wrapped over lines or not;
   and no text colour (the argument of `text_color(`, or a style's `color: Some(..)`) that
   reads a palette colour off the theme anywhere in it (`t.muted`,
   `if a { t.muted } else { th.text }`, `self.theme.danger.opacity(0.8)`, `palette.accent`:
   whatever the receiver is called). A
   status colour given an opacity is a fill elsewhere (`.bg(t.accent.opacity(0.22))`) and is
   left alone there. A text asks `Theme::text_on` for its colour on a named surface, so the
   theme's contrast test knows it. The rule is a pattern check, not a proof: a colour put in a
   variable first is not seen, nor a literal colour. It skips `theme.rs` and
   `theme_surface.rs`, where the colours are made; the opacity half holds in every other file.
   The Agents' files keep the palette they read and are left out of the other half by name.
   Two places keep colours of their own: the Alert (`shell_toast.rs`, left out of the other
   half by name), and the pill that follows a drag of files (`drag_ghost`), white on a dark
   pill, which the rule does not see because its colours are literals. An element's own
   opacity (`div().opacity(..)`) is not a text colour and is left alone. `--self-test` runs
   the rule on the samples in scripts/craft-fixtures/ and says whether it finds each break
   they mark, and nothing else.

Run from the repository root. Prints one line per break and exits 1 when there is one.
"""

import glob
import re
import sys

ACCEPT = re.compile(r"listener\.accept\(\)\s*\.await")
HOME = re.compile(r"\bhome_dir\(\)|\bload_ssh_config_hosts\(\)")
DERIVE = re.compile(r"\s*#\[derive\(([^)]*)\)\]")
SECRET = re.compile(r"\b(passphrase|password|secret|pin|token)\s*:\s*([^,/]+)")
# `#[cfg(test)]` and its longer forms, such as `#[cfg(all(test, unix))]`.
TEST_CFG = re.compile(r"\s*#\[cfg\(.*\btest\b")
TEST_MOD = re.compile(r"\s*(pub(\(\w+\))? )?mod \w+")


# Rule 10: a text colour of the palette, then `.opacity(`, with any spacing or line break between.
TEXT_OPACITY = re.compile(r"\.(?:text|muted|faint|on_accent)\s*\.opacity\(")
# Rule 10: a colour the theme hands out; what follows its closing parenthesis is looked at.
ASKED = re.compile(r"\b(?:text|mark)_on(?:_hover|_each)?\s*\(")
OPACITY_NEXT = re.compile(r"(?:\s|//[^\n]*)*\.opacity\(")
# Rule 10: where a text colour is given: `text_color(` or a style's `color: Some(`.
TEXT_COLOUR_AT = re.compile(r"\.text_color\(|\bcolor\s*:\s*Some\(")
# Rule 10: a palette colour read off the theme, anywhere in a text colour's argument.
PALETTE_COLOUR = re.compile(
    r"[\w)\]]\s*\.\s*"
    r"(?:text|muted|faint|on_accent|danger|warning|success|accent)\b(?!\s*\()"
)
# A character literal, so `'('` is not counted as a parenthesis.
CHAR = re.compile(r"'(?:\\u\{[0-9a-fA-F]+\}|\\.|[^\\'])'")
# The start of a raw string: `r"`, `r#"`, `br##"`.
RAW = re.compile(r'b?r(#*)"')


def skip_literal(code, i):
    """The index after the string, raw string or character literal starting at `i`, or `i`."""
    raw = RAW.match(code, i)
    if raw and (i == 0 or not (code[i - 1].isalnum() or code[i - 1] == "_")):
        end = code.find('"' + raw.group(1), raw.end())
        return len(code) if end < 0 else end + 1 + len(raw.group(1))
    if code[i] == '"':
        k = i + 1
        while k < len(code) and code[k] != '"':
            k += 2 if code[k] == "\\" else 1
        return k + 1
    if code[i] == "'":
        char = CHAR.match(code, i)
        if char:
            return char.end()
    return i


def closing(code, open_at):
    """The index of the parenthesis closing the one that opens at `open_at - 1`, past strings,
    character literals and line comments."""
    depth = 1
    i = open_at
    while i < len(code):
        after = skip_literal(code, i)
        if after != i:
            i = after
            continue
        if code.startswith("//", i):
            newline = code.find("\n", i)
            i = len(code) if newline < 0 else newline
            continue
        if code[i] == "(":
            depth += 1
        elif code[i] == ")":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return len(code)


def argument(code, open_at):
    """The text between the parenthesis that opens at `open_at - 1` and the one closing it."""
    return code[open_at : closing(code, open_at)]


# Where a text colour may be made: the theme.
THEME_FILES = {"theme.rs", "theme_surface.rs"}
# The Alert's file: its colours are its own (seed-design's inverted surface), named like the
# palette's.
OWN_COLOURS = {"shell_toast.rs"}
# The Agents' files, which keep the palette they read.
AGENTS_FILES = {
    "agent_menu.rs",
    "decisions.rs",
    "decision_center.rs",
    "shell_decision_card.rs",
    "shell_agents.rs",
    "shell_agent_vault.rs",
    "shell_settings_agents.rs",
}


def check_text_colours(path, lines, tests_from):
    """Rule 10 on one source file, above its test code."""
    name = path.rsplit("/", 1)[-1]
    if name in THEME_FILES:
        return []
    kept = [("" if line.lstrip().startswith("//") else line) for line in lines[:tests_from]]
    code = "\n".join(kept)
    line = lambda at: code.count("\n", 0, at) + 1
    found = [
        f"a text colour is given an opacity at a draw site: {path}:{line(m.start())}"
        for m in TEXT_OPACITY.finditer(code)
    ]
    found += [
        f"a colour the theme hands out is given an opacity at a draw site: {path}:{line(m.start())}"
        for m in ASKED.finditer(code)
        if OPACITY_NEXT.match(code, closing(code, m.end()) + 1)
    ]
    if name in AGENTS_FILES or name in OWN_COLOURS or "/agents/" in path:
        return found
    found += [
        f"a text colour is read off the palette at a draw site, not asked on a surface: {path}:{line(m.start())}"
        for m in TEXT_COLOUR_AT.finditer(code)
        if PALETTE_COLOUR.search(argument(code, m.end()))
    ]
    return found


FIXTURES = "scripts/craft-fixtures"
# A line of a sample that rule 10 must find a break on.
EXPECT = "craft-fixture: break"


def self_test():
    """Rule 10 on its samples, each read as the file it stands for: every line marked with
    `EXPECT` is found, and no other."""
    failed = []
    for sample, stands_for in [
        ("rule10.rs", "crates/tern/src/fixture.rs"),
        ("rule10_agents.rs", "crates/tern/src/agents/fixture.rs"),
        ("rule10_own_colours.rs", "crates/tern/src/shell_toast.rs"),
    ]:
        lines = open(f"{FIXTURES}/{sample}", encoding="utf-8").read().split("\n")
        want = {n for n, text in enumerate(lines, 1) if EXPECT in text}
        got = {int(found.rsplit(":", 1)[1]) for found in check_text_colours(stands_for, lines, len(lines))}
        failed += [f"rule 10 misses {sample}:{n}" for n in sorted(want - got)]
        failed += [f"rule 10 finds a break that is none, {sample}:{n}" for n in sorted(got - want)]
    print("\n".join(failed), end="\n" if failed else "")
    return 1 if failed else 0


def tests_start(path, lines):
    """The index of the first line of test code; len(lines) when the file has none."""
    if path.endswith("_tests.rs") or "/tests/" in path:
        return 0
    for i, line in enumerate(lines[:-1]):
        if TEST_CFG.match(line) and "not(test)" not in line and TEST_MOD.match(lines[i + 1]):
            return i
    return len(lines)


def check(path):
    lines = open(path, encoding="utf-8").read().split("\n")
    tests_from = tests_start(path, lines)
    found = check_text_colours(path, lines, tests_from)

    for i in range(tests_from, len(lines)):
        line = lines[i]
        if line.lstrip().startswith("//"):
            continue
        if ACCEPT.search(line) and not re.match(r"\s*while\b", line):
            if "timeout(" not in " ".join(lines[max(0, i - 2) : i + 1]):
                found.append(f"a test waits on accept() with no timeout: {path}:{i + 1}")
        if HOME.search(line):
            if "craft: allow(real-home)" not in " ".join(lines[max(0, i - 1) : i + 1]):
                found.append(f"a test names the real home folder: {path}:{i + 1}")

    for i in range(tests_from):
        derive = DERIVE.match(lines[i])
        if not derive or not re.search(r"\bDebug\b", derive.group(1)):
            continue
        start = i + 1
        while start < tests_from and re.match(r"\s*(#\[|//)", lines[start]):
            start += 1
        if start >= tests_from or not re.search(r"\b(struct|enum)\b", lines[start]):
            continue
        depth = 0
        for k in range(start, tests_from):
            line = lines[k]
            field = SECRET.search(line)
            plain = field and "String" in field.group(2) and "Secret" not in field.group(2)
            if plain and not line.lstrip().startswith("//"):
                found.append(
                    f"Debug is derived on a type holding a secret: {path}:{k + 1} ({field.group(1)})"
                )
            depth += line.count("{") - line.count("}")
            if depth <= 0 and ("{" in "".join(lines[start : k + 1]) or ";" in line):
                break
    return found


CHEAP = "cheap-seals"
TABLE = re.compile(r"\s*\[+\s*([^\]]+?)\s*\]+")
# One TOML key: quoted either way, or bare.
KEY = r"""(?:'[^']*'|"[^"]*"|[A-Za-z0-9_-]+)"""
# `[dev-dependencies]`, `[target.'cfg(unix)'.dev-dependencies]`, `[dev-dependencies.tern-vault]`:
# at most one key after `target.`, so a longer path that only ends in the word does not pass.
DEV_TABLE = re.compile(rf"^(target\.{KEY}\.)?dev-dependencies(\.{KEY})?$")
ESCAPE = re.compile(r"\\u([0-9a-fA-F]{4})")


def check_manifest(path):
    """Rule 9 on one Cargo.toml: each line that names the feature, with the table it is in."""
    owner = path.endswith("crates/tern-vault/Cargo.toml")
    table = ""
    found = []
    for n, line in enumerate(open(path, encoding="utf-8").read().split("\n"), 1):
        header = TABLE.match(line)
        if header:
            table = header.group(1)
        # The whole line, comment included: a `#` inside a quoted value is not a comment, and
        # a comment that names the feature belongs under a table that may name it. A `\uXXXX`
        # escape is read as the character it spells.
        line = ESCAPE.sub(lambda m: chr(int(m.group(1), 16)), line)
        if CHEAP not in line:
            continue
        defines = owner and table == "features" and re.match(rf"\s*{CHEAP}\s*=\s*\[\s*\]", line)
        if not (defines or DEV_TABLE.match(table)):
            found.append(f"{CHEAP} is named outside a dev-dependencies table: {path}:{n} ([{table}])")
    return found


def main():
    args = sys.argv[1:]
    if args == ["--self-test"]:
        return self_test()
    paths = [a for a in args if a.endswith(".rs")]
    manifests = [a for a in args if a.endswith("Cargo.toml")]
    if not args:
        paths = sorted(glob.glob("crates/**/*.rs", recursive=True))
        manifests = ["Cargo.toml", *sorted(glob.glob("crates/*/Cargo.toml"))]
    found = [line for path in paths for line in check(path)]
    found += [line for path in manifests for line in check_manifest(path)]
    print("\n".join(found), end="\n" if found else "")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
