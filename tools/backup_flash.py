"""Back up the Aurabox's whole SPI flash through its USB boot mode.

Loads flash_reader.bin into RAM and runs it for each block. Nothing is written
to the flash: the RAM program only knows the "read identifier" and "read data"
flash commands. Everything it leaves in RAM is lost at power off.

Two full reads must match before the backup is kept as verified.
"""
import hashlib, struct, sys, time
from pathlib import Path

import usb.core
import usb.util

from read_boot import IDENTIFY, OUT, Box, connect, give_to_user

CODE, PARAMS, BUFFER, BLOCK, CHUNK = 0x80C000, 0x80C800, 0x818000, 0x8000, 0x1000
CODE_END = 0x810000
PROGRAM = Path(__file__).with_name("flash_reader.bin")
OK = 1
RUN_TIME = 1.0  # a command sent while the program runs is lost: the ROM clears its packet on return


class Loader(Box):
    room = CODE, CODE_END

    def _status(self, timeout):
        csw = bytes(self.dev.read(self.ep_in, 13, timeout))
        if csw[:4] != b"USBS" or csw[4:8] != struct.pack("<I", self.tag) or csw[12]:
            raise RuntimeError(f"command refused: {csw.hex()}")

    def _send(self, cdb, n):
        self.tag += 1
        self.dev.write(self.ep_out, struct.pack("<4sIIBBB", b"USBC", self.tag, n, 0, 0, 16) + cdb, 3000)

    def load(self, addr, data):
        data += b"\0" * (-len(data) % 64)
        start, end = self.room
        if not (start <= addr and addr + len(data) <= end):
            raise RuntimeError("refusing to write outside the program's RAM")
        self._send(b"\xf1\x3f\0\0\0" + struct.pack("<II", addr, len(data)) + b"\0\0\0", len(data))
        self.dev.write(self.ep_out, data, 3000)
        self._status(3000)

    def run(self, addr=CODE):
        self._send(b"\xf1\x9f\0\0\0" + struct.pack("<I", addr) + b"\0" * 7, 0)
        self._status(3000)


def checksum(data):
    s = 0
    for (w,) in struct.iter_unpack("<I", data):
        s = (((s << 1) | (s >> 31)) + w) & 0xFFFFFFFF
    return s


def read_block(box, addr, n=BLOCK):
    box.load(PARAMS, struct.pack("<8I", addr, n, BUFFER, 0, 0, 0, 0, 0))
    box.run()
    for wait in (RUN_TIME, 2 * RUN_TIME, 4 * RUN_TIME):
        time.sleep(wait)
        try:
            p = struct.unpack("<8I", box.memory(PARAMS, 64)[:32])
            break
        except usb.core.USBTimeoutError:
            print(f"  no answer at {addr:#x}, asking again", flush=True)
    else:
        raise RuntimeError(f"the RAM program did not return at {addr:#x}")
    status, total, ident = p[3:6]
    if status != OK:
        raise RuntimeError(f"flash read failed at {addr:#x}: status {status:#x}, id {ident:#x}, registers {p[6]:#x} {p[7]:#x}")
    data = b"".join(box.memory(BUFFER + o, min(CHUNK, n - o)) for o in range(0, n, CHUNK))
    if checksum(data) != total:
        raise RuntimeError(f"transfer error at {addr:#x}")
    return data, struct.pack("<I", ident)[:3]


def prepare(box, program, addr=CODE):
    if box.read_cmd(IDENTIFY, 13) != b"ANYKA DESIGNE":
        raise RuntimeError("not the expected chip")
    for o in range(0, len(program), CHUNK):
        box.load(addr + o, program[o : o + CHUNK])
    if b"".join(box.memory(addr + o, CHUNK) for o in range(0, len(program), CHUNK))[: len(program)] != program:
        raise RuntimeError("the RAM program did not arrive intact")
    for o in range(0, 0x10000, CHUNK):  # pushes the program out of the data cache
        box.memory(0x800000 + o, CHUNK)


def flash_size(box, first):
    """Size from the stage 1 header, proved by the address wrapping to 0 there and not at half of it."""
    size = struct.unpack_from("<I", first, 0x44)[0]
    if size not in (1 << n for n in range(20, 25)):
        raise RuntimeError(f"unknown flash size {size:#x} in the header")
    if size < 1 << 24 and read_block(box, size)[0] != first:
        raise RuntimeError(f"the flash is larger than {size:#x}")
    if read_block(box, size // 2)[0] == first:
        raise RuntimeError(f"the flash is smaller than {size:#x}")
    return size


def backup(box, out, stage1):
    prepare(box, PROGRAM.read_bytes())
    first, ident = read_block(box, 0)
    print(f"flash identifier {ident.hex(' ')}, header {first[0x20:0x28]!r}", flush=True)
    if first[0x20:0x28] != b"SUPERNNC":
        raise RuntimeError(f"unexpected flash content: {first[:48].hex()}")
    same = sum(a == b for a, b in zip(first, stage1)) / len(stage1)
    print(f"matches the boot code already copied from RAM at {same:.1%}", flush=True)
    if same < 0.9:
        raise RuntimeError("the flash does not match the boot code in RAM")
    size = flash_size(box, first)
    print(f"flash size {size} bytes, checked", flush=True)
    stamp, digests = time.strftime("%Y%m%d-%H%M%S"), []
    for turn in "ab":
        parts, t = [], time.time()
        for a in range(0, size, BLOCK):
            parts.append(read_block(box, a)[0])
            if a % (size // 8) == 0:
                print(f"  read {turn}: {a * 100 // size}%", flush=True)
        data = b"".join(parts)
        path = out / f"flash-{stamp}-{turn}.bin"
        path.write_bytes(data)
        give_to_user(path)
        digests.append(hashlib.sha256(data).hexdigest())
        print(f"read {turn}: {len(data)} bytes in {time.time() - t:.0f} s, sha256 {digests[-1]}", flush=True)
    if digests[0] != digests[1]:
        raise RuntimeError("the two reads DIFFER, this is not a valid backup")
    print("BACKUP VERIFIED: both reads are identical")


def main():
    stage1 = (OUT / "ram-00800000.bin").read_bytes()
    dev = connect()
    try:
        backup(Loader(dev, 0x03, 0x82), OUT, stage1)
    except (RuntimeError, usb.core.USBError) as e:
        sys.exit(f"stopped: {e}")
    finally:
        usb.util.release_interface(dev, 0)


if __name__ == "__main__":
    main()
