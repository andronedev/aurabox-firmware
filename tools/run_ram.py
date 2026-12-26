"""Run a program from the Aurabox's RAM: run_ram.py [screen | inputs | speaker | log]

Nothing is written to the flash: switching the box off brings the original
firmware back. The box answers again once the program returns. `log` shows what
`speaker` left in the RAM, when the USB link was lost before the end.
"""
import errno, os, struct, sys, time

import usb.core
import usb.util

import speaker_log
from backup_flash import Loader, prepare
from read_boot import IDENTIFY, OUT, connect, give_to_user

BUILT = OUT.parent / "firmware/target"
REPORT = 0x80FF00
LATE = 40
# The boot ROM keeps its stack above.
SPEAKER, SPEAKER_END = 0x804040, 0x826300
# The phones the box knows, with their keys: never in git.
PHONES = OUT / "phones.bin"


def wait_for_answer(box):
    deadline = time.time() + LATE
    while time.time() < deadline:
        try:
            if box.read_cmd(IDENTIFY, 13) == b"ANYKA DESIGNE":
                print("finished, the box answers again")
                return
        except usb.core.USBTimeoutError:
            pass
        except usb.core.USBError as e:
            if e.errno == errno.ENODEV:
                raise RuntimeError("the box was unplugged: no log this time, everything else is fine")
            if e.errno != errno.EPIPE:
                raise
            box.dev.clear_halt(box.ep_out)
            box.dev.clear_halt(box.ep_in)
        time.sleep(1)
    raise RuntimeError("the program did not return; switch the box off and on")


def run(box, program, seconds):
    prepare(box, program)
    print(f"running for about {seconds} s, watch the screen", flush=True)
    box.run()
    time.sleep(seconds)  # the box cannot answer before the program returns: leave its USB port alone
    wait_for_answer(box)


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


def keep(path, data):
    """For the user only."""
    with open(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "wb") as file:
        file.write(data)
    give_to_user(path)


TO_TRY = """The speaker runs, nothing stops it. It has the sound you chose.

  1. phone: Bluetooth on, it comes back by itself. Play music that you know well.
  2. turn the volume down: the bass should stay present
  3. hold light and plus together: bass boost, on or off. The screen shows bars, tall on
     the left with the boost.
  4. any crackle, buzz or blowing, loud or quiet?

To end: hold minus and plus together until the screen goes dark (3 s).
A red digit: note it. After a red 5 it has stopped by itself.
"""


def run_speaker(box, program, wait=input):
    box.room = speaker_log.SAVED, SPEAKER_END
    phones = PHONES.read_bytes() if PHONES.exists() else b""
    # The zeros after the phones tell the program that it was not started from the flash.
    box.load(speaker_log.SAVED, phones.ljust(0x100, b"\0"))
    prepare(box, program, SPEAKER)
    box.run(SPEAKER)
    print(TO_TRY, flush=True)
    wait("When all is done, and only then, press Enter here: ")
    wait_for_answer(box)


def read_speaker(box):
    log = speaker_log.place(box.memory(speaker_log.LOG_PLACE, 4))
    if log is None: raise RuntimeError("the program left no log")
    data = box.memory(log, speaker_log.LOG_SIZE)
    path = OUT / time.strftime("speaker-%Y%m%d-%H%M%S.bin")
    keep(path, data)
    entries = speaker_log.read_log(data)
    print(speaker_log.show(entries))
    print(f"log kept in {path}")
    if entries[-1][1] != "Ended":
        raise RuntimeError("the program stopped before its end")
    phones = box.memory(speaker_log.SAVED, speaker_log.SAVED_SIZE)
    if phones[:4] == b"AUR1":
        keep(PHONES, phones)


def main():
    name = sys.argv[1] if len(sys.argv) > 1 else "screen"
    if name not in (*PROGRAMS, "speaker", "speaker-calls", "log"):
        sys.exit(f"unknown program {name}: choose from {', '.join(PROGRAMS)}, speaker, speaker-calls, log")
    program = b"" if name == "log" else (BUILT / f"{name}.bin").read_bytes()
    dev = connect()
    try:
        box = Loader(dev, 0x03, 0x82)
        if name in PROGRAMS:
            seconds, show = PROGRAMS[name]
            run(box, program, seconds)
            if show:
                show(box.memory(REPORT, 256))
        else:
            if name != "log":
                run_speaker(box, program)
            read_speaker(box)
    except (RuntimeError, usb.core.USBError) as e:
        sys.exit(f"stopped: {e}")
    finally:
        usb.util.release_interface(dev, 0)


if __name__ == "__main__":
    main()
