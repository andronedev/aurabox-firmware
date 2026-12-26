"""The functions that take the most stack: stack_frames.py [screen | inputs | speaker]"""
import collections, re, shutil, struct, subprocess, sys
from pathlib import Path

BUILT = Path(__file__).parent.parent / "firmware/target/armv5te-none-eabi/release"
OBJDUMP = shutil.which("llvm-objdump") or "/opt/homebrew/opt/llvm/bin/llvm-objdump"


def frames(program):
    listing = subprocess.run([OBJDUMP, "-d", "-C", "--no-show-raw-insn", BUILT / program], capture_output=True, text=True, check=True)
    sizes, name, values = collections.Counter(), None, {}
    image = (BUILT.parent.parent / f"{program}.bin").read_bytes()
    base = int(re.search(r"^([0-9a-f]+) <", listing.stdout, re.M)[1], 16)
    for line in listing.stdout.splitlines():
        if start := re.match(r"[0-9a-f]+ <(.*)>:", line):
            name = name if start[1].startswith("$") else start[1]
        elif taken := re.search(r"\tsub\tsp, (?:sp, )?#(0x[0-9a-f]+|\d+)", line):
            sizes[name] += int(taken[1], 0)
        elif loaded := re.search(r"\tldr\t(r\d+), \[pc.*@ 0x([0-9a-f]+)", line):
            values[loaded[1]] = struct.unpack_from("<i", image, int(loaded[2], 16) - base)[0]
        elif (moved := re.search(r"\tadd\tsp, (r\d+)", line)) and values.get(moved[1], 0) < 0:
            sizes[name] -= values[moved[1]]
    return sizes


for name, size in frames(sys.argv[1] if len(sys.argv) > 1 else "speaker").most_common(16):
    print(f"{size:5} {name[:110]}")
