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


def correct(levels, wanted, frequencies, weights, count=4, most=3.0, least=-9.0, sharpest=5.0):
    """The `count` filters, as (hertz, dB, q), that bring `levels` closest to `wanted`.

    Cuts more willingly than it rises: a hole is often a reflection, that no filter fills."""
    limits = np.array([[np.log2(frequencies[0]), np.log2(frequencies[-1])], [least, most], [np.log2(0.5), np.log2(sharpest)]])
    error = levels - wanted

    def total(places):
        return sum((gain(peak(2 ** f, g, 2 ** q), frequencies) for f, g, q in places), np.zeros(len(frequencies)))

    def cost(places):
        rest = error + total(places)
        return np.sum(weights * np.where(rest > 0, 1.0, 0.6) * rest**2) + 0.02 * sum(g * g for _, g, _ in places)

    places = []
    for _ in range(count):
        rest = smooth(error + total(places), frequencies, 0.3) * np.sqrt(weights)
        worst = int(np.argmax(np.abs(rest)))
        places.append(np.array([np.log2(frequencies[worst]), np.clip(-rest[worst], least, most), 1.0]))
        steps = np.array([0.3, 2.0, 0.7])
        best = cost(places)
        while steps[1] > 0.05:
            better = False
            for place in places:
                for i in range(3):
                    for sign in (1, -1):
                        old = place[i]
                        place[i] = np.clip(old + sign * steps[i], *limits[i])
                        now = cost(places)
                        if now < best - 1e-9:
                            best, better = now, True
                        else:
                            place[i] = old
            if not better:
                steps /= 2
    return [(2 ** f, g, 2 ** q) for f, g, q in places]
