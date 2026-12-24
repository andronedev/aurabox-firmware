"""Run the backup against a simulated box: python3 tests/test_backup.py"""
import ctypes, random, struct, subprocess, sys, tempfile, time
from pathlib import Path

ROOT = Path(__file__).parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import usb.core
import backup_flash as bf

bf.RUN_TIME = 0.004

tmp = Path(tempfile.mkdtemp())
subprocess.run(["cc", "-O2", "-shared", "-o", tmp / "m.so", ROOT / "tests/flash_model.c"], check=True)
lib = ctypes.CDLL(str(tmp / "m.so"))
ram = (ctypes.c_ubyte * 0x28000).in_dll(lib, "ram")
flash = (ctypes.c_ubyte * 0x400000).in_dll(lib, "flash")
content = bytearray(random.Random(1).randbytes(0x400000)); content[0x20:0x28] = b"SUPERNNC"; content[0x44:0x48] = struct.pack("<I", 0x400000)


class Fake:
    corrupt = 0
    slow = 0.002
    busy_until = 0

    def __init__(self): self.q, self.pending, self.runs = [], None, 0

    def write(self, ep, b, t):
        if time.time() < self.busy_until: return  # packet lost, as on the real ROM
        if self.pending:
            addr, n, tag = self.pending; assert len(b) == n
            ram[addr - 0x800000:addr - 0x800000 + n] = b; self.pending = None; self.q = [struct.pack("<4sIIB", b"USBS", tag, 0, 0)]; return
        tag, n = struct.unpack_from("<II", b, 4); c = b[15:]; a, l = struct.unpack_from("<II", c, 5); ok = struct.pack("<4sIIB", b"USBS", tag, 0, 0)
        if c[1] == 0x01: self.q = [b"ANYKA DESIGNE", ok]
        elif c[1] == 0x7F:
            d = bytearray(ram[a - 0x800000:a - 0x800000 + l])
            if self.corrupt and a >= bf.BUFFER and self.runs == self.corrupt: d[5] ^= 1
            self.q = [bytes(d), ok]
        elif c[1] == 0x3F: self.pending = (a, n, tag)
        elif c[1] == 0x9F: assert a == bf.CODE; lib.flash_reader(); self.runs += 1; self.q = [ok]; self.busy_until = time.time() + self.slow
        else: raise AssertionError(hex(c[1]))

    def read(self, ep, n, t):
        if not self.q: raise usb.core.USBTimeoutError("timeout")
        d = self.q[0][:n]; self.q[0] = self.q[0][n:]
        if not self.q[0]: self.q.pop(0)
        return d


def attempt(**kw):
    f = Fake()
    for k, v in kw.items(): setattr(f, k, v)
    bf.backup(bf.Loader(f, 3, 0x82), tmp, bytes(content[:0x4000]))


def must_fail(text, **kw):
    try: attempt(**kw)
    except RuntimeError as e: assert text in str(e), e; print("caught:", e)
    else: raise SystemExit("not caught: " + text)


flash[:] = content
attempt()
for f in tmp.glob("flash-*.bin"): assert f.read_bytes() == content
assert not ctypes.c_int.in_dll(lib, "bad_opcode").value
assert lib.final_ctrl() == 0x1352 and lib.final_mux() == 0x4400
must_fail("transfer error", corrupt=9)
must_fail("did not return", slow=60)
attempt(slow=0.006)
ctypes.c_int.in_dll(lib, "hang").value = 1; must_fail("flash read failed"); ctypes.c_int.in_dll(lib, "hang").value = 0
mask = ctypes.c_uint.in_dll(lib, "mask")
mask.value = 0x1FFFFF; must_fail("smaller"); mask.value = 0x3FFFFF
flash[0x46] = 0x20; content[0x46] = 0x20; must_fail("larger"); flash[0x46] = 0x40; content[0x46] = 0x40
flash[0x20] = 0; must_fail("unexpected flash content")
print("all tests passed")
