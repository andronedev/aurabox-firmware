# The speaker program

The whole firmware, run from RAM over USB: nothing is written to the flash. Tested in an emulated box ([`tests/speaker.py`](../tests/speaker.py)).

## On the real box

| Run | Works | Does not |
|---|---|---|
| 2026-12-25, first | screen, buttons, battery, temperature, converter opened and closed, radio reset and its version (RTL8761A, Bluetooth 4.0), end | patch of the radio not read: [first flash command lost](usb-boot.md); converter [twice as fast](audio.md) as thought. Both fixed since |
| 2026-12-25, third | phone paired without a code, AAC at 44.1 kHz, 95 s of music without a lost packet, buttons, standby, the phone back in 0.6 s and the box woken by the music. Clear sound, the voices well heard | flat, hollow, little bass: no equaliser yet. Processor busy 90 to 97 % of the time, 27 then 44 blocks missing (10 and 16 ms): it was left at [60 MHz](hardware.md). Three sounds and 120 MHz since |
| 2026-12-25, fourth | the known phone back 0.3 s after the radio is ready, 3 min 50 s of AAC without a lost packet or a missing block, processor 54 % busy, the three sounds changed live, clock given back to USB boot | sound 3 liked best, but the box does not fill the room yet: see the sounds refused below. The first flash command after a cold start has still not been met again (`FlashTries` 1) |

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
| Tone | three sounds, below |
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
| plus and light together | next sound, its number on the screen | |
| minus and plus together, 3 s | | end of the program (RAM runs only) |

In standby any button wakes the box, and so do the home and music that starts.

## Three sounds

Compared live, from what the listener said the time before (`player::shaper`). dB added at 50 of 127, high-pass included:

| Hz | 40 | 50 | 60 | 80 | 100 | 150 | 200 | 370 | 1500 | 10000 |
|---|---|---|---|---|---|---|---|---|---|---|
| 3, liked | -2.5 | 1.0 | 3.5 | 6.3 | 7.3 | 6.2 | 2.9 | -3.0 | 0.3 | 2.2 |
| 6, deeper | 6.3 | 8.8 | 9.9 | 10.0 | 9.4 | 6.8 | 3.2 | -3.0 | 0.3 | 2.2 |
| 7, deeper and stronger | 9.4 | 13.5 | 15.6 | 15.3 | 13.9 | 9.3 | 4.6 | -2.6 | 0.3 | 2.2 |

- **Depth follows the volume**: the high-pass is at 50 Hz up to step 8 of 16, 65 Hz up to step 12, then 80 Hz. At a usual volume the driver has a lot left to give; at the top nothing, and all three sound the same.
- **Safety**: under 170 Hz a deep sound never asks for more than half of the full scale, close to what the original gave at 60 to 70 Hz at its loudest. When the sum asks for too much, only what was added gives way, in less than 1 ms, and comes back in half a second.
- The dip around 370 Hz is where a small box sounds hollow.
- Set by ear and by the numbers of the original ([sound](audio.md)), never measured.

Sound 7 can be changed while it plays, over the home's commands: four filters, the bass and the treble.

Tried on 2026-12-25 and refused:

| Sound | Verdict |
|---|---|
| 1, as recorded; 2, +6 dB of bass | flat; 3 is better |
| 4, harmonics of the notes too low for the driver (as [these](https://acris.aalto.fi/ws/portalfiles/portal/51973173/Eloi2020_Virtual_bass_DAFx2020.pdf)) | acceptable, but less fine: it changes the music |
| 5, the same with quiet passages brought up | cheap, "takes you out of the music" |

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
| `E6` sound | 0, 1, 2 for sounds 3, 6, 7 | |
| `E7` tune sound 7 | place, then five 32-bit numbers, low byte first. Places 0 to 3: b0, b1, b2, a1, a2 of a filter, out of 2^29. Place 4: bass, then treble, out of 1024 | |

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
| Processor, music | 67 to 75 %, 83 % with every filter at 48 kHz, at 120 MHz and two cycles per instruction. The box needs less: 54 % where the emulator said 63 |
| Processor, standby | 0.5 % |
| Pure 1 kHz note | everything else 58 to 61 dB below, at half volume |
| Stack never used | 1.8 KB in AAC, 3 KB in SBC |

The emulator follows what these pages say of the chip. It proves the program, not the pages.

## Run it

1. Start the box in USB boot: plugged into the Mac, off, hold **play** and press **power**.
2. `sudo /opt/homebrew/bin/python3 tools/run_ram.py speaker`
3. To end, hold minus and plus together until the screen goes dark, then press Enter. After a red 5, press Enter too. The log is printed and kept in `dumps/`; the phones come back at the next run.
