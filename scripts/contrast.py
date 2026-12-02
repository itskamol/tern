#!/usr/bin/env python3
"""The contrast ratio of a text colour on its ground, worked out as crates/tern/src/theme.rs
does (linear, rel_luminance, contrast_ratio, flatten, and rgb_u32's rounding), so a figure in a
ticket, a review or a document is the app's figure and not arithmetic done by hand.

  scripts/contrast.py <text> <ground> [--over <colour>@<alpha> ...]
  scripts/contrast.py --self-test

Colours accept #rrggbb, rrggbb, or 0xRRGGBB. <text> may carry @<alpha>. Each --over composites
a colour at that alpha over the ground in the order given (per channel, in sRGB); <text>, when
translucent, is composited over the result before the ratio is computed. The line printed has
the ratio, the two colours as drawn, and whether it holds 3:1 (a mark), 4.5:1 (text) and 7:1
(main text on the window).

The app keeps a flattened colour as HSL in f32 before it rounds, so a channel can differ from
this script's by one step and the ratio by a hundredth.
"""

from __future__ import annotations

import argparse
import math
import re
import sys

HEX_RE = re.compile(r"^(?:#|0[xX])?([0-9a-fA-F]{6})$")


def parse_hex(spec: str) -> tuple[float, float, float]:
    m = HEX_RE.match(spec.strip())
    if not m:
        raise ValueError(f"invalid colour '{spec}' (expected #rrggbb, rrggbb, or 0xRRGGBB)")
    val = int(m.group(1), 16)
    return ((val >> 16) / 255.0, ((val >> 8) & 0xFF) / 255.0, (val & 0xFF) / 255.0)


def parse_alpha(spec: str) -> float:
    try:
        alpha = float(spec)
    except ValueError as exc:
        raise ValueError(f"invalid alpha '{spec}'") from exc
    if not (0.0 <= alpha <= 1.0) or math.isnan(alpha):
        raise ValueError(f"alpha out of range [0, 1]: {spec}")
    return alpha


def parse_color_with_optional_alpha(spec: str) -> tuple[tuple[float, float, float], float]:
    if "@" in spec:
        col, a = spec.split("@", 1)
        return parse_hex(col), parse_alpha(a)
    return parse_hex(spec), 1.0


def parse_layer(spec: str) -> tuple[tuple[float, float, float], float]:
    if "@" not in spec:
        raise ValueError(f"layer '{spec}' must have @<alpha>")
    col, a = spec.split("@", 1)
    return parse_hex(col), parse_alpha(a)


def flatten(
    fg: tuple[float, float, float], alpha: float, bg: tuple[float, float, float]
) -> tuple[float, float, float]:
    inv = 1.0 - alpha
    return (
        fg[0] * alpha + bg[0] * inv,
        fg[1] * alpha + bg[1] * inv,
        fg[2] * alpha + bg[2] * inv,
    )


def rgb_u32(rgb: tuple[float, float, float]) -> int:
    # Matches Rust's `(v * 255.0).round().clamp(0.0, 255.0) as u32` (half away from zero).
    def ch(v: float) -> int:
        return int(math.floor(max(0.0, min(1.0, v)) * 255.0 + 0.5))

    return (ch(rgb[0]) << 16) | (ch(rgb[1]) << 8) | ch(rgb[2])


def linear(c: int) -> float:
    v = c / 255.0
    if v <= 0.04045:
        return v / 12.92
    return ((v + 0.055) / 1.055) ** 2.4


def rel_luminance(rgb: int) -> float:
    r, g, b = (rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF
    return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)


def contrast_ratio(a_rgb: int, b_rgb: int) -> float:
    a, b = rel_luminance(a_rgb), rel_luminance(b_rgb)
    hi, lo = (a, b) if a > b else (b, a)
    return (hi + 0.05) / (lo + 0.05)


def evaluate(
    text_spec: str, ground_spec: str, over_specs: list[str]
) -> tuple[float, int, int]:
    fg_rgb, fg_alpha = parse_color_with_optional_alpha(text_spec)
    surface = parse_hex(ground_spec)
    for layer in over_specs:
        layer_rgb, layer_alpha = parse_layer(layer)
        surface = flatten(layer_rgb, layer_alpha, surface)
    drawn = flatten(fg_rgb, fg_alpha, surface) if fg_alpha < 1.0 else fg_rgb
    fg_u32 = rgb_u32(drawn)
    bg_u32 = rgb_u32(surface)
    return contrast_ratio(fg_u32, bg_u32), fg_u32, bg_u32


def format_result(ratio: float, fg_u32: int, bg_u32: int) -> str:
    mark = "pass" if ratio >= 3.0 else "fail"
    text = "pass" if ratio >= 4.5 else "fail"
    main = "pass" if ratio >= 7.0 else "fail"
    return (
        f"{ratio:.2f}:1  #{fg_u32:06x} on #{bg_u32:06x}"
        f"  3:1 {mark}  4.5:1 {text}  7:1 {main}"
    )


def self_test() -> None:
    def check(label: str, cond: bool, detail: str = "") -> None:
        if not cond:
            sys.exit(f"contrast.py --self-test failed: {label}" + (f" ({detail})" if detail else ""))

    # Black on white is 21.00.
    r, fg, bg = evaluate("#000000", "#ffffff", [])
    check("black on white", f"{r:.2f}" == "21.00" and fg == 0x000000 and bg == 0xFFFFFF, f"{r:.4f}")

    # A colour on itself is 1.00 (also exercises bare hex and 0x prefix).
    r, fg, bg = evaluate("5b43e8", "0x5B43E8", [])
    check("colour on itself", f"{r:.2f}" == "1.00" and fg == bg == 0x5B43E8, f"{r:.4f}")

    # Hand-worked --over case:
    #   ground = #ffffff (1.0, 1.0, 1.0)
    #   --over #000000@0.5 -> (0.5, 0.5, 0.5)
    #   --over #000000@0.5 -> (0.25, 0.25, 0.25) -> 0.25 * 255 = 63.75 -> rounds to 64 (#404040)
    #   text   = #ffffff@0.5 over (0.25, 0.25, 0.25) -> (0.625, 0.625, 0.625)
    #            -> 0.625 * 255 = 159.375 -> rounds to 159 (#9f9f9f)
    #   linear(64)  = ((64/255 + 0.055)/1.055)^2.4 = 0.05126946...
    #   linear(159) = ((159/255 + 0.055)/1.055)^2.4 = 0.34670407...
    #   ratio = (0.34670407 + 0.05) / (0.05126946 + 0.05) = 3.9173... -> 3.92
    r, fg, bg = evaluate("#ffffff@0.5", "#ffffff", ["#000000@0.5", "#000000@0.5"])
    check(
        "hand-worked --over",
        fg == 0x9F9F9F and bg == 0x404040 and f"{r:.2f}" == "3.92",
        f"{r:.4f} #{fg:06x} on #{bg:06x}",
    )

    # Pairs from crates/tern/src/theme.rs::tests::text_is_readable_on_its_surfaces_in_both_appearances:
    # Zeron Dark text (#e8e8ea) on shell (#0d0d0d) >= 7.0; Zeron Light muted (#62626a) on shell (#f3f3f5) >= 4.5.
    r, _, _ = evaluate("#e8e8ea", "#0d0d0d", [])
    check("theme.rs text_is_readable (dark text on shell >= 7.0)", r >= 7.0, f"{r:.2f}")
    r, _, _ = evaluate("#62626a", "#f3f3f5", [])
    check("theme.rs text_is_readable (light muted on shell >= 4.5)", r >= 4.5, f"{r:.2f}")

    # Pair from crates/tern/src/theme.rs::tests::increase_contrast_edges_keep_three_to_one_on_the_shell:
    # Dark border is #ffffff@0.40 under Increase contrast (>= 3.0) and #ffffff@0.08 by default (< 1.5).
    r_strong, _, _ = evaluate("#ffffff@0.40", "#0d0d0d", [])
    r_base, _, _ = evaluate("#ffffff@0.08", "#0d0d0d", [])
    check(
        "theme.rs increase_contrast_edges (>= 3.0 strong, < 1.5 default)",
        r_strong >= 3.0 and r_base < 1.5,
        f"strong={r_strong:.2f} base={r_base:.2f}",
    )

    # Two layers under a text: a danger red (#b1282a) on the light shell (#f3f3f5) under ink
    # (#1a1a1a) at 0.045 and then at 0.09 comes to 4.53.
    r, _, _ = evaluate("#b1282a", "#f3f3f5", ["#1a1a1a@0.045", "#1a1a1a@0.09"])
    check("a text over two layers of ink (4.53)", abs(r - 4.53) <= 0.03 and r >= 4.5, f"{r:.2f}")

    print("contrast.py: self-test ok")


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        prog="contrast.py",
        description="WCAG contrast ratio matching crates/tern/src/theme.rs.",
    )
    parser.add_argument("text", nargs="?", help="Foreground colour (#rrggbb[@alpha])")
    parser.add_argument("ground", nargs="?", help="Opaque ground colour (#rrggbb)")
    parser.add_argument(
        "--over",
        action="append",
        nargs="+",
        default=[],
        metavar="COLOUR@ALPHA",
        help="Translucent layer(s) composited over ground in order",
    )
    parser.add_argument("--self-test", action="store_true", help="Run built-in checks")
    args = parser.parse_args(argv)

    if args.self_test:
        self_test()
        return 0

    if not args.text or not args.ground:
        parser.error("requires <text> <ground> (or --self-test)")

    overs = [item for group in args.over for item in group]
    try:
        ratio, fg_u32, bg_u32 = evaluate(args.text, args.ground, overs)
    except ValueError as exc:
        print(f"contrast.py: {exc}", file=sys.stderr)
        return 2

    print(format_result(ratio, fg_u32, bg_u32))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
