"""Draw the screens of the firmware, from the firmware's own code, into docs/images.

    .venv/bin/pip install pillow; .venv/bin/python tools/gallery.py
"""
import subprocess, sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).parent.parent
OUT = ROOT / "docs/images"
COLORS = ["#17181c", "#ff4338", "#2fe06a", "#ffc928", "#3f6bff", "#ff4fd0", "#35dcf2", "#fbfbff"]
CASE, LABEL = "#0b0c0e", "#9aa0aa"
VIEWS = ["clock", "song", "names", "music", "pulse", "fire", "party", "rain", "temperature", "forest", "rainbow", "sunrise"]
MENU = ["brightness", "sound", "lamp", "sleep", "alarm", "clock", "unit"]
OTHERS = ["volume", "battery", "bass-boost", "pairing", "paired", "cable", "play", "pause", "next"]
CALLS = ["call-in", "in-call", "call-muted"]


def screens():
    """{name: [picture]}"""
    found = {}
    for features in ("", "calls"):
        done = subprocess.run(["cargo", "run", "-q", "-p", "product", "--example", "gallery", "--features", features],
                              cwd=ROOT / "firmware", capture_output=True, text=True, check=True)
        new = {}
        for line in done.stdout.splitlines():
            name, _, *rows = line.split()
            new.setdefault(name, []).append(rows)
        found = new | found
    return found


def draw(image, rows, left, top, dot):
    pen = ImageDraw.Draw(image)
    side = 10 * dot + 2 * dot
    pen.rounded_rectangle((left, top, left + side, top + side), dot, CASE)
    for y, row in enumerate(rows):
        for x, value in enumerate(row):
            at = left + dot + x * dot + dot * 0.12, top + dot + y * dot + dot * 0.12
            pen.rounded_rectangle((*at, at[0] + dot * 0.76, at[1] + dot * 0.76), dot * 0.2, COLORS[int(value)])


def sheet(cells, columns, dot):
    """One image of several screens with their names. Drawn twice as large, then reduced."""
    big, gap = dot * 2, dot * 2
    side, text = 12 * big, 3 * big
    rows = -(-len(cells) // columns)
    image = Image.new("RGB", (columns * (side + gap) - gap, rows * (side + text)), "#ffffff")
    pen, font = ImageDraw.Draw(image), ImageFont.load_default(big * 1.5)
    for i, (name, picture) in enumerate(cells):
        left, top = i % columns * (side + gap), i // columns * (side + text)
        draw(image, picture, left, top, big)
        pen.text((left + side / 2, top + side + big * 1.4), name, LABEL, font, "mm")
    return image.resize((image.width // 2, image.height // 2), Image.LANCZOS)


def main():
    OUT.mkdir(exist_ok=True)
    found = screens()
    frames = []
    for i in range(50):
        cells = [(name, found[name][min(i * 2, 99) if len(found[name]) == 100 else i % len(found[name])]) for name in VIEWS]
        frames.append(sheet(cells, 6, 8))
    palette = frames[10].quantize(48)
    frames = [frame.quantize(palette=palette, dither=Image.Dither.NONE) for frame in frames]
    frames[0].save(OUT / "views.gif", save_all=True, append_images=frames[1:], duration=80, loop=0, optimize=True)
    settings = {"brightness": "0", "sound": "0", "lamp": "0", "sleep": "0", "alarm": "1", "clock": "0", "unit": "0"}
    cells = [(name, found[f"menu-{name}"][0]) for name in MENU]
    cells += [("", found[f"set-{name}-{field}"][0]) for name, field in settings.items()]
    sheet(cells, 7, 8).save(OUT / "menu.png")
    sheet([(name, found[name][0]) for name in OTHERS], 9, 8).save(OUT / "notices.png")
    sheet([(name.replace("call-in", "ringing"), found[name][0]) for name in CALLS], 3, 8).save(OUT / "calls.png")
    if "--all" in sys.argv:  # to look at each of them
        cells = [(name, pictures[len(pictures) // 3]) for name, pictures in found.items()]
        sheet(cells, 8, 8).save(OUT / "all.png")


main()
