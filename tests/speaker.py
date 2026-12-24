"""Run the real speaker program in the emulated box, with a simulated radio and phone.

Needs unicorn and bumble. Usage: speaker.py [part of a test name]
"""
import asyncio, os, random, struct, sys, time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent.parent / "tools"))
from bumble import hci

import speaker_log
from chip import Chip, draw

ROOT = Path(__file__).parent.parent
PROGRAM = ROOT / "firmware/target/speaker.bin"
ENTRY = 0x804040
PATCH, PATCH_LENGTH, CONFIG, ADDRESS = 0xC6490, 19060, 0xC6450, 0x1C05F4


def make_flash():
    """The backup of the box when it is there, else something shaped like it."""
    for dump in sorted((ROOT / "dumps").glob("flash-*-a.bin")): return dump.read_bytes()
    flash = bytearray(b"\xff" * 0x400000)
    flash[PATCH:PATCH + PATCH_LENGTH] = random.Random(1).randbytes(PATCH_LENGTH)
    flash[CONFIG:CONFIG + 64] = bytes([0x55, 0xAB, 0x23, 0x87, 0x3A, 0]) + bytes(58)
    flash[ADDRESS:ADDRESS + 6] = bytes.fromhex("112233445566")
    return bytes(flash)


class Realtek:
    """The part of the controller that Bumble does not have: speed and patch."""

    def __init__(self, chip, forward):
        self.chip, self.forward, self.buffer = chip, forward, b""
        self.speed, self.pieces, self.is_patched, self.noise = 115200, [], False, 0
        chip.radio = self.receive

    def receive(self, data, baud):
        if abs(baud / self.speed - 1) > 0.03:
            self.noise += len(data)
            return
        self.buffer += data
        while len(self.buffer) >= 4:
            kind = self.buffer[0]
            if kind not in (1, 2): self.chip.wrong(f"the radio received {self.buffer[:8].hex()}"); self.buffer = b""; return
            length = 4 + self.buffer[3] if kind == 1 else 5 + int.from_bytes(self.buffer[3:5], "little") if len(self.buffer) >= 5 else 5
            if len(self.buffer) < length: return
            packet, self.buffer = self.buffer[:length], self.buffer[length:]
            self.packet(packet)

    def answer(self, opcode, rest):
        self.chip.receive(bytes([4, 0x0E, 3 + len(rest), 1]) + opcode + rest)

    def packet(self, packet):
        opcode = packet[1:3]
        if self.is_patched: self.forward(packet)
        elif opcode == b"\x03\x0c": self.answer(opcode, b"\0")
        elif opcode == b"\x01\x10": self.answer(opcode, bytes([0, 6, 0x11, 0x22, 6, 0x5D, 0, 0x61, 0x87]))
        elif opcode == b"\x17\xfc":
            self.answer(opcode, b"\0")
            assert packet[4:] == bytes([4, 0x60, 0, 0]), packet
            self.speed = 921600
        elif opcode == b"\x20\xfc":
            index = packet[4]
            if index & 0x7F != len(self.pieces): self.chip.wrong(f"piece {index} of the patch out of order")
            self.pieces.append(packet[5:])
            self.answer(opcode, bytes([0, index]))
            if index & 0x80: self.check()
        else: self.chip.wrong(f"command {opcode.hex()} before the patch")

    def check(self):
        sent, flash = b"".join(self.pieces), self.chip.flash
        config = flash[CONFIG:CONFIG + 58] + flash[ADDRESS:ADDRESS + 6][::-1]
        if sent != flash[PATCH:PATCH + PATCH_LENGTH] + config: self.chip.wrong("the patch arrived damaged")
        self.is_patched = True


def make_chip(**options):
    return Chip(PROGRAM.read_bytes(), ENTRY, ENTRY, make_flash(), **options)


def read_log(chip):
    return speaker_log.read_log(bytes(chip.mu.mem_read(speaker_log.LOG, speaker_log.LOG_SIZE)))


if __name__ == "__main__":
    chip = make_chip()
    realtek = Realtek(chip, lambda packet: None)
    begin = time.time()
    while chip.now < 5e6 and not chip.finished and len(chip.errors) < 10: chip.run(5_000)
    print(f"{chip.now / 1e6:.2f} s in {time.time() - begin:.1f} s, pc {chip.pc:#x}, patched {realtek.is_patched}, {len(realtek.pieces)} pieces, noise {realtek.noise}")
    print("\n".join(chip.errors))
    print(speaker_log.show(read_log(chip)))
    print(len(chip.heard), "blocks", chip.dry, "dry", len(chip.scenes), "pictures")
    for t, picture in chip.scenes[-2:]: print(t / 1e6); print(draw(picture))
