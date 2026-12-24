"""Run a RAM program in an ARM emulator with a model of the LED chips and inputs.

Needs unicorn. Usage: emulate.py screen | inputs
Time is simulated from register accesses, so speeds are not those of the box.
"""
import struct, sys
from pathlib import Path

from unicorn import UC_ARCH_ARM, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE, UC_MODE_ARM, Uc
from unicorn.arm_const import *

CLOCK, DATA, TIMER = [6, 49, 38], [50, 48, 1], 0x400018
regs = {a: 0xFFFFFFFF for a in (0x400074, 0x400108, 0x40007C, 0x400084)} | {0x400080: 0, 0x400088: 0, TIMER: 0}
now, deadline, scenes, errors = 0.0, 0.0, [], []

# The inputs: 4.1 V, 25 C, plugged in, and buttons pressed from one second to another.
BATTERY, THERMISTOR = 933, 512
PRESSED_HIGH = {20: True, 2: True, 0: False, 15: False, 16: False}
SCRIPT = [(3.0, 3.2, 16), (5.0, 5.3, 0), (7.0, 8.0, 20), (9.0, 9.1, 15), (11.0, 11.2, 2), (13.0, 13.2, 16), (15.0, 15.01, 0)]
regs |= {a: 0 for a in (0x400008, 0x400064, 0x400070, 0x400094, 0x400098, 0x40009C, 0x4000BC)}


def inputs(address):
    if address == 0x400098: return 1 << 23
    held = {b for start, end, b in SCRIPT if start * 1e6 <= now < end * 1e6}
    pins = [20] if address == 0x40009C else [2, 0, 15, 16]
    return sum(1 << b for b in pins if (b in held) == PRESSED_HIGH[b])


def convert():
    """The result only comes with the input selected and the converter powered."""
    ready = regs[0x400008] & 8 and not regs[0x400094] & 1
    values = {0x142: BATTERY << 10, 0x20: THERMISTOR}
    if not ready or regs[0x400094] not in values: errors.append(f"conversion started with {regs[0x400094]:#x}")
    regs[0x400070] = 1 << 30 | values.get(regs[0x400094], 0)



class Chip:
    def __init__(self): self.clock = self.data = 1; self.bits, self.message, self.memory, self.control, self.levels = [], [], [0] * 16, 0, []


chips = [Chip() for _ in CLOCK]


def pin(p): return regs[0x400080 if p < 32 else 0x400088] >> (p % 32) & 1


def lines_changed():
    for i, c in enumerate(chips):
        clock, data = pin(CLOCK[i]), pin(DATA[i])
        if clock and c.clock and data != c.data:
            m, c.message, c.bits = c.message, [], []
            if data and m:
                if m[0] == 0xC0:
                    if len(m) != 16: errors.append(f"frame of {len(m)} bytes")
                    c.memory[: len(m) - 1] = m[1:]
                    if i == 1: scenes.append((now, tuple(tuple(x.memory) for x in chips), pin(41)))
                elif m[0] != 0x40: c.control = m[0]; c.levels.append(m[0])
                if len(m) not in (1, 16): errors.append(f"message of {len(m)} bytes")
        elif clock and not c.clock:
            c.bits.append(data)
            if len(c.bits) == 8: c.message.append(sum(b << n for n, b in enumerate(c.bits))); c.bits = []
        c.clock, c.data = clock, data


def on_read(uc, access, address, size, value, _):
    global now
    if address not in regs: errors.append(f"read of {address:#x}")
    v = regs.get(address, 0)
    if address in (0x400098, 0x40009C, 0x4000BC): v = inputs(address)
    if address == TIMER:
        now += 250
        v = v & ~(1 << 29) | (now >= deadline) << 29
    uc.mem_write(address, struct.pack("<I", v))


def on_write(uc, access, address, size, value, _):
    global now, deadline
    value &= 0xFFFFFFFF
    if address not in regs: errors.append(f"write to {address:#x}")
    regs[address] = value
    now += 4
    if address == TIMER and value >> 26 & 3: deadline = now + (value & 0x3FFFFFF) / 26
    if address in (0x400080, 0x400088): lines_changed()
    if address == 0x400064: convert()
    if address in (0x400098, 0x40009C, 0x4000BC): errors.append(f"write to {address:#x}")


mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
mu.ctl_set_cpu_model(UC_CPU_ARM_926)
for base, size in ((0x800000, 0x28000), (0x400000, 0x1000), (0, 0x1000)): mu.mem_map(base, size)
mu.mem_write(0x80C000, (Path(__file__).parent.parent / f"firmware/target/{sys.argv[1]}.bin").read_bytes())
mu.hook_add(UC_HOOK_MEM_READ, on_read, begin=0x400000, end=0x400FFF)
mu.hook_add(UC_HOOK_MEM_WRITE, on_write, begin=0x400000, end=0x400FFF)
mu.reg_write(UC_ARM_REG_SP, 0x826C00)
mu.reg_write(UC_ARM_REG_LR, 0x100)
mu.emu_start(0x80C000, 0x100)


def draw(memory):
    for y in range(10):
        leds = [10 * y + 9 - x for x in range(10)]
        print("   ", "".join(".RGYBMCW"[sum((memory[i // 40][i % 40 // 8 * 3 + k] >> i % 8 & 1) << k for k in range(3))] for i in leds))


kept = [s for i, s in enumerate(scenes) if i == 0 or s[1] != scenes[i - 1][1]]
print(f"returned after {now / 1e6:.1f} s, {len(scenes)} frames sent, {len(kept)} changes, controls {[hex(c.control) for c in chips]}")
if pin(41): errors.append("main power left on")
if any(c.levels != chips[0].levels for c in chips): errors.append("chips given different levels")
print("levels", " ".join(f"{x:02x}" for x in chips[0].levels[:18]), f"... {len(chips[0].levels)} in all")
if sys.argv[1] == "inputs":
    report = bytes(mu.mem_read(0x80FF00, 256))
    values = struct.unpack_from("<9I", report)
    print("report", values, list(report[36 : 36 + values[8]]))
    # The last press of the script is a bounce: too short to count.
    if list(report[36 : 36 + values[8]]) != [b for _, _, b in SCRIPT[:-1]]: errors.append("wrong presses")
    if values[:8] != (1650, 1650, 1650, 4100, 4100, 4100, 1, 0): errors.append("wrong measures")
for t, memory, power in kept[:8]: print(f"at {t / 1e6:.2f} s, main power {power}"); draw(memory)
if errors: sys.exit(f"errors: {sorted(set(errors))[:5]}")
