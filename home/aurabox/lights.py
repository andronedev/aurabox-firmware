"""The music of the home, drawn on ten by ten dots."""

from __future__ import annotations

from collections.abc import Sequence

from .protocol import SIZE, Color

BARS = SIZE
FALL = 1.2
"""Dots a bar loses from one picture to the next: it rises at once and comes down gently."""
HUES = (Color.CYAN, Color.BLUE, Color.MAGENTA, Color.RED, Color.YELLOW, Color.GREEN)
BEATS_IN_A_BAR = 4


class Lights:
    """Bars of one colour with a white tip. The colour turns with the bars of the music, never faster: no strobe."""

    def __init__(self) -> None:
        self._heights = [0.0] * BARS
        self._hue = self._beats = 0

    def beat(self, is_downbeat: bool | None) -> None:
        self._beats += 1
        if is_downbeat or (is_downbeat is None and self._beats >= BEATS_IN_A_BAR):
            self._beats = 0
            self._hue = (self._hue + 1) % len(HUES)

    def spectrum(self, levels: Sequence[int]) -> list[list[int]]:
        """Levels from 0 to 65535, one per bar, the bass first."""
        wanted = [level * SIZE / 65535 for level in levels]
        self._heights = [max(new, old - FALL, 0.0) for new, old in zip(wanted, self._heights, strict=True)]
        rows = [[int(Color.BLACK)] * SIZE for _ in range(SIZE)]
        for x, height in enumerate(map(round, self._heights)):
            for y in range(height):
                rows[SIZE - 1 - y][x] = Color.WHITE if y == height - 1 and height > 1 else HUES[self._hue]
        return rows
