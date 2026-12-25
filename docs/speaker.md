# The speaker program

The whole firmware, run from RAM over USB: nothing is written to the flash. Tested in an emulated box ([`tests/speaker.py`](../tests/speaker.py)).

## On the real box

| Run | Works | Does not |
|---|---|---|
| 2026-12-25, first | screen, buttons, battery, temperature, converter opened and closed, radio reset and its version (RTL8761A, Bluetooth 4.0), end | patch of the radio not read: [first flash command lost](usb-boot.md); converter [twice as fast](audio.md) as thought. Both fixed since |
| 2026-12-25, third | phone paired without a code, AAC at 44.1 kHz, 95 s of music without a lost packet, buttons, standby, the phone back in 0.6 s and the box woken by the music. Clear sound, the voices well heard | flat, hollow, little bass: no equaliser yet. Processor busy 90 to 97 % of the time, 27 then 44 blocks missing (10 and 16 ms): it was left at [60 MHz](hardware.md). Three sounds and 120 MHz since |
| 2026-12-25, fourth | the known phone back 0.3 s after the radio is ready, 3 min 50 s of AAC without a lost packet or a missing block, processor 54 % busy, the three sounds changed live, clock given back to USB boot | sound 3 liked best, but the box does not fill the room yet: see the sounds refused below. The first flash command after a cold start has still not been met again (`FlashTries` 1) |
| 2026-12-25, last | about 10 min of loud music without the cable, on the battery, in another room (told by the listener) | the log is lost once the cable is pulled |

## What it does

| Need | How |
|---|---|
| Pair a phone | no code; open for 3 minutes, at the first start by itself, later by holding play |
| Come back | the box calls its last phones when it wakes; a phone that calls is answered within 160 ms of listening |
| Phones kept | 8, with their keys |
| Sound | AAC-LC (first choice) or SBC up to bitpool 94, 44.1 or 48 kHz, mixed to mono |
| Waiting line | 150 ms; the delay is told to the phone, for videos |
| Clocks | the box follows the phone's by resampling, at most 0.2 % |
| Lost packets | hidden by a short fade, no click |
| Tone | normal or bass boost, below |
| Protection | 80 Hz high-pass, the original's volume table, no more bass than the converter has room for |
| Two phones | both connected, one heard |
| Original application | its serial port and commands still work, see below |
| Microphone | no hands-free profile; every register write is checked |

## Buttons

| Button | Short | Long (1 s) |
|---|---|---|
| power | battery level | standby |
| play | play, pause | pairing |
| minus, plus | volume | previous, next |
| light | next view | brightness |
| plus and light together | bass boost on or off, its shape on the screen | |
| minus and plus together, 3 s | | end of the program (RAM runs only) |

In standby any button wakes the box, and so do the home and music that starts.

## Normal and bass boost

Light and plus together switch the bass boost (`player::shaper`). It starts without. Both come from the [measurements](acoustics.md); the filters are written into `player/src/sounds.rs` by `tools/measure/sounds.py`. dB added at step 8 of 16:

| Hz | 40 | 80 | 100 | 125 | 160 | 350 | 1000 | 3400 | 10000 |
|---|---|---|---|---|---|---|---|---|---|
| Normal | -21.5 | 3.5 | 8.2 | 7.7 | 4.7 | 0.8 | -0.2 | -4.2 | 9.8 |
| Bass boost, **not yet heard** | -20.5 | 5.5 | 10.7 | 12.2 | 9.3 | 2.2 | 0 | -4.2 | 9.8 |

- **More bass when it is quiet**, normal sound only, **not yet heard**: +4 dB around 106 Hz up to step 4, +2 dB at step 6, nothing from step 8. The ear loses the bass first, and the driver has some left to give.
- **Less of everything when it is loud**: from step 11 the highs, and from step 10 the bass, shrink to what the converter has room for. When the sum still asks for too much, the bass alone gives way, in less than 1 ms, and comes back in half a second.
- **Two high-passes**, near 80 Hz, always there: under 90 Hz the driver invents more than it plays.

A third sound is only reached by the home's commands, to be tuned while it plays: four free filters, the first three kinds in the order of the others.

Tried on 2026-12-25:

| Sound | Verdict |
|---|---|
| 1, as recorded; 2, +6 dB of bass | flat |
| 3, +10 dB of bass | best of the first ones, clean bass |
| 4, harmonics of the notes too low for the driver (as [these](https://acris.aalto.fi/ws/portalfiles/portal/51973173/Eloi2020_Virtual_bass_DAFx2020.pdf)) | acceptable, but less fine: it changes the music |
| 5, the same with quiet passages brought up | cheap, "takes you out of the music" |
| 6, high-pass down to 50 Hz (+9.9 dB at 60 Hz) | acceptable, not for every day |
| 7, the same with +5 dB at 62 Hz (+15.6 dB at 60 Hz) | far too much, the box blows. A bass boost between 6 and 7 was asked for |
| `soft.json`, first one made from the measurements | not chosen |
| `goal.json`, closest to the goal | **chosen on 2026-12-26: now the normal sound** |

## Red digits

| Digit | Meaning |
|---|---|
| 1 | the radio does not answer, after two tries |
| 2 | the flash is silent, or the radio's patch is not where expected |
| 4 | the sound converter did not open |
| 5 | it crashed or hung, and gives the box back |

## When it goes wrong

A program from RAM that hangs would leave a dead box until the power is cut, with nothing to learn from it. So `board::rescue` abandons it and `main` goes on: sound off, radio off, red 5, log kept, box back in USB boot.

| Caught | How |
|---|---|
| unknown instruction, no code or no memory there | the processor's exceptions; a Rust panic is built as an unknown instruction |
| 10 s without a turn of the main loop | the tick |
| an interrupt of the radio that never ends | cut after 500 in half a millisecond, the tick goes on alone (`RadioStorms`) |
| a tick that does not come | nothing is started (`NoTick`) |

The log then has `Crash`, `CrashPlace` and the last calls (`CrashTrail`): addresses to look up in the program of the same build with `llvm-objdump -d -C`.

## Commands

Original application, over the serial port ([format](bluetooth.md)): volume, play state, clock, brightness, view, lamp colour, pictures and animations. Not kept: alarms, sleep timer, temperature unit; the box refuses them.

The home, over its own channel (L2CAP `0x1001`, encrypted, no framing) or the serial port:

| Command | Data | Answer |
|---|---|---|
| `E0` power | 0 standby, 1 on | |
| `E1` state | | format 1, on, volume (0 to 127), playing, view, battery level, plugged in, degrees, links, pairing |
| `E2` pairing | 0, 1 | |
| `E3` play or pause, `E4` next, `E5` previous | | |
| `E6` sound | 0 normal, 1 bass boost, 2 the one to tune | |
| `E7` tune the third sound | place, 0 to 3, then five 32-bit numbers, low byte first: b0, b1, b2, a1, a2 of a filter, out of 2^29 | |

## Memory

| Address | Size | Content |
|---|---|---|
| `0x800018` | 8 | interrupt vectors, called by the boot ROM |
| `0x800020` | 960 | interrupt stacks |
| `0x800400` | 1 KB | table of pages, for the caches |
| `0x800800` | 13.5 KB | log (304 notes), lines from and to the radio, state of the radio |
| `0x803E00` | 192 | known phones |
| `0x804040` | 134 KB | program and data |
| `0x825800` | about 5 KB | stack, on the boot ROM's |
| `0x827000` | 1.5 KB | buffers of the peripherals |

It is nearly full: `build.sh` prints the sizes, and the log ends with the bytes of stack never used (`StackLeft`).

## Measured in the emulator

| | |
|---|---|
| Processor, music | 68 to 76 %, at 120 MHz and two cycles per instruction. The box needs less: 54 % where the emulator said 63 |
| Processor, standby | 0.5 % |
| Pure 1 kHz note | everything else 58 to 61 dB below, at half volume |
| Stack never used | 1.8 KB in AAC, 3 KB in SBC |

The emulator follows what these pages say of the chip. It proves the program, not the pages.

## Run it

1. Start the box in USB boot: plugged into the Mac, off, hold **play** and press **power**.
2. `sudo /opt/homebrew/bin/python3 tools/run_ram.py speaker`
3. To end, hold minus and plus together until the screen goes dark, then press Enter. After a red 5, press Enter too. The log is printed and kept in `dumps/`; the phones come back at the next run.
