# The speaker program

What the box does, button by button, and what is inside. Two builds, the same but for [phone calls](calls.md).

## Buttons

From left to right.

| Button | Short | Long (1 s) |
|---|---|---|
| power | battery level | standby |
| play | play, pause | pairing |
| minus, plus | volume | previous, next |
| light | next view | menu |
| light and plus together | bass boost on or off | |

In standby any button wakes the box, and so do a phone that plays, a cable plugged in, the alarm and a [command](protocol.md). On the battery, 15 minutes of standby switch it off; the alarm still wakes it.

| While | |
|---|---|
| the alarm rings | power stops it, any other button gives 9 more minutes |
| the 3.5 mm input plays | play silences it, play again brings it back |
| a phone rings (build with calls) | play answers, power refuses |

## Menu

![The menu](images/menu.png)

Long press on **light**. Minus and plus choose, then change; light or play goes in and to the next field; power, or a long press on light, leaves. It closes alone after 15 s.

| Item | Choices |
|---|---|
| brightness | 8 levels |
| sound | normal, bass boost |
| lamp | 7 colours |
| sleep | off or a number of minutes; the sound fades out at the end |
| alarm | hour, minute, on or off |
| clock | hour, minute, 12 or 24 hours |
| unit | Celsius, Fahrenheit |

Settings and phones are kept in the flash, in two copies written in turn, and only while nothing plays.

## Views

![The views](images/views.gif)

Light goes from one to the next: clock, temperature, song, music, pulse, fire, rain, forest, rainbow, party, lamp. The sunrise comes with the alarm: the screen brightens, then the ring grows.

| View | With music |
|---|---|
| song | minutes over seconds, and a column that fills as the song goes. The title in white, then the artist in cyan, go by at the start and every 30 s. A note that jumps on the beat when the phone tells nothing |
| music | ten columns, one octave each, from the bass on the left |
| pulse | a shape as large as the sound is loud, a white ring on each beat, new colours every four |
| fire | flames as high as the notes under them, higher on the beat |
| party | one step on each beat |

A new title also goes by once over music and pulse. Time and names are what the phone gives: some applications give none. The names are **not in the build with calls**, which has no memory left for them; nor are letters outside of the font, such as Chinese ones.

**How it listens.** Each octave is compared with its own last 8 seconds, so a loud song does not fill the screen and a quiet one still moves. The beat is found from what comes back at a regular pace, 75 to 187 per minute, after a few seconds; a faster song is counted at half. On eight songs a column was at the top in 3 to 20 % of the pictures, against 54 to 99 % before.

![Notices](images/notices.png)

## Sound sources

| Source | How |
|---|---|
| Phones | paired without a code. Open for 3 minutes at the first start, later by holding play. 8 remembered, 2 connected, one heard. The box calls its last phones when it wakes |
| Codecs | AAC-LC first, or SBC up to bitpool 94; 44.1 or 48 kHz, mixed to mono |
| 3.5 mm input | plugging a cable plays it and pauses the phone. **The last one to start is heard**: a phone that plays takes over, the cable comes back after. About 70 ms late (computed) |
| Waiting line | 150 ms for Bluetooth, told to the phone so that videos stay in step. Shorter for the finest settings of SBC, which fill the memory first |
| Clocks | the box follows the phone's by resampling, at most 0.2 % |
| Lost packets | hidden by a short fade, no click |

## Normal and bass boost

Light and plus together switch the bass boost (`player::shaper`). It starts without. Both come from the [measurements](acoustics.md); the filters are written into `player/src/sounds.rs` by `tools/measure/sounds.py`. dB added at step 8 of 16:

| Hz | 40 | 80 | 100 | 125 | 160 | 350 | 1000 | 3400 | 10000 |
|---|---|---|---|---|---|---|---|---|---|
| Normal | -21.5 | 3.5 | 8.2 | 7.7 | 4.7 | 0.8 | -0.2 | -4.2 | 9.8 |
| Bass boost, **not yet heard** | -20.5 | 5.5 | 10.7 | 12.2 | 9.3 | 2.2 | 0 | -4.2 | 9.8 |

- **More bass when it is quiet**, normal sound only, **not yet heard**: +4 dB around 106 Hz up to step 4, +2 dB at step 6, nothing from step 8. The ear loses the bass first, and the driver has some left to give.
- **Less of everything when it is loud**: from step 11 the highs, and from step 10 the bass, shrink to what the converter has room for. When the sum still asks for too much, the bass alone gives way, in less than 1 ms, and comes back in half a second.
- **Two high-passes**, near 80 Hz, always there: under 90 Hz the driver invents more than it plays.

A third sound is only reached by [commands](protocol.md#sound), to be tuned while it plays: four free filters.

### Sounds tried on 2026-12-25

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

## Memory

The chip has 160 KB, and the program lives in it whole.

| Address | Content |
|---|---|
| `0x800018` | interrupt vectors, called by the boot ROM |
| `0x800020` | interrupt stacks |
| `0x800400` | table of pages, for the caches |
| `0x800800` | lines from and to the radio, state, a little code |
| `0x803E00` | known phones, count of crashes, how the program was started |
| `0x804040` | program and data, then the log |
| up to `0x826F00` | stack, on the boot ROM's |
| `0x827000` | buffers of the serial port, the sound, the recorder |

It is nearly full. The tests fail when less than 600 bytes of stack were never used; the lowest seen is 1308, and 712 with calls.

## Tested in a simulated box

[`tests/speaker.py`](../tests/speaker.py) runs the real program in an emulated chip, with a simulated phone.

| | |
|---|---|
| Processor, music | 71 to 80 %, at 120 MHz and two cycles per instruction. The real box needs less: 54 % where the emulator said 63 |
| Processor, 3.5 mm input | 53 % |
| Processor, standby | 0.7 % |
| Pure 1 kHz note | everything else 57 to 60 dB below; 55 dB through the input |

The emulator follows what these pages say of the chip. It proves the program, not the pages.

## On the real box

From the RAM, nothing written, until the last line.

| Run | Works | Does not |
|---|---|---|
| 2026-12-25, first | screen, buttons, battery, temperature, converter opened and closed, radio reset and its version (RTL8761A, Bluetooth 4.0), end | patch of the radio not read: [first flash command lost](usb-boot.md); converter [twice as fast](audio.md) as thought. Both fixed since |
| 2026-12-25, third | phone paired without a code, AAC at 44.1 kHz, 95 s of music without a lost packet, buttons, standby, the phone back in 0.6 s and the box woken by the music. Clear sound, the voices well heard | flat, hollow, little bass: no equaliser yet. Processor busy 90 to 97 % of the time, 27 then 44 blocks missing (10 and 16 ms): it was left at [60 MHz](hardware.md). Three sounds and 120 MHz since |
| 2026-12-25, fourth | the known phone back 0.3 s after the radio is ready, 3 min 50 s of AAC without a lost packet or a missing block, processor 54 % busy, the three sounds changed live, clock given back to USB boot | sound 3 liked best, but the box does not fill the room yet: see the sounds refused below. The first flash command after a cold start has still not been met again (`FlashTries` 1) |
| 2026-12-25, last | about 10 min of loud music without the cable, on the battery, in another room (told by the listener) | the log is lost once the cable is pulled |
| 2026-12-26, installed | the way back rehearsed, then the program written for good. It starts from the flash; menu, views and animations used and liked (told by the owner) | the views of the music were always full. Rewritten since, see [views](#views) |

Not yet tried on the real box: the song, its names and the beat, the alarm, the sleep timer, the settings kept in the flash, the 3.5 mm input, calls.

## Try it without installing

It runs from the RAM and is gone when the box is switched off.

1. Start the box in [USB boot](install.md#usb-boot).
2. `sudo .venv/bin/python tools/run_ram.py speaker`
3. To end, hold minus and plus together until the screen goes dark (3 s), then press Enter. The log is printed and kept in `dumps/`.
