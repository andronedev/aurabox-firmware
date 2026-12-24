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

Second line driver, on the box on 2026-12-24: 513 frames per second, and the orange heart still flickers while the red one, sent once, is stable. The bit loop now stays in registers (6 pin writes per bit). Whether this is enough has to be measured on the box.

### Processor clock

`0x400004`: bits 5:0 = N, PLL = 4N + 180 MHz; bits 20:17 = A; bit 15 = fast mode. With bit 15 at 0 the processor runs at the slower peripheral clock, with 1 at PLL / (A + 1). Read from the original application, which flips that bit alone in `0x8293D4` and computes the speeds in `0x80488C` and `0x8B6962`. `ram-demo` uses it for its second scene, refuses anything above 200 MHz, and puts the bit back at the end. Not tried on the box yet.
