"""Run the installer against a simulated box, its real RAM program included.

Needs unicorn. The flash behaves as its datasheet: a write only clears bits, needs to be
allowed first, and nothing works while it is busy. The first command is lost, as on the box.
"""
import contextlib, io, random, struct, sys, tempfile
from pathlib import Path

ROOT = Path(__file__).parent.parent
sys.path.insert(0, str(ROOT / "tools"))
from unicorn import UC_ARCH_ARM, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE, UC_MODE_ARM, Uc
from unicorn.arm_const import *
import usb.core

import backup_flash, image, install

backup_flash.RUN_TIME = install.WAIT = 0
CTRL, STATUS, COUNT, TX, RX, MUX = 0x4A0000, 0x4A0004, 0x4A000C, 0x4A0018, 0x4A001C, 0x400074


class Cut(Exception):
    """The plug is pulled."""


class Box:
    """The boot ROM over USB, with the chip and the flash behind it."""

    def __init__(self, flash):
        self.flash, self.changes = bytearray(flash), []
        self.answers, self.pending = [], None
        self.cut_after = self.stuck_at = None
        self.protected = 0
        self.regs = {CTRL: 0x5D, MUX: 0x4400}
        self.command, self.is_awake, self.is_open, self.busy = [], False, False, 0
        mu = self.mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        mu.ctl_set_cpu_model(UC_CPU_ARM_926)
        for start, size in ((0, 0x1000), (0x800000, 0x28000), (0x400000, 0x100000)): mu.mem_map(start, size)
        mu.hook_add(UC_HOOK_MEM_READ, self.on_read, begin=0x400000, end=0x4FFFFF)
        mu.hook_add(UC_HOOK_MEM_WRITE, self.on_write, begin=0x400000, end=0x4FFFFF)

    # The flash.

    def on_read(self, uc, access, address, size, value, _):
        if address == STATUS: v = 0x100
        elif address == RX:
            if not self.is_awake or not self.command: v = 0
            elif self.command[0] == 5: v = ((self.busy > 0) | self.is_open << 1 | self.protected) * 0x01010101; self.busy -= 1
            elif self.command[0] == 3:
                at = int.from_bytes(bytes(self.command[1:4]), "big")
                v = struct.unpack_from("<I", self.flash, at)[0] if self.busy <= 0 else 0xFFFFFFFF
                self.command[1:4] = (at + 4).to_bytes(3, "big")
            else: raise AssertionError(f"flash command {self.command[0]:#x}")
        else: v = self.regs.get(address, 0)
        uc.mem_write(address, struct.pack("<I", v))

    def on_write(self, uc, access, address, size, value, _):
        self.regs[address] = value & 0xFFFFFFFF
        if address == CTRL and not value & 0x20: self.end_command()
        elif address == TX: self.command.append(value & 0xFF)

    def end_command(self):
        command, self.command = self.command, []
        if not command: return
        if not self.is_awake: self.is_awake = True; return
        if command[0] in (3, 5): return
        assert self.busy <= 0, "a command while the flash works"
        if command[0] == 6: self.is_open = True; return
        assert self.is_open, "a write that was not allowed"
        self.is_open, self.busy = False, 3
        if self.cut_after is not None:
            if self.cut_after == 0: raise Cut
            self.cut_after -= 1
        place, data = int.from_bytes(bytes(command[1:4]), "big"), bytes(command[4:])
        self.changes.append(place)
        if command[0] == 0x20: self.flash[place:place + 0x1000] = b"\xff" * 0x1000
        elif command[0] == 2:
            assert not place & 0xFF and len(data) == 256
            if place == self.stuck_at: data = b"\xff" * 256
            self.flash[place:place + 256] = bytes(a & b for a, b in zip(self.flash[place:place + 256], data))
        else: raise AssertionError(f"flash command {command[0]:#x}")

    # The boot ROM.

    def run(self, address):
        if self.mu.mem_read(address, 720) == install.READER.read_bytes(): return self.read_block()  # test_backup.py runs it
        self.mu.reg_write(UC_ARM_REG_SP, 0x826C00)
        self.mu.reg_write(UC_ARM_REG_LR, 0x100)
        before, self.fault = dict(self.regs), None
        self.mu.emu_start(address, 0x100, count=20_000_000)
        assert self.mu.reg_read(UC_ARM_REG_PC) == 0x100, "the program did not return"
        assert all(self.regs[r] == before[r] for r in (CTRL, MUX)), "registers left changed"

    def read_block(self):
        address, length, out = struct.unpack("<3I", self.mu.mem_read(backup_flash.PARAMS, 12))
        data = bytes(self.flash[address:address + length])
        self.mu.mem_write(out, data)
        self.mu.mem_write(backup_flash.PARAMS + 12, struct.pack("<3I", 1, backup_flash.checksum(data), 0x1640C8))

    def write(self, endpoint, data, timeout):
        if self.pending:
            address, tag = self.pending
            self.mu.mem_write(address, bytes(data))
            self.pending = None
            self.answers = [struct.pack("<4sIIB", b"USBS", tag, 0, 0)]
            return
        tag, command = struct.unpack_from("<I", data, 4)[0], data[15:]
        address, length = struct.unpack_from("<II", command, 5)
        done = struct.pack("<4sIIB", b"USBS", tag, 0, 0)
        if command[1] == 0x01: self.answers = [b"ANYKA DESIGNE", done]
        elif command[1] == 0x7F: self.answers = [bytes(self.mu.mem_read(address, length)), done]
        elif command[1] == 0x3F: self.pending = address, tag
        elif command[1] == 0x9F: self.run(address); self.answers = [done]

    def read(self, endpoint, length, timeout):
        if not self.answers: raise usb.core.USBTimeoutError("timeout")
        part, rest = self.answers[0][:length], self.answers[0][length:]
        self.answers[:1] = [rest] if rest else []
        return part


def do(command, box, original, *options):
    """Returns what the command said."""
    said = io.StringIO()
    with contextlib.redirect_stdout(said): install.COMMANDS[command](install.Writer(box, 3, 0x82), original, *options)
    return said.getvalue()


def refused(text, command, box, original):
    try: do(command, box, original)
    except RuntimeError as e: assert text in str(e), e
    else: raise AssertionError(f"not refused: {text}")


def make_original():
    for dump in sorted((ROOT / "dumps").glob("flash-*-a.bin")): return dump.read_bytes()
    flash = bytearray(random.Random(1).randbytes(0x1C1000)) + b"\xff" * (0x400000 - 0x1C1000)
    flash[0x20:0x28] = b"SUPERNNC"
    for place, was in ((image.HOOK, image.HOOK_WAS), (image.STUB, image.STUB_WAS)): flash[place:place + len(was)] = was
    return bytes(flash)


def only_ours(box):
    return all(install.is_ours(place & ~0xFFF) for place in box.changes)


def main():
    original = make_original()
    if any((ROOT / "dumps").glob("flash-*-a.bin")): install.check_version(original)
    try: install.check_version(original[:0x20000] + b"other" + original[0x20005:])
    except RuntimeError as e: assert "another version" in str(e)
    else: raise AssertionError("another version was accepted")
    wanted = image.installed(original)
    assert [a for a in install.differences(wanted, original) if not install.is_ours(a)] == []

    box = Box(original)
    assert "exactly as in the backup" in do("check", box, original) and not box.changes
    said = do("rehearse", box, original)
    assert "THE WAY BACK WORKS" in said and box.flash == original and only_ours(box) and box.changes
    print("ok   rehearse")

    do("install", box, original)
    assert box.flash == wanted and only_ours(box) and box.changes[-1] & ~0xFFF == image.PATCHED, "the hook comes last"
    assert "our firmware, whole" in do("check", box, original)
    box.flash[image.SETTINGS:image.SETTINGS + 256] = bytes(256)
    count = len(box.changes)
    do("install", box, original)
    assert box.flash[image.SETTINGS:image.SETTINGS + 256] == bytes(256), "the phones stay"
    assert {p & ~0xFFF for p in box.changes[count:]} <= {image.PATCHED}, "nothing else to write again"
    do("install", box, original, True)
    assert "with phone calls" in do("check", box, original)
    do("install", box, original)
    assert "without microphone" in do("check", box, original)
    do("restore", box, original)
    assert box.flash == original and only_ours(box)
    print("ok   install, again, restore")

    box = Box(original); box.flash[0x40000] ^= 1
    refused("is not the backup", "restore", box, original)
    print("ok   says when the original is not back")

    # The plug pulled at any moment: the way back, and the way on, both work.
    total = len(box.changes)
    for cut in (0, 1, 7, 16, 17, 300, 500, 560, 566, 570):
        box = Box(original)
        box.cut_after = cut
        try: do("install", box, original)
        except (Cut, Exception) as e:
            assert "Cut" in repr(e) or isinstance(e, Cut), repr(e)
            hook = bytes(box.flash[image.PATCHED:image.PATCHED + image.BLOCK])
            if hook != original[image.PATCHED:image.PATCHED + image.BLOCK]:
                assert all(box.flash[a:a + 0x1000] == b for a, b in image.ours().items()), "a hook before its program"
        after = bytes(box.flash)
        box = Box(after); do("install", box, original); assert box.flash == wanted, cut
        box = Box(after); do("restore", box, original); assert box.flash == original, cut
    print("ok   cut anywhere")

    box = Box(original); box.stuck_at = image.PROGRAM + 0x300
    refused("does not hold what was written", "install", box, original)
    assert box.flash[image.PATCHED:image.PATCHED + image.BLOCK] == original[image.PATCHED:image.PATCHED + image.BLOCK]
    box = Box(original); box.protected = 0x1C
    refused("protected", "install", box, original); assert not box.changes
    other = bytearray(original); other[0x12345] ^= 1
    box = Box(other); refused("not the one of the backup", "install", box, original); assert not box.changes
    box = Box(original); writer = install.Writer(box, 3, 0x82)
    install.prepare(writer, install.WRITER.read_bytes())
    for address in (0, 0x1000, 0x10000, 0x6F000, 0x80000, 0x82000, 0x84000, 0x1C0000, 0x1CF000, 0x200000, 0x3FF000, 0x83100, 0x1D0800):
        try: install.write_block(writer, address, bytes(4096))
        except RuntimeError as e: assert "not ours" in str(e), e
        else: raise AssertionError(hex(address))
    assert not box.changes and box.flash == original
    print("ok   refuses what is not ours")


main()
