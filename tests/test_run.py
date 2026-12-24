"""Run a program on a fake box that stays silent while it runs: python3 tests/test_run.py"""
import errno, struct, sys, time
from pathlib import Path

ROOT = Path(__file__).parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import usb.core
import backup_flash as bf, run_ram


class Fake:
    def __init__(self, duration, stalls=0):
        self.ram, self.q, self.data, self.busy, self.duration, self.stalls, self.halted = {}, [], None, 0, duration, stalls, set()

    def clear_halt(self, ep): self.halted.discard(ep)

    def write(self, ep, b, t):
        if time.time() < self.busy: raise SystemExit("spoke to the box while the program was running")
        if self.busy and self.stalls: self.stalls -= 1; self.halted = {3, 0x82}
        if ep in self.halted: raise usb.core.USBError("Pipe error", errno=errno.EPIPE)
        if self.data: a, tag = self.data; self.ram[a] = bytes(b); self.data = None; self.q = [struct.pack("<4sIIB", b"USBS", tag, 0, 0)]; return
        tag, = struct.unpack_from("<I", b, 4); c = b[15:]; a, n = struct.unpack_from("<II", c, 5); ok = struct.pack("<4sIIB", b"USBS", tag, 0, 0)
        if c[1] == 0x01: self.q = [b"ANYKA DESIGNE", ok]
        elif c[1] == 0x7F: self.q = [self.ram.get(a, b"").ljust(n, b"\0"), ok]
        elif c[1] == 0x3F: self.data = (a, tag)
        elif c[1] == 0x9F: self.busy = time.time() + self.duration; self.q = [ok]

    def read(self, ep, n, t):
        if not self.q: raise usb.core.USBTimeoutError("timeout")
        d = self.q[0][:n]; self.q[0] = self.q[0][n:]
        if not self.q[0]: self.q.pop(0)
        return d


program = bytes(i * 7 % 251 for i in range(9000))
for stalls in (0, 1):
    fake = Fake(1, stalls); run_ram.run(bf.Loader(fake, 3, 0x82), program, 1.1)
    assert b"".join(fake.ram[a] for a in sorted(fake.ram))[:9000] == program and not fake.stalls


class Dead(Fake):
    def write(self, ep, b, t):
        if not self.busy: super().write(ep, b, t)


run_ram.LATE = 3
try: run_ram.run(bf.Loader(Dead(60), 3, 0x82), program, 1)
except RuntimeError as e: print("caught:", e)
else: raise SystemExit("not caught")
report = struct.pack("<9I", 1640, 1660, 1650, 4090, 4110, 4100, 1, 0, 2) + bytes([16, 20])
run_ram.show_inputs(report.ljust(256, b"\0"))
print("all tests passed")
