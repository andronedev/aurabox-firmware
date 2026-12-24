"""Write src/taps.rs, the coefficients of the resampler: python3 taps.py"""
from math import pi, sin
from pathlib import Path

TAPS, PHASES, CUT, BETA = 16, 32, 0.92, 7


def bessel(x):
    total = term = 1.0
    for k in range(1, 40):
        term *= (x / 2 / k) ** 2
        total += term
    return total


def tap(t):
    if abs(t) >= TAPS / 2:
        return 0
    window = bessel(BETA * (1 - (t / (TAPS / 2)) ** 2) ** 0.5) / bessel(BETA)
    return window * (CUT if t == 0 else sin(pi * CUT * t) / (pi * t))


def row(phase):
    values = [tap(i - (TAPS / 2 - 1) - phase / PHASES) for i in range(TAPS)]
    return [round(value / sum(values) * 32768 * 0.999) for value in values]


rows = "".join(f"    [{', '.join(map(str, row(phase)))}],\n" for phase in range(PHASES + 1))
Path(__file__).with_name("src").joinpath("taps.rs").write_text(f"""\
//! Coefficients of the resampler: a windowed sinc (Kaiser, beta {BETA}, cut at {CUT} of the
//! band), one row per {PHASES}nd of a sample. Written by `player/taps.py`.

pub const TAPS: usize = {TAPS};
pub const PHASES: usize = {PHASES};

#[rustfmt::skip]
pub static ROWS: [[i16; TAPS]; PHASES + 1] = [
{rows}];
""")
