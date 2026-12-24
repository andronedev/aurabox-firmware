"""Read what the speaker program leaves in RAM: its log and the phones it knows."""
import re, struct
from pathlib import Path

LOG, LOG_SIZE = 0x800800, 0x3000
SAVED, SAVED_SIZE = 0x803E00, 0xC0
SOURCE = Path(__file__).parent.parent / "firmware/ram/src/bin/speaker/log.rs"
FAULTS = {"RadioFault": ("silent", "no patch in the flash"), "SoundFault": (None, "opening", "changing rate")}


def names():
    body = re.search(r"pub enum Note \{(.*?)\n\}", SOURCE.read_text(), re.S)[1]
    body = re.sub(r"//.*", "", body)
    return dict(enumerate(re.findall(r"(\w+)(?: = 1)?,", body), 1))


def read_log(data):
    """The entries as (milliseconds, name, value)."""
    magic, count = struct.unpack_from("<4sI", data)
    if magic != b"LOG1": raise RuntimeError("the program left no log")
    known, kept = names(), min(count, 1000)
    return [(ms, known.get(note, note), value) for ms, note, value in struct.iter_unpack("<3I", data[8:8 + 12 * kept])]


def show(entries):
    """One line per moment; counters that repeat are kept for the end."""
    lines, last = [], None
    for ms, name, value in entries:
        text = f"{name} {value:#x}" if name in ("SoundRegister", "RadioPort", "RadioVersion", "MicrophoneBefore") else f"{name} {value}"
        if name in FAULTS: text = f"{name}: {FAULTS[name][value]}"
        if ms // 10 == last: lines[-1] += f", {text}"
        else: lines.append(f"{ms / 1000:8.2f} s  {text}")
        last = ms // 10
    return "\n".join(lines)
