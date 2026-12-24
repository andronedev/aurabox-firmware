"""Run a program on a fake box that stays silent while it runs: python3 tests/test_run.py"""
import struct, sys, time
from pathlib import Path

ROOT = Path(__file__).parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import usb.core
import backup_flash as bf, run_ram


class Fake:
    def __init__(self, duration): self.ram, self.q, self.data, self.busy, self.duration = {}, [], None, 0, duration

    def write(self, ep, b, t):
        if time.time() < self.busy: return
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
fake = Fake(3); run_ram.run(bf.Loader(fake, 3, 0x82), program)
assert b"".join(fake.ram[a] for a in sorted(fake.ram))[:9000] == program
run_ram.LONGEST = 3
try: run_ram.run(bf.Loader(Fake(60), 3, 0x82), program)
except RuntimeError as e: print("caught:", e)
else: raise SystemExit("not caught")
print("all tests passed")
