# What the box sounds like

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

The candidate (`tools/measure/candidate.json`): high-pass at 80 Hz on top of the usual one, +7.7 dB at 109 Hz, -2.3 dB at 2.9 kHz, +6 dB above 6.8 kHz, and none of the old bass and treble. By ear it is 0.8 dB quieter than sound 3: a fair comparison. **Not yet heard.**

```bash
/opt/homebrew/bin/python3 tools/measure/measure.py listen tools/measure/candidate.json
```
