"""Makes the test vectors of this folder with ffmpeg. Needs numpy, and macOS for Apple's codec.
Usage: make.py [ffmpeg]

Each stream comes with what a reference decoder makes of it: the mean of the channels, on 16 bits.
AAC packets follow each other in LOAS: 3 bytes of header, of which 13 bits of length, then the packet.
"""
import subprocess, sys
from pathlib import Path

import numpy as np

from random_aac import Stream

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


def reference(name, channels, *args, data):
    samples = np.frombuffer(ffmpeg(*args, "-i", "-", "-f", "f32le", data=data), "<f4").reshape(-1, channels)
    (HERE / f"{name}.pcm").write_bytes((samples.mean(axis=1) * 32768).round().clip(-32768, 32767).astype("<i2").tobytes())


def encode(name, encoder, container, rate, bitrate, seconds):
    raw = ["-f", "s16le", "-ar", str(rate), "-ac", "2", "-i", "-"]
    stream = ffmpeg(*raw, "-c:a", encoder, "-b:a", bitrate, "-f", *container, data=pcm(music(rate, seconds)))
    (HERE / f"{name}.{container[0]}").write_bytes(stream)
    reference(name, 2, "-f", {"latm": "loas"}.get(container[0], container[0]), data=stream)


def adts(frame, rate, channels):
    n = len(frame) + 7
    return bytes([0xFF, 0xF1, 0x40 | rate << 2, channels << 6 | n >> 11, n >> 3 & 255, (n & 7) << 5 | 0x1F, 0xFC]) + frame


def latm(frame, rate, channels):
    """With its whole configuration, in the first version of the syntax."""
    config = [(0, 2), (1, 1), (0, 13), (2, 5), (rate, 4), (channels, 4), (0, 3), (0, 3), (255, 8), (0, 2)]
    length = [(255, 8)] * (len(frame) // 255) + [(len(frame) % 255, 8)]
    text = "".join(format(value, f"0{count}b") for value, count in config + length)
    text += "".join(format(byte, "08b") for byte in frame)
    packet = int(text.ljust(-(-len(text) // 8) * 8, "0"), 2).to_bytes(-(-len(text) // 8), "big")
    return bytes([0x56, 0xE0 | len(packet) >> 8, len(packet) & 255]) + packet


def random(name, decoder, rate, channels, frames, seed, **tools):
    stream = Stream(rate, channels, seed, **tools)
    blocks = [stream.frame(900) for _ in range(frames)]
    (HERE / f"{name}.latm").write_bytes(b"".join(latm(block, rate, channels) for block in blocks))
    reference(name, channels, "-c:a", decoder, "-f", "aac", data=b"".join(adts(block, rate, channels) for block in blocks))


encode("stereo", "sbc", ["sbc"], 44100, "328k", 0.05)
encode("joint", "sbc", ["sbc"], 48000, "480k", 0.04)
encode("music", "aac_at", ["latm", "-smc-interval", "3"], 44100, "256k", 0.06)
random("shaping", "aac", 3, 2, 6, 8, pulses=False, all_middle_side=False)
# ffmpeg and Apple disagree on pulses, and on the sign of intensity when all bands are middle and side:
# the decoder does as Apple.
random("pulses", "aac_at", 4, 2, 6, 24, shaping=False)
