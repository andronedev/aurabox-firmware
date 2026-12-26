"""Copy the Aurabox chip's boot ROM and start of RAM through its USB boot mode.

Read only: the only vendor commands here are identify (F1 01) and read memory (F1 7F).
Stops at the first error. Run with administrator rights on macOS.
"""
import os, struct, sys, time
from pathlib import Path

import usb.backend.libusb1 as lb
import usb.core
import usb.util

VID, PID = 0x04D6, 0x038E
IDENTIFY = bytes.fromhex("f101414e594b4120496e632e00000000")
REGIONS = [("rom", 0x00000000, 0x8000), ("ram", 0x00800000, 0x4000)]
CHUNK = 0x1000
OUT = Path(__file__).parent.parent / "dumps"


class Box:
    def __init__(self, dev, ep_out, ep_in):
        self.dev, self.ep_out, self.ep_in, self.tag = dev, ep_out, ep_in, 0

    def read_cmd(self, cdb, n):
        self.tag += 1
        self.dev.write(self.ep_out, struct.pack("<4sIIBBB", b"USBC", self.tag, n, 0x80, 0, 16) + cdb, 3000)
        data = b""
        while len(data) < n:
            part = bytes(self.dev.read(self.ep_in, n - len(data), 3000))
            data += part
            if len(part) % 64 or not part:
                break
        csw = bytes(self.dev.read(self.ep_in, 13, 3000))
        if len(data) != n or csw[:4] != b"USBS" or csw[4:8] != struct.pack("<I", self.tag) or csw[12]:
            raise RuntimeError(f"unexpected reply: {len(data)}/{n} bytes, status {csw.hex()}")
        return data

    def memory(self, addr, n):
        return self.read_cmd(b"\xf1\x7f\0\0\0" + struct.pack("<II", addr, n) + b"\x88\0\0", n)


def copy(box, out):
    if box.read_cmd(IDENTIFY, 13) != b"ANYKA DESIGNE":
        raise RuntimeError("not the expected chip")
    print("chip identified", flush=True)
    for name, base, size in REGIONS:
        first = box.memory(base, 64)
        print(f"{name} starts with {first[:32].hex(' ', 4)}", flush=True)
        a = b"".join(box.memory(base + o, CHUNK) for o in range(0, size, CHUNK))
        b = b"".join(box.memory(base + o, CHUNK) for o in range(0, size, CHUNK))
        path = out / f"{name}-{base:08x}.bin"
        path.write_bytes(a)
        give_to_user(path)
        print(f"{name}: {size} bytes saved, two reads {'identical' if a == b else 'DIFFERENT'}", flush=True)


def connect():
    # Homebrew's, where macOS does not look, on both kinds of Mac. Elsewhere the system knows.
    found = [path for path in ("/opt/homebrew/lib/libusb-1.0.dylib", "/usr/local/lib/libusb-1.0.dylib") if os.path.exists(path)]
    backend = lb.get_backend(find_library=lambda _: found[0]) if found else lb.get_backend()
    if backend is None:
        sys.exit("libusb is missing: brew install libusb, or apt install libusb-1.0-0")
    dev = usb.core.find(idVendor=VID, idProduct=PID, backend=backend)
    if dev is None:
        sys.exit("Aurabox not found in USB boot mode")
    try:
        if sys.platform == "darwin" or dev.is_kernel_driver_active(0):
            dev.detach_kernel_driver(0)
    except usb.core.USBError as e:
        sys.exit(f"the system keeps the device, run this as administrator: {e}")
    time.sleep(1)
    usb.util.claim_interface(dev, 0)
    return dev


def give_to_user(path):
    if "SUDO_UID" in os.environ:
        os.chown(path, int(os.environ["SUDO_UID"]), int(os.environ["SUDO_GID"]))


def main():
    OUT.mkdir(mode=0o700, exist_ok=True)
    dev = connect()
    try:
        copy(Box(dev, 0x03, 0x82), OUT)
    except (RuntimeError, usb.core.USBError) as e:
        sys.exit(f"stopped: {e}")
    finally:
        usb.util.release_interface(dev, 0)


if __name__ == "__main__":
    main()
