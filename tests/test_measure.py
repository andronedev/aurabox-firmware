"""The measurements, checked on a made-up speaker: /opt/homebrew/bin/python3 tests/test_measure.py"""
import pathlib, sys

import numpy as np

sys.path.insert(0, str(pathlib.Path(__file__).parent.parent / "tools/measure"))
import acoustics as ac

FREQUENCIES = np.geomspace(60, 14_000, 160)
#: What the made-up speaker does to the sound.
FAULTS = [(380, 7, 3.0), (1_500, -4, 1.0), (3_200, 5, 2.0)]


def through(values, x):
    size = 1 << 20
    z = np.exp(-2j * np.pi * np.fft.rfftfreq(size))
    b0, b1, b2, a1, a2 = values
    return np.fft.irfft(np.fft.rfft(x, size) * (b0 + b1 * z + b2 * z * z) / (1 + a1 * z + a2 * z * z), size)[: len(x)]


def speaker(x, noise=1e-3):
    y = x + 0.02 * x**2 / 0.25
    for fault in FAULTS:
        y = through(ac.peak(*fault, rate=ac.RATE), y)
    # Late by the radio, on a clock 60 millionths too fast.
    fine = np.fft.irfft(np.fft.rfft(y), 8 * len(y)) * 8
    t = np.arange(len(x) + ac.RATE) * (1 + 60e-6) - 0.413 * ac.RATE
    return np.interp(8 * t, np.arange(len(fine)), fine, 0, 0) + noise * np.random.default_rng(1).normal(size=len(t))


played = ac.sweep(0.25)
h = ac.impulse(speaker(played), played)
true = sum(ac.gain(ac.peak(*fault), FREQUENCIES) for fault in FAULTS)
found = ac.response(h, FREQUENCIES, cycles=12)
wrong = np.abs(found - true)
print(f"response: at most {wrong.max():.2f} dB wrong, at {FREQUENCIES[wrong.argmax()]:.0f} Hz")
assert wrong.max() < 1.2

# x^2 of a sine: half of it goes to the second harmonic, 0.02 / 2 = -40 dB.
second = np.median(ac.distortion(h, np.geomspace(150, 1_000, 20), 2))
print(f"second harmonic: {second:.1f} dB")
assert -44 < second < -36

rings = ac.ringing(h, np.array([380.0, 800.0]))
print(f"after 4 periods: {rings[0]:.0f} dB at the resonance, {rings[1]:.0f} dB beside it")
# A resonance of quality 4.5 falls by 24 dB in 4 periods.
assert -30 < rings[0] < -20 and rings[0] > rings[1] + 4

# A small speaker: no deep bass, a bump, weak highs.
small = sum(ac.gain(ac.design(*f), FREQUENCIES) for f in [("high_pass", 120, 0, 0.9), ("peak", 2_800, 5, 1.2), ("high_shelf", 7_000, -7, 0.8)])
filters = ac.tailor(small, FREQUENCIES)
after = ac.level_out(small + ac.total(filters, FREQUENCIES), FREQUENCIES) - ac.goal(FREQUENCIES)
heard = (FREQUENCIES > 130) & (FREQUENCIES < 9_000)
print("filters:", ", ".join(f"{f['kind']} {f['hertz']:.0f} Hz {f['gain']:+.1f} dB" for f in filters), f"-> {np.abs(after[heard]).max():.1f} dB at most")
assert np.abs(after[heard]).max() < 2
