"""What a sweep recorded by a microphone says about a speaker. Needs numpy only."""
import numpy as np

RATE = 48_000
LOW, HIGH, SECONDS = 30.0, 18_000.0, 6.0
#: Silence around the sweep: the radio link needs time to start, the room to fall silent.
BEFORE, AFTER = 1.5, 1.0
#: Where the filters of the box run.
BOX_RATE = 44_117.6


def sweep(level, low=LOW, high=HIGH, seconds=SECONDS):
    """A sine that takes as long for every octave: `level` from 0 to 1."""
    t = np.arange(int(seconds * RATE)) / RATE
    k = np.log(high / low)
    x = np.sin(2 * np.pi * low * seconds / k * (np.exp(t * k / seconds) - 1))
    fade = int(0.02 * RATE)
    ramp = np.sin(np.linspace(0, np.pi / 2, fade)) ** 2
    x[:fade] *= ramp
    x[-fade:] *= ramp[::-1]
    return level * np.concatenate([np.zeros(int(BEFORE * RATE)), x, np.zeros(int(AFTER * RATE))])


def impulse(recorded, played):
    """The answer to a click, its peak in the middle. The harmonics come before the peak."""
    size = 1 << int(np.ceil(np.log2(len(recorded) + len(played))))
    x, y = np.fft.rfft(played, size), np.fft.rfft(recorded, size)
    power = np.abs(x) ** 2
    frequencies = np.fft.rfftfreq(size, 1 / RATE)
    inside = (frequencies > LOW) & (frequencies < HIGH)
    # Outside the sweep there is only noise: nothing is made of it.
    floor = np.where(inside, 1e-6, 1.0) * power.max()
    h = np.fft.irfft(y * np.conj(x) / (power + floor), size)
    return np.roll(h, size // 2 - int(np.argmax(np.abs(h))))


def response(h, frequencies, cycles=8.0, shift=0.0, longest=0.25):
    """Level in dB at each frequency, over `cycles` periods, `shift` seconds after the peak.

    The higher the note the shorter the look: the room and the desk weigh less."""
    middle = len(h) // 2 + int(shift * RATE)
    levels = []
    for f in frequencies:
        half = int(min(cycles / f, longest) * RATE / 2)
        n = np.arange(-half, half + 1)
        window = np.cos(np.pi * n / (2 * half + 2)) ** 2
        levels.append(np.abs(np.sum(h[middle + n] * window * np.exp(-2j * np.pi * f * n / RATE))))
    return 20 * np.log10(np.array(levels) + 1e-12)


def spread(h, frequencies, count=16):
    """Level in dB of what is there all the time: the noise of the room."""
    looks = [response(h, frequencies, shift=0.3 * (i - count / 2)) for i in range(count)]
    return 10 * np.log10(np.mean(10 ** (np.array(looks) / 10), axis=0))


def distortion(h, frequencies, harmonic, seconds=SECONDS):
    """Level in dB of a harmonic against its note, for each note."""
    ahead = seconds * np.log(harmonic) / np.log(HIGH / LOW)
    notes = response(h, frequencies)
    return response(h, frequencies * harmonic, cycles=8 * harmonic, shift=-ahead, longest=0.1) - notes


def ringing(h, frequencies, cycles=4.0):
    """How far each note has fallen, in dB, `cycles` periods after its loudest moment."""
    fallen = []
    for f in frequencies:
        levels = [response(h, [f], cycles=3, shift=i / 2 / f)[0] for i in range(17 + int(2 * cycles))]
        loudest = int(np.argmax(levels[:17]))
        fallen.append(levels[loudest + int(2 * cycles)] - levels[loudest])
    return np.array(fallen)


def smooth(levels, frequencies, octaves):
    """Mean over a width in octaves, for frequencies evenly spread."""
    log = np.log2(frequencies)
    weights = np.exp(-0.5 * ((log[:, None] - log[None, :]) / (octaves / 2.355)) ** 2)
    return weights @ levels / weights.sum(1)


def design(kind, hertz, gain=0.0, q=0.707, rate=BOX_RATE):
    """b0, b1, b2, a1, a2 of a filter: "peak", "high_pass", "low_shelf" or "high_shelf"."""
    a = 10 ** (gain / 40)
    w = 2 * np.pi * hertz / rate
    alpha, c = np.sin(w) / 2 / q, np.cos(w)
    slope = 2 * np.sqrt(a) * alpha
    match kind:
        case "peak":
            b, d = [1 + alpha * a, -2 * c, 1 - alpha * a], [1 + alpha / a, -2 * c, 1 - alpha / a]
        case "high_pass":
            b, d = [(1 + c) / 2, -(1 + c), (1 + c) / 2], [1 + alpha, -2 * c, 1 - alpha]
        case "low_shelf":
            b = [a * (a + 1 - (a - 1) * c + slope), 2 * a * (a - 1 - (a + 1) * c), a * (a + 1 - (a - 1) * c - slope)]
            d = [a + 1 + (a - 1) * c + slope, -2 * (a - 1 + (a + 1) * c), a + 1 + (a - 1) * c - slope]
        case "high_shelf":
            b = [a * (a + 1 + (a - 1) * c + slope), -2 * a * (a - 1 + (a + 1) * c), a * (a + 1 + (a - 1) * c - slope)]
            d = [a + 1 - (a - 1) * c + slope, 2 * (a - 1 - (a + 1) * c), a + 1 - (a - 1) * c - slope]
    return np.array([*b, *d[1:]]) / d[0]


def peak(hertz, gain, q, rate=BOX_RATE):
    return design("peak", hertz, gain, q, rate)


def gain(values, frequencies, rate=BOX_RATE):
    """What a filter does, in dB."""
    b0, b1, b2, a1, a2 = values
    z = np.exp(-2j * np.pi * np.asarray(frequencies) / rate)
    return 20 * np.log10(np.abs((b0 + b1 * z + b2 * z * z) / (1 + a1 * z + a2 * z * z)))


def goal(frequencies):
    """Where the levels should be, in dB against the mean from 300 to 1000 Hz: flat, a little
    more bass, highs that go down gently. The bass stops at what the driver plays cleanly."""
    return np.interp(np.log(frequencies), np.log([100, 130, 400, 2_000, 10_000]), [0, 2, 0, 0, -3])


def level_out(levels, frequencies):
    """The levels against their middle."""
    return levels - levels[(frequencies > 300) & (frequencies < 1_000)].mean()


#: The four filters of the box, and between which hertz, dB and q each may go. The first
#: spares the driver what it cannot play; the bass rises no more than it bears.
SHAPES = [
    ("high_pass", (72, 85), (0, 0), (0.7, 1.1)),
    ("peak", (95, 170), (0, 8), (0.4, 1.2)),
    ("peak", (700, 5_000), (-6, 3), (0.5, 3.0)),
    ("high_shelf", (4_500, 9_000), (0, 9), (0.5, 1.2)),
]


def total(filters, frequencies):
    return sum((gain(design(**f), frequencies) for f in filters), np.zeros(len(frequencies)))


def tailor(bare, frequencies, starts=5):
    """The filters that bring a speaker, measured without any, closest to the goal."""
    limits = np.array([pair for _, *pairs in SHAPES for pair in pairs])
    span = limits[:, 1] - limits[:, 0]
    heard = (frequencies > 100) & (frequencies < 9_000)
    wanted = goal(frequencies)

    def filters(place):
        return [dict(kind=kind, hertz=h, gain=g, q=q) for (kind, *_), (h, g, q) in zip(SHAPES, place.reshape(-1, 3))]

    def cost(place):
        change = total(filters(place), frequencies)
        too_deep = np.maximum(0, change[frequencies < 63] - 1)
        return np.sum((level_out(bare + change, frequencies) - wanted)[heard] ** 2) + 3 * np.sum(too_deep**2)

    random = np.random.default_rng(0)
    best, chosen = np.inf, None
    for _ in range(starts):
        place = limits[:, 0] + span * random.random(len(span))
        now, step = cost(place), 0.25
        while step > 0.002:
            better = False
            for i in np.flatnonzero(span):
                for sign in (1, -1):
                    other = place.copy()
                    other[i] = np.clip(other[i] + sign * step * span[i], *limits[i])
                    if (value := cost(other)) < now - 1e-9:
                        place, now, better = other, value, True
            if not better:
                step /= 2
        if now < best:
            best, chosen = now, place
    return [{k: v if k == "kind" else round(float(v), 3) for k, v in f.items()} for f in filters(chosen)]
