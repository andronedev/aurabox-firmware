"""Draws docs/images/sound.svg from the measurements: python3 tools/measure/plot.py

Ours was measured on the box. The original is the box measured without any filter, plus what the
equaliser read in the original firmware does at the same volume: computed, not measured.
"""
import pathlib

import numpy as np

import acoustics as ac

ROOT = pathlib.Path(__file__).parent.parent.parent
KEPT, OUT = ROOT / "dumps/measure", ROOT / "docs/images/sound.svg"
# Steps 8 to 11 of the volume, docs/audio.md.
ORIGINAL = [("high_pass", 80, 0, 1.2), ("low_shelf", 250, 2.4, 4.0), ("low_shelf", 300, 2.5, 1.2),
            ("high_shelf", 16_000, 0.2, 1.2), ("high_shelf", 20_000, 2.0, 1.2)]
SMOOTH = 0.33
SURFACE, INK, SOFT, GRID = "#ffffff", "#191919", "#666666", "#e6e6e6"
ORIGINAL_COLOR, OURS_COLOR = "#f47230", "#257de0"
DARK = {SURFACE: "#111217", INK: "#f4f5f7", SOFT: "#9aa0aa", GRID: "#2b2d35", OURS_COLOR: "#4c9bf5"}
WIDTH, HEIGHT, LEFT, RIGHT, TOP, BOTTOM = 860, 430, 58, 24, 92, 46
LOW, HIGH, FLOOR, CEILING = 63, 14_000, -30, 10


def curves():
    rounds = [np.load(KEPT / f"round{i}.npz") for i in (2, 3, 4)]
    f = rounds[0]["frequencies"]
    goal = ac.goal(f)
    ours = np.mean([r["off"] for r in rounds], axis=0) + goal
    bare = np.load(KEPT / "bare.npz")["levels"].mean(0)
    original = bare + sum(ac.gain(ac.design(*band), f) for band in ORIGINAL)
    return f, goal, ac.smooth(ac.level_out(original, f), f, SMOOTH), ours


def x(hertz):
    return LEFT + (WIDTH - LEFT - RIGHT) * np.log(hertz / LOW) / np.log(HIGH / LOW)


def y(level):
    return TOP + (HEIGHT - TOP - BOTTOM) * (CEILING - level) / (CEILING - FLOOR)


def line(f, levels, style):
    kept = (f >= LOW) & (f <= HIGH) & (levels >= FLOOR)
    points = " ".join(f"{x(a):.1f},{y(b):.1f}" for a, b in zip(f[kept], levels[kept]))
    return f'<polyline points="{points}" fill="none" stroke-linejoin="round" stroke-linecap="round" {style}/>'


def text(left, top, words, size=12, color=SOFT, anchor="start", weight=400):
    return f'<text x="{left:.1f}" y="{top:.1f}" font-size="{size}" fill="{color}" text-anchor="{anchor}" font-weight="{weight}">{words}</text>'


def main():
    f, goal, original, ours = curves()
    heard = (f > 110) & (f < 8_000)
    for name, levels in (("original", original), ("ours", ours)):
        off = np.abs(levels - goal)[heard]
        print(f"{name}: {off.mean():.1f} dB from the goal on average, {off.max():.1f} at most, 110 Hz to 8 kHz")
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDTH} {HEIGHT}" font-family="system-ui, -apple-system, Segoe UI, sans-serif">',
           "<title>Level of each note, original firmware and ours</title>",
           f'<rect width="{WIDTH}" height="{HEIGHT}" rx="10" fill="{SURFACE}"/>',
           text(LEFT, 30, "How loud each note comes out of the box", 16, INK, weight=600)]
    left = LEFT
    for words, color, dash, width in (("our normal sound, measured", OURS_COLOR, "", 190), ("original firmware, computed", ORIGINAL_COLOR, "", 190),
                                      ("goal", SOFT, ' stroke-dasharray="6 4"', 60)):
        out.append(f'<path d="M{left} 54h22" stroke="{color}" stroke-width="2"{dash}/>' + text(left + 30, 58, words))
        left += width + 34
    for level in range(FLOOR, CEILING + 1, 10):
        out.append(f'<path d="M{LEFT} {y(level):.1f}H{WIDTH - RIGHT}" stroke="{GRID}"/>' + text(LEFT - 10, y(level) + 4, f"{level:+d}" if level else "0", anchor="end"))
    out.append(text(LEFT - 10, TOP - 14, "dB", anchor="end"))
    for hertz, words in ((63, "63 Hz"), (125, "125"), (250, "250"), (500, "500"), (1_000, "1 kHz"), (2_000, "2"), (4_000, "4"), (8_000, "8")):
        out.append(text(x(hertz), HEIGHT - BOTTOM + 22, words, anchor="middle"))
    out += [line(f, goal, f'stroke="{SOFT}" stroke-width="1.5" stroke-dasharray="6 4"'),
            line(f, original, f'stroke="{ORIGINAL_COLOR}" stroke-width="2"'), line(f, ours, f'stroke="{OURS_COLOR}" stroke-width="2"')]
    for hertz, levels, color, right, down, anchor in ((10_000, original, ORIGINAL_COLOR, -12, 16, "end"), (10_000, ours, OURS_COLOR, 0, -50, "middle")):
        level = float(np.interp(np.log(hertz), np.log(f), levels))
        out.append(f'<circle cx="{x(hertz):.1f}" cy="{y(level):.1f}" r="4.5" fill="{color}" stroke="{SURFACE}" stroke-width="2"/>'
                   + text(x(hertz) + right, y(level) + down, f"{level:.0f} dB at 10 kHz", color=INK, anchor=anchor))
    drawn = "\n".join([*out, "</svg>"]) + "\n"
    OUT.write_text(drawn)
    for light, dark in DARK.items():
        drawn = drawn.replace(light, dark)
    OUT.with_name("sound-dark.svg").write_text(drawn)


main()
