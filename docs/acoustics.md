# What the box sounds like

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/sound-dark.svg">
  <img alt="Our normal sound and the original" src="images/sound.svg">
</picture>

Ours: measured, three passes averaged. Original: the box measured without correction, plus what the original's equaliser does at steps 8 to 11 of its volume (computed). Drawn by `tools/measure/plot.py`.

Measured on 2026-12-26 with the microphone of a MacBook Pro (`tools/measure`), box beside it on a desk, screen towards it, volume 63 of 127, sweeps at a quarter of the full scale. dB against the mean from 300 to 1000 Hz of the box without correction, smoothed over 0.4 octave.

| Hz | 63 | 80 | 100 | 125 | 160 | 250 | 350 | 500 | 800 | 1600 | 3000 | 5000 | 6300 | 8000 | 10000 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Without correction | -29 | -20 | -12 | -7 | -3 | 0 | 0 | 0 | 0 | 0 | 3 | 1 | -3 | -11 | -21 |
| Normal sound (3) | -20 | -11 | -4 | 0 | 2 | -1 | -2 | -1 | -3 | 1 | 5 | 2 | -1 | -9 | -18 |
| Candidate | -28 | -15 | -5 | -1 | 1 | 2 | 1 | 0 | -1 | 0 | 1 | 1 | -2 | -8 | -18 |

Second and third harmonics against the note:

| Hz | 63 | 80 | 100 | 125 | 160 |
|---|---|---|---|---|---|
| Without correction | 18 % | 21 % | 7 % | 6 % | 4 % |
| Normal sound (3) | 71 % | 32 % | 16 % | 13 % | 6 % |
| Bass boost | 200 % | 58 % | 35 % | 21 % | 9 % |
| Candidate | 24 % | 24 % | 20 % | 16 % | 8 % |

- **No resonance of the box** stands out: 160 Hz to 5 kHz within 3 dB, nothing that rings.
- **The hollow was ours**: the bass of sound 3, late by half a turn, takes 3 dB away around 350 Hz, to correct a fault that is not there.
- **Under 90 Hz the driver invents more than it plays.** The bass boost is mostly distortion there.
- **The highs fall fast above 6 kHz** on the side of the screen. The dip near 10 kHz, less deep at 12 kHz, looks like a driver heard from its side (a guess): to try with another side towards the listener.

How far to trust it: two sweeps in a row differ by 0.5 dB on average, 1.8 dB at worst from 300 Hz to 2 kHz. The differences between sounds are sure; the microphone is not calibrated, so the balance between far apart notes is not. One place only, on a desk.

## Candidates

| Sound | What it does | From the goal, 110 Hz to 8 kHz |
|---|---|---|
| 3 | the normal one until then | 2.7 dB on average, 7.9 at most |
| `soft.json` | high-pass at 80 Hz on top of the usual one, +7.7 dB at 109 Hz, -2.3 dB at 2.9 kHz, +6 dB above 6.8 kHz | 1.3 dB, 3.4 at most |
| `goal.json` | high-pass at 77 Hz on top of the usual one, +8 dB at 106 Hz, -3.3 dB at 3.4 kHz, +9 dB above 7.3 kHz | 0.7 dB, 2.9 at most |

The goal (`acoustics.goal`): flat, 2 dB more at 130 Hz, 3 dB less at 10 kHz, nothing asked under 100 Hz.

`goal.json` comes from a loop: measure, correct, measure again, about 25 dB quieter than the first sweeps. It got there in one correction; the three passes that followed agree within 0.25 dB on average, so more passes would teach nothing. As they are heard, the candidates are 0.6 and 1.0 dB quieter than sound 3: a fair comparison. **`goal.json` was chosen by ear**, late and quiet. The +9 dB of highs is the part to doubt: right for this side of the box, perhaps too much for another.

```bash
python3 tools/measure/measure.py approach dumps/measure/loop.json --volume 4 --level 0.04
python3 tools/measure/measure.py listen tools/measure/soft.json tools/measure/goal.json
```

`boost.json` is `goal.json` with +11.5 dB at 118 Hz: wider and higher than the first bass boost, where the driver still plays what it is asked. Computed, neither measured nor heard.

The original firmware's own equaliser (steps 8 to 11, [decoded](audio.md)) would give, computed from the box measured without correction: 4 dB too much from 160 to 250 Hz, then -11 dB at 8 kHz and -21 dB at 10 kHz. 2.0 dB from the goal on average, 8.5 at most.
