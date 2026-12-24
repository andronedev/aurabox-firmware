# Hardware

Read from the maker's certification photos (2015 sample) and manual; this unit was not opened.

| Part | Finding |
|---|---|
| Main chip | Anyka AK1052C0064 |
| Bluetooth | Realtek RTL8761AT |
| Flash | 2015 sample: 25Q16 (2 MB). This unit declares a 4 MB part (`C8 40 16`), see [USB boot](usb-boot.md) |
| LED board | separate 10x10 board, three 28-pin SM1640 driver chips (named by the original firmware), flat cable, unpopulated test header |
| Main board | one pad labelled "Debug", thermistor on wires, "Aurabox MAIN_PCB" |
| Audio | one 3 inch driver, 5 W, 4 ohm, 60 Hz to 20 kHz |
| Power | 5 V 1 A micro USB, 3.7 V 2000 mAh battery, about 6 h playback |
| Buttons | long press on power = on/off, a momentary switch |
| Input | 3.5 mm aux |

The manual says nothing about an automatic power-off.

The only radio is Bluetooth: the RTL8761AT has no Wi-Fi, and the CE radio report gives the equipment type as Bluetooth. The firmware also carries FM radio code, but no such chip was seen.

## Screen

Read from the original stage 1 (`0x802CCC`, `0x802EA4`, table at `0x805184`).

| Chip | Clock | Data | LEDs |
|---|---|---|---|
| 0 | GPIO 6 | GPIO 50 | 0 to 39 |
| 1 | GPIO 49 | GPIO 48 | 40 to 79 |
| 2 | GPIO 38 | GPIO 1 | 80 to 99 |

LED = `10 * y + 9 - x`. In its chip, LED `n` uses bit `n % 8` of byte `n % 40 / 8 * 3 + colour`, colour 0 to 2 for red, green, blue (order to confirm on the box). Each LED is on or off; a chip has 8 brightness levels for all its LEDs.

The TM1640 datasheet, taken as the equivalent part, gives one 500 us slot per grid, so 8 ms for the whole screen (125 Hz), and a clock of at least 1 MHz.

### Shades

- 2026-12-24, first Rust program on the box: the screen lights up from our code, but shades flickered a lot. They were spread over 15 frames, which the 125 Hz scan turns into 8 Hz at best, and frames were computed too slowly with the caches off (the 20 s demo took over a minute).
- New approach, not seen on the box yet: pure colours are sent once and left alone; a shade repeats its 3 frames within one 500 us slot, which needs about 6,000 frames per second.
- Second test the same day: 441 frames per second, far too slow for shades (the line driver needs a rewrite). A still heart sent once also flickered and looked dim, so shades are not the only cause.

### Main power

**GPIO 41 must be high before the screen is used.** The original firmware raises it at switch-on and lowers it at switch-off; USB boot starts before that, so a program run from RAM has to raise it. Compared on the box on 2026-12-24, same still heart at full brightness: better with it than without. What else it feeds is not known.

### Line order

Chip 2 has its clock and its data in different GPIO banks, so they cannot change together: lower the clock first, then change the data. Otherwise the chip sees a start or a stop.

### Speed

Measured on the box on 2026-12-24. The red heart, sent once, is steady; the orange one still flickers.

| Driver and clock | Pin writes per ms | Frames per second |
|---|---|---|
| Second driver, USB boot clock | not measured | 513 |
| Third driver (6 writes per bit), USB boot clock | 2,240 | 1,596 |
| Same, processor in fast mode | 2,368 | 1,833 |

- A pin write takes about 430 ns and the processor hardly changes it: the bus of the pins is the limit. The next test uses 5 writes per bit and the original application's clock.
- At 1,833 frames per second a slot sees about one frame: the heart was orange in places and red in others. So the picture does follow frames sent between two scans.

### Processor clock

`0x400004`, `0x0802000F` in USB boot (read on the box):

| Bits | Meaning |
|---|---|
| 5:0 | N: PLL = 4N + 180 MHz (240 in USB boot) |
| 12 | starts a PLL change, reads 0 once done |
| 15 | fast mode: processor at PLL / (A + 1), 120 MHz in USB boot. Works on the box |
| 20:17 | A (1 in USB boot). Without fast mode the processor gets half of PLL / (A + 1), 60 MHz in USB boot |

The original application starts with `0x8B6980(228 MHz)`: N = 12, A = 0, so 114 MHz without fast mode. `ram-demo` does the same and puts the USB boot value back at the end. Not tried on the box yet.
