"""Read what the speaker program leaves in RAM: its log and the phones it knows."""
import re, struct
from pathlib import Path

LOG, LOG_SIZE = 0x800800, 8 + 304 * 8
SAVED, SAVED_SIZE = 0x803E00, 0xC0
SOURCE = Path(__file__).parent.parent / "firmware/ram/src/bin/speaker/log.rs"
FAULTS = {"RadioFault": ("silent", "no patch in the flash"), "SoundFault": (None, "opening", "changing rate"),
          "Crash": (None, "unknown instruction", "no code there", "no memory there", "hung")}
HEXADECIMAL = ("FlashWrong", "SoundRegister", "RadioPort", "RadioVersion", "MicrophoneBefore", "CrashPlace", "CrashTrail")


def names():
    body = re.search(r"pub enum Note \{(.*?)\n\}", SOURCE.read_text(), re.S)[1]
    body = re.sub(r"//.*", "", body)
    return dict(enumerate(re.findall(r"(\w+)(?: = 1)?,", body), 1))


def read_log(data):
    """The entries as (hundredths of a second, name, value)."""
    magic, count = struct.unpack_from("<4sI", data)
    if magic != b"LOG1": raise RuntimeError("the program left no log")
    known, kept = names(), min(count, (len(data) - 8) // 8)
    return [(moment >> 8, known.get(moment & 0xFF), value) for moment, value in struct.iter_unpack("<2I", data[8:8 + 8 * kept])]


def show(entries):
    """One line per moment."""
    lines, last = [], None
    for time, name, value in entries:
        text = f"{name} {value:#x}" if name in HEXADECIMAL else f"{name} {value}"
        if name in FAULTS: text = f"{name}: {FAULTS[name][value]}"
        if time == last: lines[-1] += f", {text}"
        else: lines.append(f"{time / 100:8.2f} s  {text}")
        last = time
    return "\n".join(lines)
