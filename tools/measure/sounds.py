"""Writes the chosen sounds into the player: /opt/homebrew/bin/python3 tools/measure/sounds.py"""
import json, pathlib

import acoustics as ac

HERE = pathlib.Path(__file__).parent
PLAYER = HERE.parent.parent / "firmware/player/src/sounds.rs"
#: What the converter really runs at, for 44.1 and 48 kHz.
RATES = [44_117.6, 48_076.9]
SOUNDS = [("NORMAL", "goal"), ("BASS_BOOST", "boost")]

lines = [
    "//! The filters of the two sounds, chosen from measurements of the box and by ear.",
    "//! Written by `tools/measure/sounds.py` from `goal.json` and `boost.json`.",
    "",
    "use crate::shaper::Filters;",
    "",
    "/// For 44.1 kHz, then for 48 kHz.",
]
for name, file in SOUNDS:
    filters = json.loads((HERE / f"{file}.json").read_text())["filters"]
    lines += ["#[rustfmt::skip]", f"pub static {name}: [Filters; {len(RATES)}] = ["]
    for rate in RATES:
        lines.append("    [")
        for values in filters:
            words = [f"{round(v * (1 << 29)):_}" for v in ac.design(**values, rate=rate)]
            lines.append(f"        [{', '.join(words)}],")
        lines.append("    ],")
    lines += ["];", ""]
PLAYER.write_text("\n".join(lines).rstrip() + "\n")
