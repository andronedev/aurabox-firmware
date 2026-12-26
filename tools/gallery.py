"""Draw the screens of the firmware, from the firmware's own code, into docs/images.

    .venv/bin/pip install pillow; .venv/bin/python tools/gallery.py
"""
import subprocess, sys
from pathlib import Path

from PIL import Image, ImageChops, ImageColor, ImageDraw, ImageEnhance, ImageFilter, ImageFont

ROOT = Path(__file__).parent.parent
OUT = ROOT / "docs/images"
COLORS = ["#1b1c21", "#ff4338", "#2fe06a", "#ffc928", "#3f6bff", "#ff4fd0", "#35dcf2", "#fbfbff"]
BOARD, CASE, EDGE, LABEL, TITLE = "#111217", "#060709", "#2b2d35", "#9aa0aa", "#f4f5f7"
VIEWS = ["clock", "song", "names", "music", "pulse", "fire", "party", "rain", "temperature", "forest", "rainbow", "sunrise"]
MENU = ["brightness", "sound", "lamp", "sleep", "alarm", "clock", "unit"]
OTHERS = ["volume", "battery", "bass-boost", "pairing", "paired", "cable", "play", "pause", "next"]
HERO = {
    "music": ("Music", "Ten octaves, each on its own scale"),
    "pulse": ("Pulse", "A white ring on every beat"),
    "fire": ("Fire", "Flames as high as the notes"),
    "song": ("Song", "The title goes by, then the time"),
    "party": ("Party", "One step on each beat"),
    "clock": ("Clock", "Hours over minutes"),
    "menu": ("Menu", "Every setting, without an application"),
    "alarm": ("Alarm", "A minute of sunrise, then it rings"),
}
CALLS = ["call-in", "in-call", "call-muted"]

LIT = [(0, 0, 0), *(ImageColor.getrgb(color) for color in COLORS[1:])]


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
    """The front of the box, 12 dots wide. The lights shine a little on what surrounds them."""
    side = 12 * dot
    front = Image.new("RGB", (side + 1, side + 1), BOARD)
    pen = ImageDraw.Draw(front)
    pen.rounded_rectangle((0, 0, side, side), dot, CASE, EDGE, max(dot // 12, 1))

    def lights(are_lit):
        for y, row in enumerate(rows):
            for x, value in enumerate(row):
                at = dot + x * dot + dot * 0.1, dot + y * dot + dot * 0.1
                if (value != "0") == are_lit:
                    pen.rounded_rectangle((*at, at[0] + dot * 0.8, at[1] + dot * 0.8), dot * 0.2, COLORS[int(value)])

    lights(False)
    light = Image.new("RGB", (12, 12))
    for y, row in enumerate(rows):
        for x, value in enumerate(row):
            light.putpixel((x + 1, y + 1), LIT[int(value)])
    light = light.resize((side, side), Image.NEAREST).filter(ImageFilter.GaussianBlur(dot * 0.7))
    front.paste(ImageChops.add(front.crop((0, 0, side, side)), ImageEnhance.Brightness(light).enhance(0.25)), (0, 0))
    lights(True)
    mask = Image.new("L", front.size)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, side, side), dot, 255)
    image.paste(front, (left, top), mask)


def sheet(cells, columns, dot):
    """One image of several screens with their names. Drawn twice as large, then reduced."""
    big, gap = dot * 2, dot * 2
    side, edge = 12 * big, 2 * big
    heights = [side + (3 * big if any(name for name, _ in cells[i:i + columns]) else gap) for i in range(0, len(cells), columns)]
    size = 2 * edge + columns * (side + gap) - gap, 2 * edge + sum(heights) - big
    image = Image.new("RGB", size, BOARD)
    pen, font = ImageDraw.Draw(image), ImageFont.load_default(big * 1.5)
    for i, (name, picture) in enumerate(cells):
        left, top = edge + i % columns * (side + gap), edge + sum(heights[:i // columns])
        draw(image, picture, left, top, big)
        pen.text((left + side / 2, top + side + big * 1.4), name, LABEL, font, "mm")
    return image.resize((image.width // 2, image.height // 2), Image.LANCZOS)


def hero(found):
    """The box going from view to view, with a word on each."""
    dot, width = 48, 1680
    side = 12 * dot
    height = side + 2 * dot
    title, text = ImageFont.load_default(112), ImageFont.load_default(42)
    frames = []
    for at, (name, words) in enumerate(HERO.items()):
        board = Image.new("RGB", (width, height), BOARD)
        pen, left = ImageDraw.Draw(board), side + 3 * dot
        pen.text((left, height / 2 - 46), words[0], TITLE, title, "lm")
        pen.text((left + 4, height / 2 + 50), words[1], LABEL, text, "lm")
        for i in range(len(HERO)):
            x = left + 4 + 34 * i
            pen.ellipse((x, height - 2 * dot, x + 14, height - 2 * dot + 14), TITLE if i == at else EDGE)
        for rows in found[f"hero-{name}"]:
            frame = board.copy()
            draw(frame, rows, dot, dot, dot)
            frames.append(frame.resize((width // 2, height // 2), Image.LANCZOS))
    return frames


def save(frames, name, colors, ms):
    """The same colours for all: no flicker, and only what moves is written."""
    some = frames[::max(len(frames) // 24, 1)]
    strip = Image.new("RGB", (some[0].width, some[0].height * len(some)))
    for i, frame in enumerate(some):
        strip.paste(frame, (0, i * frame.height))
    exact = [ImageColor.getrgb(color) for color in COLORS + [BOARD, CASE, EDGE, LABEL, TITLE]]
    others = strip.quantize(colors - len(exact), Image.Quantize.MEDIANCUT).getpalette()[:3 * (colors - len(exact))]
    palette = Image.new("P", (1, 1))
    palette.putpalette([part for color in exact for part in color] + others)
    frames = [frame.quantize(palette=palette, dither=Image.Dither.NONE) for frame in frames]
    frames[0].save(OUT / name, save_all=True, append_images=frames[1:], duration=ms, loop=0, optimize=True)


def main():
    OUT.mkdir(exist_ok=True)
    found = screens()
    frames = []
    for i in range(50):
        cells = [(name, found[name][min(i * 2, 99) if len(found[name]) == 100 else i % len(found[name])]) for name in VIEWS]
        frames.append(sheet(cells, 6, 8))
    save(frames, "views.gif", 96, 80)
    save(hero(found), "hero.gif", 128, 40)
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
