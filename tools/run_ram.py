"""Run a program from the Aurabox's RAM: run_ram.py [program.bin]

Nothing is written to the flash: switching the box off brings the original
firmware back. The box answers again once the program returns.
"""
import struct, sys, time
from pathlib import Path

import usb.core
import usb.util

from backup_flash import Loader, prepare
from read_boot import IDENTIFY, connect

DEMO = Path(__file__).parent.parent / "firmware/target/ram-demo.bin"
LONGEST = 60
REPORT = 0x80FFC0


def run(box, program):
    prepare(box, program)
    print("running, watch the screen", flush=True)
    box.run()
    start = time.time()
    while time.time() - start < LONGEST:
        time.sleep(2)
        try:
            if box.read_cmd(IDENTIFY, 13) == b"ANYKA DESIGNE":
                print(f"finished in about {time.time() - start:.0f} s, the box answers again")
                report = struct.unpack("<8I", box.memory(REPORT, 64)[:32])
                for number, (clock, spins, writes, rate) in enumerate((report[:4], report[4:]), 1):
                    print(f"{number}: clock {clock:#010x}, {spins} spins and {writes} pin writes per ms, {rate} frames per second")
                return
        except usb.core.USBTimeoutError:
            pass
    raise RuntimeError("the program did not return; switch the box off and on")


def main():
    program = (Path(sys.argv[1]) if len(sys.argv) > 1 else DEMO).read_bytes()
    dev = connect()
    try:
        run(Loader(dev, 0x03, 0x82), program)
    except (RuntimeError, usb.core.USBError) as e:
        sys.exit(f"stopped: {e}")
    finally:
        usb.util.release_interface(dev, 0)


if __name__ == "__main__":
    main()
