"""Random but valid AAC-LC frames that use every tool, where real encoders keep to a few."""
import random, re
from math import log2
from pathlib import Path

SOURCE = Path(__file__).parents[2] / "src/aac"
LONG, START, SHORT, STOP = range(4)
NEXT = {LONG: [LONG, LONG, START], START: [SHORT], SHORT: [SHORT, STOP], STOP: [LONG, START]}
ESCAPE, NOISE, INTENSITY = 11, 13, (14, 15)
LARGEST = {1: 1, 2: 1, 3: 2, 4: 2, 5: 4, 6: 4, 7: 7, 8: 7, 9: 12, 10: 12}


def numbers(text): return [int(x, 0) for x in re.findall(r"0x[0-9a-f]+|\d+", text)]


def codebooks():
    """The codes of each symbol, from the tables of the decoder."""
    books = []
    for counts, symbols in re.findall(r"Codebook::new\(\s*&\[(.*?)\],\s*&\[(.*?)\]", (SOURCE / "codebooks.rs").read_text(), re.S):
        code, symbols, book = 0, iter(numbers(symbols)), {}
        for length, count in enumerate(numbers(counts), 1):
            for _ in range(count): book[next(symbols)] = format(code, f"0{length}b"); code += 1
            code <<= 1
        books.append(book)
    return books


def band_starts(rate):
    text = (SOURCE / "bands.rs").read_text()
    tables = {name: numbers(v) for name, v in re.findall(r"static (\w+): \[u16; \d+\] =\s*\[(.*?)\];", text, re.S)}
    return [tables[name] for name in re.findall(r"bands\(&(\w+), &(\w+),", text)[rate]]


*SPECTRAL, SCALE_FACTORS = codebooks()


class Bits:
    def __init__(self): self.text = ""
    def put(self, value, count): self.text += format(value, f"0{count}b") if count else ""; assert 0 <= value < 1 << count
    def put_change(self, change): self.text += SCALE_FACTORS[change + 60]
    def bytes(self): return bytes(int(self.text[i : i + 8].ljust(8, "0"), 2) for i in range(0, len(self.text), 8))


class Stream:
    """`noise`, `shaping`, `pulses` and `all_middle_side` allow what the reference decoders do not agree on."""

    def __init__(self, rate, channels, seed, noise=False, shaping=True, pulses=True, all_middle_side=True):
        self.random, self.channels, self.sequences = random.Random(seed), channels, [LONG, LONG]
        self.long, self.short = band_starts(rate)
        self.noise, self.shaping, self.pulses, self.all_middle_side = noise, shaping, pulses, all_middle_side

    def frame(self, longest):
        """One `raw_data_block`, of a limited number of bytes."""
        while True:
            before, bits = list(self.sequences), Bits()
            self.element(bits)
            if len(bits.text) <= 8 * longest: return bits.bytes()
            self.sequences = before

    def element(self, bits):
        chance = self.random.random
        bits.put(self.channels - 1, 3); bits.put(0, 4)
        if self.channels == 1: self.channel(bits, None, 0)
        elif self.sequences[0] == self.sequences[1] and chance() < 0.75:
            bits.put(1, 1)
            layout = self.layout(bits, 0)
            self.sequences[1] = self.sequences[0]
            mask = self.random.choice([0, 1, 1, 2] if self.all_middle_side else [0, 1])
            bits.put(mask, 2)
            if mask == 1:
                for _ in range(layout[2] * len(layout[3])): bits.put(self.random.randint(0, 1), 1)
            self.channel(bits, layout, 0); self.channel(bits, layout, 1)
        else: bits.put(0, 1); self.channel(bits, None, 0); self.channel(bits, None, 1)
        fill = self.random.choice([0, 3, 20])
        bits.put(6, 3); bits.put(min(fill, 15), 4)
        if fill >= 15: bits.put(fill - 14, 8)
        for _ in range(fill): bits.put(0, 8)
        bits.put(7, 3)

    def layout(self, bits, channel):
        sequence = self.sequences[channel] = self.random.choice(NEXT[self.sequences[channel]])
        starts = self.short if sequence == SHORT else self.long
        bands, groups = self.random.choice([len(starts) - 1, self.random.randrange(len(starts))]), [1]
        bits.put(0, 1); bits.put(sequence, 2); bits.put(self.random.randint(0, 1), 1)
        if sequence == SHORT:
            bits.put(bands, 4)
            for _ in range(7):
                same = self.random.randint(0, 1); bits.put(same, 1)
                if same: groups[-1] += 1
                else: groups.append(1)
        else: bits.put(bands, 6); bits.put(0, 1)
        return sequence, starts, bands, groups

    def channel(self, bits, shared, channel):
        r, side, scales, lines = self.random, Bits(), Bits(), []
        sequence, starts, bands, groups = shared or self.layout(side, channel)
        shaping = self.shaping and r.random() < 0.5
        level = r.uniform(15, 17 if shaping else 20) - (3 if sequence == SHORT else 0)
        gain = r.randint(80, 200)
        last, position, noise = gain, 0, None
        choices = [0, *range(1, 12)] + [*INTENSITY] * bool(channel and shared) + [NOISE] * self.noise
        for windows in groups:
            books, book = [], r.randint(1, 11)
            for band in range(bands):
                if r.random() < 0.4: book = r.choice(choices)
                books.append(book)
                width = starts[band + 1] - starts[band]
                if book in INTENSITY:
                    change = r.randint(max(-10, -20 - position), min(10, 20 - position)); position += change
                    scales.put_change(change)
                elif book == NOISE:
                    target = int(4 * level + 2 * log2(width))
                    if noise is None: noise = max(gain - 90 - 256, min(gain - 90 + 255, target)); scales.put(noise - gain + 90 + 256, 9)
                    else: change = max(-60, min(60, target - noise)); noise += change; scales.put_change(change)
                elif book:
                    top = LARGEST.get(book) or r.choice([15, 17, 40, 200, 1000, 8191])
                    target = max(0, min(255, int(100 + 4 * level - 16 / 3 * log2(top))))
                    change = max(-60, min(60, target - last)); last += change
                    scales.put_change(change)
                    lines += [(book, [r.randint(-top, top) if r.random() < 0.7 else 0 for _ in range(width)]) for _ in range(windows)]
            self.sections(side, books, 3 if sequence == SHORT else 5)
        bits.put(gain, 8)
        bits.text += side.text + scales.text
        pulses = self.pulses and sequence != SHORT and bands and r.random() < 0.3
        bits.put(int(pulses), 1)
        if pulses:
            count = r.randint(1, 4); bits.put(count - 1, 2); bits.put(r.randrange(min(bands, 30)), 6)
            for _ in range(count): bits.put(r.randint(0, 31), 5); bits.put(r.randint(0, 15), 4)
        bits.put(int(shaping), 1)
        if shaping: self.filters(bits, sequence, len(starts) - 1)
        bits.put(0, 1)
        for book, values in lines: self.lines(bits, book, values)

    def sections(self, bits, books, size):
        while books:
            length = next((i for i, book in enumerate(books) if book != books[0]), len(books))
            bits.put(books[0], 4)
            books = books[length:]
            while length >= (1 << size) - 1: bits.put((1 << size) - 1, size); length -= (1 << size) - 1
            bits.put(length, size)

    def filters(self, bits, sequence, bands):
        r, short = self.random, sequence == SHORT
        for _ in range(8 if short else 1):
            count, left = r.randint(0, 1 if short else 3), bands
            bits.put(count, 1 if short else 2)
            if count: fine = r.randint(0, 1); bits.put(fine, 1)
            for _ in range(count):
                length = r.randint(0, min(left, 15 if short else 63)); left -= length
                order = r.randint(0, 7 if short else 12)
                bits.put(length, 4 if short else 6); bits.put(order, 3 if short else 5)
                if order:
                    compressed = r.randint(0, 1)
                    bits.put(r.randint(0, 1), 1); bits.put(compressed, 1)
                    size = 3 + fine - compressed
                    # Stronger reflections would make sounds out of range.
                    for _ in range(order): bits.put(r.randint(1 - size, size - 1) % (1 << size) if size > 2 else r.choice([0, 1, 3]), size)

    def lines(self, bits, book, values):
        size = 4 if book <= 4 else 2
        signed = book in (1, 2, 5, 6)
        for i in range(0, len(values), size):
            group = values[i : i + size]
            digits = [x if signed else min(abs(x), 16) for x in group]
            width = 16 // size
            bits.text += SPECTRAL[book - 1][sum(x % (1 << width) << 16 - width * (n + 1) for n, x in enumerate(digits))]
            if not signed: bits.text += "".join("1" if x < 0 else "0" for x in group if x)
            for x in group:
                if book == ESCAPE and abs(x) >= 16:
                    length = abs(x).bit_length() - 1
                    bits.text += "1" * (length - 4) + "0"; bits.put(abs(x) - (1 << length), length)
