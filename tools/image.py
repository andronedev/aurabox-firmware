"""What our firmware puts in the flash, as blocks of 4 KB.

| Block | Content |
|---|---|
| 0x083000 | of the original application: 8 bytes changed at the hook, 104 at the stub |
| 0x1D0000 | `check.c`, then `load.s` with the length and the sum of the program |
| 0x1D1000 | the program, up to 0x1FE000 |
| 0x1FE000 | two blocks for the settings, which the program writes itself |

Everything else stays as it was sold: the boot code, the test of the buttons that brings
USB boot, the settings of the original.
"""
import struct
from pathlib import Path

BUILT = Path(__file__).parent.parent / "firmware/target"
BLOCK, SIZE = 0x1000, 0x400000
PATCHED = 0x083000
START, PROGRAM, SETTINGS, END = 0x1D0000, 0x1D1000, 0x1FE000, 0x200000
APPLICATION = 0x829000 - 0x10200  # address in memory less address in the flash
HOOK, STUB = 0x89C4CC - APPLICATION, 0x89CCA0 - APPLICATION
HOOK_WAS = bytes.fromhex("f8b5484f051c3968")
STUB_WAS = b"Utl_UStrFnd(): strMain\0\0Utl_UStrFnd(): strSub\0"
LOAD = 0x200


def add(data):
    """The sum of `check.c` and `load.s`."""
    total = 0
    for (word,) in struct.iter_unpack("<I", data):
        total = ((total << 1 | total >> 31) + word) & 0xFFFFFFFF
    return total


def patched(original):
    """The one block of the original that changes, from the backup."""
    block = bytearray(original[PATCHED:PATCHED + BLOCK])
    for place, new, was in ((HOOK, "hook", HOOK_WAS), (STUB, "stub", STUB_WAS)):
        new, at = (BUILT / f"start/{new}.bin").read_bytes(), place - PATCHED
        if not block[at:].startswith(was):
            raise RuntimeError(f"the backup is not the firmware that was studied, at {place:#x}")
        block[at:at + len(new)] = new
    return bytes(block)


def name(has_calls):
    """With phone calls, and so a microphone, or without."""
    return "speaker-calls.bin" if has_calls else "speaker.bin"


def ours(has_calls=False):
    """The blocks outside of the original: {address: 4096 bytes}."""
    program = (BUILT / name(has_calls)).read_bytes()
    program += b"\0" * (-len(program) % 4)
    check, load = ((BUILT / f"start/{name}.bin").read_bytes() for name in ("check", "load"))
    load = load[:-8] + struct.pack("<2I", len(program), add(program))
    load += struct.pack("<I", add(load))
    if len(check) > LOAD or len(load) != 320 or PROGRAM + len(program) > SETTINGS:
        raise RuntimeError("the program does not fit in its place")
    data = (check.ljust(LOAD, b"\xff") + load).ljust(BLOCK, b"\xff") + program
    # Up to the settings, so that nothing is left of a longer version.
    data = data.ljust(SETTINGS - START, b"\xff")
    return {START + at: data[at:at + BLOCK] for at in range(0, len(data), BLOCK)}


def installed(original, has_calls=False):
    """The whole flash once installed."""
    flash = bytearray(original)
    for address, block in {**ours(has_calls), PATCHED: patched(original)}.items():
        flash[address:address + BLOCK] = block
    return bytes(flash)
