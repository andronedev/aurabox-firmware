"""What the box understands, as bytes. docs/protocol.md describes it all."""

from __future__ import annotations

import struct
from collections.abc import Sequence
from dataclasses import dataclass
from datetime import datetime
from enum import IntEnum

PSM = 0x1001
SIZE = 10
FULL_VOLUME = 127
STEPS = 16


class View(IntEnum):
    CLOCK, TEMPERATURE, LAMP, MUSIC, FOREST, PARTY, RAINBOW, COUNTDOWN, PULSE, FIRE, RAIN, SONG = range(12)


class Color(IntEnum):
    BLACK, RED, GREEN, YELLOW, BLUE, MAGENTA, CYAN, WHITE = range(8)


Picture = Sequence[Sequence[int]]
"""Ten rows of ten colours, from the top left."""


def volume(step: int) -> bytes:
    """From 0 to 16."""
    return bytes([0x08, min(max(step, 0), STEPS)])


def clock(now: datetime) -> bytes:
    """The weekday counts from Sunday, 1."""
    return bytes([0x18, now.year % 100, now.year // 100, now.month - 1, now.day, now.hour, now.minute, now.second,
                  now.isoweekday() % 7 + 1])


def brightness(level: int) -> bytes:
    return bytes([0x32, level])


def view(name: View) -> bytes:
    return bytes([0x45, name])


def lamp(color: Color) -> bytes:
    return bytes([0x47, color])


def picture(rows: Picture) -> bytes:
    dots = [dot for row in rows for dot in row]
    if len(dots) != SIZE * SIZE:
        raise ValueError(f"{len(dots)} dots instead of {SIZE * SIZE}")
    return bytes([0x44, 0, 0x0A, 0x0A, 4]) + bytes(low | high << 4 for low, high in zip(dots[::2], dots[1::2]))


def power(on: bool) -> bytes:
    return bytes([0xE0, on])


def pairing(on: bool) -> bytes:
    return bytes([0xE2, on])


def sound(place: int) -> bytes:
    """0 normal, 1 bass boost, 2 the one tuned from the home."""
    return bytes([0xE6, place])


GET_STATE, PLAY_PAUSE, NEXT, PREVIOUS, GET_VERSION = b"\xe1", b"\xe3", b"\xe4", b"\xe5", b"\xe8"


@dataclass(frozen=True)
class State:
    is_on: bool
    volume: int
    """From 0 to 127."""
    is_playing: bool
    view: View
    battery: int
    is_plugged: bool
    celsius: int | None
    links: int
    is_pairing: bool
    brightness: int | None = None
    """From 0 to 7. None, as those after it, with version 1.0.0-beta."""
    lamp: Color | None = None
    sound: int | None = None
    has_12_hours: bool | None = None


class Refused(Exception):
    """The box does not know this command, or not with these values."""


def read_answer(answer: bytes) -> tuple[int, bytes]:
    """The command that is answered, and its values."""
    if len(answer) < 3 or answer[0] != 0x04:
        raise ValueError(f"not an answer: {answer.hex(' ')}")
    if answer[2] != 0x55:
        raise Refused(f"{answer[1]:#04x}")
    return answer[1], answer[3:]


def read_state(values: bytes) -> State:
    form, is_on, level, is_playing, name, battery, is_plugged, celsius, links, is_pairing = struct.unpack("<7Bb2B", values[:10])
    if form != 1:
        raise ValueError(f"a state of format {form}")
    settings = (values[10], Color(values[11]), values[12] & 3, bool(values[12] & 4)) if len(values) >= 13 else ()
    return State(bool(is_on), level, bool(is_playing), View(name), battery, bool(is_plugged),
                 None if celsius == -128 else celsius, links, bool(is_pairing), *settings)


def step_of(percent: int) -> int:
    return (percent * STEPS + 50) // 100


def percent_of(level: int) -> int:
    return round(level * 100 / FULL_VOLUME)
