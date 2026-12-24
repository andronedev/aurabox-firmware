"""Run a program from the Aurabox's RAM: run_ram.py [screen | inputs]

Nothing is written to the flash: switching the box off brings the original
firmware back. The box answers again once the program returns.
"""
import errno, struct, sys, time
from pathlib import Path

import usb.core
import usb.util

from backup_flash import Loader, prepare
from read_boot import IDENTIFY, connect

BUILT = Path(__file__).parent.parent / "firmware/target"
REPORT = 0x80FF00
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


BUTTONS = {20: "power", 16: "play", 0: "minus", 15: "plus", 2: "light"}


def show_inputs(report):
    values = struct.unpack_from("<9I", report)
    for name, (low, high, last), unit in (("temperature", values[:3], "mV"), ("battery", values[3:6], "mV")):
        print(f"{name}: {last} {unit}, from {low} to {high}")
    print(f"           {(23438 - 10 * values[2]) / 277:.1f} C with the original formula")
    print("plugged in:", "yes" if values[6] else "no", f"; buttons at the start: {values[7]:05b}")
    print(f"{values[8]} presses, in order:", ", ".join(BUTTONS[gpio] for gpio in report[36 : 36 + values[8]]))


# name: seconds it lasts, what to do with its report
PROGRAMS = {"screen": (24, None), "inputs": (43, show_inputs)}


def main():
    name = sys.argv[1] if len(sys.argv) > 1 else "screen"
    if name not in PROGRAMS:
        sys.exit(f"unknown program {name}: choose from {', '.join(PROGRAMS)}")
    seconds, show = PROGRAMS[name]
    program = (BUILT / f"{name}.bin").read_bytes()
    dev = connect()
    try:
        box = Loader(dev, 0x03, 0x82)
        run(box, program, seconds)
        if show:
            show(box.memory(REPORT, 256))
    except (RuntimeError, usb.core.USBError) as e:
        sys.exit(f"stopped: {e}")
    finally:
        usb.util.release_interface(dev, 0)


if __name__ == "__main__":
    main()
