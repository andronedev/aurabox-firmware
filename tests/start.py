"""Start the installed box in an emulator, from the boot code of the original on.

Needs unicorn, capstone and the backup in dumps/. The original runs for real, its memory
map included: only the transfers of its flash controller are done for it.
Usage: start.py [part of a case]
"""
import os, struct, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import capstone
from capstone.arm import ARM_OP_MEM, ARM_REG_PC
from unicorn import (UC_ARCH_ARM, UC_HOOK_CODE, UC_HOOK_INTR, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE, UC_MODE_ARM, Uc)
from unicorn.arm_const import *

ROOT = Path(__file__).parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import image

OURS, ORIGINAL, USB_BOOT = 0x804040, 0x89C4D4, 0xFCC  # where each way ends
HOOK, TRANSFER = 0x89C4CC, 0x804B18
LIGHT, POWER, PINS = 2, 20, {2: True, 20: True, 0: False, 15: False, 16: False}  # pin: level when pressed
LIMIT = 50


class Box:
    def __init__(self, flash, is_plugged=True, held=(POWER,)):
        self.flash, self.is_plugged, self.held = flash, is_plugged, set(held)
        self.regs = {0x400004: 0x0802000F, 0x40000C: 0xFE63}
        self.clock, self.command, self.place, self.reached, self.exception, self.count = {}, [], None, None, None, 0
        mu = self.mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        mu.ctl_set_cpu_model(UC_CPU_ARM_926)
        mu.mem_map(0, 0x8000); mu.mem_map(0x400000, 0x100000)
        mu.mem_map(0x800000, 0x40000)  # and a little more, where the original keeps its table
        mu.mem_write(0, (ROOT / "dumps/rom-00000000.bin").read_bytes())
        mu.mem_write(0x800000, bytes(flash[:0x871C]))  # as the boot ROM does
        mu.hook_add(UC_HOOK_MEM_READ, self.on_read, begin=0x400000, end=0x4FFFFF)
        mu.hook_add(UC_HOOK_MEM_WRITE, self.on_write, begin=0x400000, end=0x4FFFFF)
        mu.hook_add(UC_HOOK_CODE, self.transfer, begin=TRANSFER, end=TRANSFER)
        mu.hook_add(UC_HOOK_INTR, self.on_exception)
        for place in (OURS, ORIGINAL, USB_BOOT): mu.hook_add(UC_HOOK_CODE, self.stop, begin=place, end=place)
        mu.reg_write(UC_ARM_REG_CPSR, 0xD3)
        mu.reg_write(UC_ARM_REG_R1, 0x800080)

    def stop(self, uc, address, size, _):
        self.reached = address
        uc.emu_stop()

    def pins(self, numbers):
        return sum(1 << n for n in numbers if (n in self.held) == PINS[n])

    def on_read(self, uc, access, address, size, value, _):
        self.count += 1
        v = self.regs.get(address, 0)
        if address == 0x4A0004: v = 0xFFFFFFFF
        elif address == 0x4A001C: v = struct.unpack("<I", self.take(4))[0]
        elif address == 0x40004C: v |= 1 << 22
        elif address in (0x400100, 0x400104): v = -self.count * 2000 & 0x3FFFFFF
        elif address == 0x4000BC: v = self.pins((LIGHT, 0, 15, 16))
        elif address == 0x40009C: v = self.pins((POWER,))
        elif address == 0x400098: v |= self.is_plugged << 23
        elif address == 0x400070: v = 0x3FF | 0x3FF << 10
        elif address == 0x400024: v = self.clock.get(self.regs.get(0x400020, 0) >> 14 & 7, 0)
        elif address == 0x4000AC: v = 1 << 26
        uc.mem_write(address & ~3, struct.pack("<I", v & 0xFFFFFFFF))

    def on_write(self, uc, access, address, size, value, _):
        value &= 0xFFFFFFFF
        self.regs[address] = value & ~0x5000 if address == 0x400004 else value & ~0x100 if address == 0x400010 else value
        if address == 0x4A0000 and not value & 0x20: self.command, self.place = [], None
        elif address == 0x4A0018:
            room = max(1, self.regs.get(0x4A000C, 1) - len(self.command))
            self.command += struct.pack("<I", value)[:min(4, room)]
            if len(self.command) >= 4 and self.command[0] in (3, 0x6B): self.place = int.from_bytes(bytes(self.command[1:4]), "big")
            assert self.command[0] not in (2, 0x20, 0xD8), "the flash is written during the start"
        elif address == 0x400020 and value & 0x2280000 == 0x2280000 and not value & 0x20000: self.clock[value >> 14 & 7] = value & 0x3FFF

    def take(self, length):
        if self.place is None: return b"\xff" * length
        data = bytes(self.flash[self.place:self.place + length]).ljust(length, b"\xff")
        self.place += length
        return data

    def word(self, address):
        return struct.unpack("<I", self.mu.mem_read(address, 4))[0]

    def control(self, register, *value, op2=0):
        name = (15, 0, 0, register, 0, 0, op2)
        return self.mu.reg_write(UC_ARM_REG_CP_REG, name + value) if value else self.mu.reg_read(UC_ARM_REG_CP_REG, name)

    def physical(self, address):
        if not self.control(1) & 1: return address
        section = self.word((self.control(2) & ~0x3FFF) + (address >> 20) * 4)
        if section & 3 == 2: return section & 0xFFF00000 | address & 0xFFFFF
        page = self.word((section & ~0x3FF) + (address >> 12 & 0xFF) * 4) if section & 3 == 1 else 0
        assert page & 3 in (2, 3), f"{address:#x} is not mapped"
        return page & ~0xFFF | address & 0xFFF

    def transfer(self, uc, address, size, _):
        """The original moves whole pages with the hardware buffers."""
        out, kind, length = (uc.reg_read(r) for r in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2))
        if kind == 4:
            data = self.take(length)
            for at in range(0, length, 64): uc.mem_write(self.physical(out + at), data[at:at + 64])
        uc.reg_write(UC_ARM_REG_R0, 1)
        uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

    def on_exception(self, uc, number, _):
        self.exception = number
        uc.emu_stop()

    def fault_address(self, pc, thumb):
        """What the processor writes in its fault register, which the emulator does not tell."""
        decoder = capstone.Cs(capstone.CS_ARCH_ARM, capstone.CS_MODE_THUMB if thumb else capstone.CS_MODE_ARM)
        decoder.detail = True
        line = next(decoder.disasm(bytes(self.mu.mem_read(self.physical(pc), 4)), pc))
        value = lambda r: 0 if not r else pc + (4 if thumb else 8) & ~3 if r == ARM_REG_PC else self.mu.reg_read(r)
        for operand in line.operands:
            if operand.type == ARM_OP_MEM:
                shift = operand.shift.value if operand.shift.type else 0
                return value(operand.mem.base) + (value(operand.mem.index) << shift) + operand.mem.disp & 0xFFFFFFFF
        stack = self.mu.reg_read(UC_ARM_REG_SP)
        return stack - 4 * len(line.operands) if line.mnemonic.startswith("push") else stack if line.mnemonic.startswith("pop") else value(line.operands[0].reg)

    def start(self):
        # An instruction of the original writes where a stray register points: nothing is there.
        self.mu.emu_start(0x800000, 0x8000A8)
        pc, end = 0x8000AC, time.time() + LIMIT
        while time.time() < end:
            self.mu.emu_start(pc, 0, count=500_000)
            if self.reached: return self.reached
            state, pc = self.mu.reg_read(UC_ARM_REG_CPSR), self.mu.reg_read(UC_ARM_REG_PC)
            if self.exception:
                vector, after = {3: (0x0C, 4), 4: (0x10, 8)}[self.exception]
                if self.exception == 4:
                    self.control(6, self.fault_address(pc, state & 0x20))
                    self.control(5, 7)
                self.exception = None
                self.mu.reg_write(UC_ARM_REG_CPSR, state & ~0x3F | 0x97)
                self.mu.reg_write(UC_ARM_REG_SPSR, state)
                self.mu.reg_write(UC_ARM_REG_LR, pc + after)
                pc = 0x800000 + vector
            else: pc |= state >> 5 & 1
        raise AssertionError(f"still at {pc:#x} after {LIMIT} s")


def installed(broken=lambda flash: None):
    flash = bytearray(image.installed(next((ROOT / "dumps").glob("flash-*-a.bin")).read_bytes(), HAS_CALLS))
    broken(flash)
    return flash


def flip(place):
    def act(flash): flash[place] ^= 4
    return act


def erase(*blocks):
    def act(flash):
        for start, end in blocks: flash[start:end] = b"\xff" * (end - start)
    return act


HAS_CALLS = os.environ.get("CALLS") == "1"
HOOKED, ALL_OURS = (image.PATCHED, image.PATCHED + image.BLOCK), (image.START, image.END)


def ours_starts(is_plugged):
    box = Box(installed(), is_plugged)
    assert box.start() == OURS, hex(box.reached)
    program = (image.BUILT / image.name(HAS_CALLS)).read_bytes()
    assert box.mu.mem_read(OURS, len(program)) == program and box.mu.mem_read(0x803EC0, 4) == b"FLSH"
    assert box.mu.mem_read(0x803EC4, 316) == box.flash[image.START + image.LOAD:][:316], "for a new start after a crash"
    # The state USB boot leaves, where the program has run until now.
    usb = Box(installed(), held=(LIGHT, POWER))
    assert usb.start() == USB_BOOT
    # Written with what was read: the plug, the power key, a finished measure. Buttons: the program sets them.
    of_battery = set() if is_plugged else {"0x400098", "0x40009c", "0x400064", "0x40007c"}
    apart = {hex(r) for r in box.regs.keys() | usb.regs.keys() if box.regs.get(r, 0) != usb.regs.get(r, 0) and r >> 16 != 0x4A}
    assert apart <= {"0x400088", "0x40008c", "0x460004"} | of_battery, apart  # main power on, supplies, the unused display port
    assert box.regs[0x400088] == usb.regs[0x400088] | 0x200 and not box.control(1) & 0x1005 and box.mu.reg_read(UC_ARM_REG_CPSR) & 0xFF == 0xD3


def ends(where, broken=lambda flash: None, **options):
    box = Box(installed(broken), **options)
    assert box.start() == where, hex(box.reached)


def original_when_light_is_held():
    """On battery: plugged in, the same button brings USB boot."""
    ends(ORIGINAL, is_plugged=False, held=(LIGHT, POWER))


CASES = {
    "ours, plugged in": lambda: ours_starts(True),
    "ours, on battery": lambda: ours_starts(False),
    "the original, light held on battery": original_when_light_is_held,
    "the original, when our program is damaged": lambda: ends(ORIGINAL, flip(image.PROGRAM + 70_000)),
    "the original, when its loader is damaged": lambda: ends(ORIGINAL, flip(image.START + image.LOAD + 20)),
    "the original, when ours is erased": lambda: ends(ORIGINAL, erase(ALL_OURS)),
    "USB boot, light": lambda: ends(USB_BOOT, held=(LIGHT, POWER)),
    "USB boot, play": lambda: ends(USB_BOOT, held=(16, POWER)),
    "USB boot, plus, everything we write erased": lambda: ends(USB_BOOT, erase(HOOKED, ALL_OURS), held=(15, POWER)),
    "USB boot, minus, the hook half written": lambda: ends(USB_BOOT, erase((image.PATCHED + 0x700, image.PATCHED + image.BLOCK)), held=(0, POWER)),
}


def main():
    if sys.argv[1:2] == ["--alone"]:
        begin = time.time()
        CASES[sys.argv[2]]()
        return print(f"ok   {sys.argv[2]} ({time.time() - begin:.0f} s)")

    def run(name):
        done = subprocess.run([sys.executable, __file__, "--alone", name], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        print(done.stdout if not done.returncode else f"FAIL {name}\n{done.stdout}", end="", flush=True)
        return done.returncode
    with ThreadPoolExecutor(5) as pool: sys.exit(any(list(pool.map(run, [name for name in CASES if sys.argv[-1] in name or len(sys.argv) == 1]))))


main()
