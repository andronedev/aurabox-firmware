"""Read what the speaker program leaves in RAM: its log and the phones it knows."""
import re, struct
from pathlib import Path

LOG_PLACE, LOG_SIZE = 0x800800, 8 + 126 * 8
TURNING = 60  # entries at the end that turn once the log is full
SAVED, SAVED_SIZE = 0x803E00, 0xC0
SOURCE = Path(__file__).parent.parent / "firmware/ram/src/bin/speaker/log.rs"
FAULTS = {"RadioFault": ("silent", "no patch in the flash"), "SoundFault": (None, "opening", "changing rate"),
          "Crash": (None, "unknown instruction", "no code there", "no memory there", "hung")}
HEXADECIMAL = ("FlashWrong", "SoundRegister", "RadioPort", "RadioVersion", "MicrophoneBefore", "CrashPlace", "CrashTrail")


def names():
    body = re.search(r"pub enum Note \{(.*?)\n\}", SOURCE.read_text(), re.S)[1]
    body = re.sub(r"//.*", "", body)
    return dict(enumerate(re.findall(r"(\w+)(?: = 1)?,", body), 1))


def place(word):
    """Where the log is, from the word at LOG_PLACE; nothing before the program has started."""
    found = int.from_bytes(word, "little")
    return found if 0x804000 <= found < 0x828000 - LOG_SIZE and found % 4 == 0 else None


def read_log(data):
    """The entries as (hundredths of a second, name, value)."""
    magic, count = struct.unpack_from("<4sI", data)
    if magic != b"LOG1": raise RuntimeError("the program left no log")
    known, most = names(), (len(data) - 8) // 8
    entries = list(struct.iter_unpack("<2I", data[8:8 + 8 * min(count, most)]))
    if count > most:
        start = most - TURNING
        oldest = start + (count - start) % TURNING
        entries = entries[:start] + entries[oldest:] + entries[start:oldest]
    return [(moment >> 8, known.get(moment & 0xFF), value) for moment, value in entries]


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
