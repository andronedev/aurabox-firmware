"""Run a program from the Aurabox's RAM: run_ram.py [program.bin] [seconds it lasts]

Nothing is written to the flash: switching the box off brings the original
firmware back. The box answers again once the program returns.
"""
import errno, sys, time
from pathlib import Path

import usb.core
import usb.util

from backup_flash import Loader, prepare
from read_boot import IDENTIFY, connect

DEMO = Path(__file__).parent.parent / "firmware/target/ram-demo.bin"
DEMO_SECONDS = 24
LATE = 40


def run(box, program, seconds):
    prepare(box, program)
    print(f"running for about {seconds} s, watch the screen", flush=True)
    box.run()
    time.sleep(seconds)  # the box cannot answer before the program returns: leave its USB port alone
    deadline = time.time() + LATE
    while time.time() < deadline:
        try:
            if box.read_cmd(IDENTIFY, 13) == b"ANYKA DESIGNE":
                print("finished, the box answers again")
                return
        except usb.core.USBTimeoutError:
            pass
        except usb.core.USBError as e:
            if e.errno != errno.EPIPE:
                raise
            box.dev.clear_halt(box.ep_out)
            box.dev.clear_halt(box.ep_in)
        time.sleep(1)
    raise RuntimeError("the program did not return; switch the box off and on")


def main():
    program = (Path(sys.argv[1]) if len(sys.argv) > 1 else DEMO).read_bytes()
    seconds = float(sys.argv[2]) if len(sys.argv) > 2 else DEMO_SECONDS
    dev = connect()
    try:
        run(Loader(dev, 0x03, 0x82), program, seconds)
    except (RuntimeError, usb.core.USBError) as e:
        sys.exit(f"stopped: {e}")
    finally:
        usb.util.release_interface(dev, 0)


if __name__ == "__main__":
    main()
