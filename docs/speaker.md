# The speaker program

The whole firmware, run from RAM over USB: nothing is written to the flash. Tested in an emulated box ([`tests/speaker.py`](../tests/speaker.py)).

## On the real box

| Run | Works | Does not |
|---|---|---|
| 2026-12-25, first | screen, buttons, battery, temperature, converter opened and closed, radio reset and its version (RTL8761A, Bluetooth 4.0), end | patch of the radio not read: [first flash command lost](usb-boot.md); converter [twice as fast](audio.md) as thought. Both fixed since, **not yet tried again** |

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
| Protection | 80 Hz high-pass, the original's volume table |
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
| minus and plus together, 3 s | | end of the program (RAM runs only) |

In standby any button wakes the box, and so do the home and music that starts.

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

## Memory

| Address | Size | Content |
|---|---|---|
| `0x800018` | 8 | interrupt vectors, called by the boot ROM |
| `0x800020` | 960 | interrupt stacks |
| `0x800400` | 1 KB | table of pages, for the caches |
| `0x800800` | 13.5 KB | log, lines from and to the radio |
| `0x803E00` | 192 | known phones |
| `0x804040` | 133 KB | program and data |
| `0x825700` | about 5.3 KB | stack, on the boot ROM's |
| `0x827000` | 1.5 KB | buffers of the peripherals |

It is nearly full: `build.sh` prints the sizes, and the log ends with the bytes of stack never used (`StackLeft`).

## Measured in the emulator

| | |
|---|---|
| Processor, music | 60 % in SBC, 66 % in AAC at 48 kHz, counting two cycles per instruction |
| Processor, standby | 0.5 % |
| Pure 1 kHz note | everything else 58 to 61 dB below, at half volume |
| Stack never used | 1.9 KB in AAC, 3.1 KB in SBC |

The emulator follows what these pages say of the chip. It proves the program, not the pages.

## Run it

1. Start the box in USB boot: plugged into the Mac, off, hold **play** and press **power**.
2. `sudo /opt/homebrew/bin/python3 tools/run_ram.py speaker`
3. To end, hold minus and plus together until the screen goes dark, then press Enter. After a red 5, press Enter too. The log is printed and kept in `dumps/`; the phones come back at the next run.
