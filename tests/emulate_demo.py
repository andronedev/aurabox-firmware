"""Run ram-demo.bin in an ARM emulator with a model of the LED chips.

Needs unicorn. Usage: emulate_demo.py firmware/target/ram-demo.bin [clock register]
Time is simulated from register accesses, so speeds are not those of the box.
"""
import struct, sys

from unicorn import UC_ARCH_ARM, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE, UC_MODE_ARM, Uc
from unicorn.arm_const import *

CLOCK, DATA, TIMER, SPEED = [6, 49, 38], [50, 48, 1], 0x400018, 0x400004
speed = int(sys.argv[2], 0) if len(sys.argv) > 2 else 0x0802000F
regs = {a: 0xFFFFFFFF for a in (0x400074, 0x400108, 0x40007C, 0x400084)} | {0x400080: 0, 0x400088: 0, TIMER: 0, SPEED: speed}
now, deadline, scenes, errors = 0.0, 0.0, [], []


class Chip:
    def __init__(self): self.clock = self.data = 1; self.bits, self.message, self.memory, self.control = [], [], [0] * 16, 0


chips = [Chip() for _ in CLOCK]


def pin(p): return regs[0x400080 if p < 32 else 0x400088] >> (p % 32) & 1


def lines_changed():
    for i, c in enumerate(chips):
        clock, data = pin(CLOCK[i]), pin(DATA[i])
        if clock and c.clock and data != c.data:
            m, c.message, c.bits = c.message, [], []
            if data and m:
                if m[0] & 0xF0 == 0xC0:
                    if len(m) != 16 and (len(m), m[0]) != (2, 0xC1): errors.append(f"frame of {len(m)} bytes")
                    c.memory[m[0] & 15 : (m[0] & 15) + len(m) - 1] = m[1:]
                    if i == 2: scenes.append((now, tuple(tuple(x.memory) for x in chips), pin(41)))
                elif m[0] != 0x40: c.control = m[0]
                if len(m) not in (1, 2, 16): errors.append(f"message of {len(m)} bytes")
        elif clock and not c.clock:
            c.bits.append(data)
            if len(c.bits) == 8: c.message.append(sum(b << n for n, b in enumerate(c.bits))); c.bits = []
        c.clock, c.data = clock, data


def on_read(uc, access, address, size, value, _):
    global now
    if address not in regs: errors.append(f"read of {address:#x}")
    v = regs.get(address, 0)
    if address == SPEED: regs[address] = v = v & ~(1 << 12)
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


mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
mu.ctl_set_cpu_model(UC_CPU_ARM_926)
for base, size in ((0x800000, 0x28000), (0x400000, 0x1000), (0, 0x1000)): mu.mem_map(base, size)
mu.mem_write(0x80C000, open(sys.argv[1], "rb").read())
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
report = struct.unpack("<5I", mu.mem_read(0x80FFC0, 20))
print("report", hex(report[0]), *report[1:])
if regs[SPEED] != speed or pin(41): errors.append("clock or power not put back")
for t, memory, power in kept[1:5] + kept[-3:]: print(f"at {t / 1e6:.2f} s, main power {power}"); draw(memory)
for a, b in ((3, 12), (13, 22)): print(f"{a}-{b} s:", sum(a * 1e6 < s[0] < b * 1e6 for s in scenes), "messages")
print("colours of the last cycle:", ["".join(".RGYBMCW"[sum((m[2][0 * 3 + k] >> 4 & 1) << k for k in range(3))]) for _, m, _ in scenes[-6:]])
if errors: sys.exit(f"errors: {sorted(set(errors))[:5]}")
