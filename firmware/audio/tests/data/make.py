"""Makes the test vectors of this folder with ffmpeg. Needs numpy. Usage: make.py [ffmpeg]

Each stream comes with the 16-bit samples ffmpeg decodes from it, channels interleaved.
"""
import subprocess, sys
from pathlib import Path

import numpy as np

FFMPEG = sys.argv[1] if len(sys.argv) > 1 else "ffmpeg"
HERE = Path(__file__).parent


def music(rate, seconds):
    """A chord spread between the channels, a drum and a cymbal."""
    t, noise = np.arange(int(rate * seconds)) / rate, np.random.default_rng(1)
    left, right = np.zeros_like(t), np.zeros_like(t)
    for i, f in enumerate([110, 220, 277.2, 440, 659.3, 880, 1760, 3520, 7040, 14080]):
        note = np.sin(2 * np.pi * f * t + i) / (1 + i / 2)
        left += note * (0.3 + 0.05 * i)
        right += note * (0.8 - 0.05 * i)
    beat = (t * 20) % 1
    both = np.exp(-beat * 6) * np.sin(2 * np.pi * 60 * t) + 0.2 * np.exp(-beat * 20) * noise.normal(size=len(t))
    return np.tanh(np.stack([left + both, right + both])) * 0.8


def ffmpeg(*args, data): return subprocess.run([FFMPEG, "-v", "error", *args, "-"], input=data, stdout=subprocess.PIPE, check=True).stdout


def pcm(samples): return (samples * 32767).round().astype("<i2").T.tobytes()


def sbc(name, rate, channels, bitrate, seconds):
    samples = music(rate, seconds)[:channels]
    raw = ["-f", "s16le", "-ar", str(rate), "-ac", str(channels), "-i", "-"]
    stream = ffmpeg(*raw, "-c:a", "sbc", "-b:a", bitrate, "-f", "sbc", data=pcm(samples))
    (HERE / f"{name}.sbc").write_bytes(stream)
    (HERE / f"{name}.pcm").write_bytes(ffmpeg("-f", "sbc", "-i", "-", "-f", "s16le", data=stream))


sbc("stereo", 44100, 2, "328k", 0.05)
sbc("joint", 48000, 2, "480k", 0.04)
