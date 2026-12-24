"""Run a small RAM program in the emulated box: emulate.py screen | inputs. Needs unicorn."""
import struct, sys
from pathlib import Path

from chip import Chip, draw

PROGRAM = Path(__file__).parent.parent / f"firmware/target/{sys.argv[1]}.bin"
# Buttons pressed from one second to another. The last one is a bounce: too short to count.
SCRIPT = [(3.0, 3.2, 16), (5.0, 5.3, 0), (7.0, 8.0, 20), (9.0, 9.1, 15), (11.0, 11.2, 2), (13.0, 13.2, 16), (15.0, 15.01, 0)]

chip = Chip(PROGRAM.read_bytes(), 0x80C000, 0x80C000)
while not chip.finished and chip.now < 60e6:
    chip.held = {b for start, end, b in SCRIPT if start * 1e6 <= chip.now < end * 1e6}
    chip.run(2_000)
print(f"returned after {chip.now / 1e6:.1f} s, {len(chip.scenes)} different pictures")
for t, picture in chip.scenes[:8]: print(f"at {t / 1e6:.2f} s"); print(draw(picture))
if not chip.finished: chip.wrong("did not return")
if chip.pin(41): chip.wrong("main power left on")
if chip.is_lit(): chip.wrong("screen left on")
if sys.argv[1] == "inputs":
    report = bytes(chip.mu.mem_read(0x80FF00, 256))
    values = struct.unpack_from("<9I", report)
    presses = list(report[36:36 + values[8]])
    print("report", values, presses)
    if presses != [b for _, _, b in SCRIPT[:-1]]: chip.wrong("wrong presses")
    if [round(v, -1) for v in values[:6]] != [1650] * 3 + [4100] * 3 or values[6:8] != (1, 0): chip.wrong("wrong measures")
if chip.errors: sys.exit("\n".join(["errors:", *chip.errors[:8]]))
