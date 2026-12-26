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

LED = `10 * y + 9 - x`. In its chip, LED `n` uses bit `n % 8` of byte `n % 40 / 8 * 3 + colour`, colour 0 to 2 for red, green, blue. Each LED is on or off; a chip has 8 brightness levels for all its LEDs.

The TM1640 datasheet, taken as the equivalent part, gives one 500 us slot per grid, so 8 ms for the whole screen (125 Hz), and a clock of at least 1 MHz.

### Colours: eight, no shades

**A pixel shows black, red, green, yellow, blue, magenta, cyan or white. Pictures are sent once, when they change.** Brightness has 8 levels, one setting per chip.

Shades by blinking an LED were tried on the box on 2026-12-24 and dropped:

| Test | Sent | Seen |
|---|---|---|
| Red heart, main power on | once | steady |
| Seven colours, a fading heart, a moving rainbow | once per change | right colours, steady |
| Orange heart | 513, 1,596 and 1,833 frames per second | flickers; at the highest speed orange in places, red in others |
| Orange heart, then orange bars with one grid rewritten per chip, several times faster than a frame | in a loop | both flicker |

- The datasheet (figure 7) lights each grid for one 500 us slot every 8 ms, with its data held for the whole slot. Our reading: an LED takes a new value at most 125 times per second, so sending faster cannot help. The bars agree: with speed as the only problem they would have been steady.
- A shade spread over several scans would blink at 62 Hz or less, and the three chips run on their own clocks, with no way to read where they are in their scan.
- The original firmware refuses a colour above 7 (`0x802D5C`) and also sends a picture only when it changes.

### Main power

**GPIO 41 must be high before the screen is used.** The original firmware raises it at switch-on and lowers it at switch-off; USB boot starts before that, so a program run from RAM has to raise it. Compared on the box on 2026-12-24, same still heart at full brightness: better with it than without. What else it feeds is not known.

### Line order

Chip 2 has its clock and its data in different GPIO banks, so they cannot change together: lower the clock first, then change the data. Otherwise the chip sees a start or a stop.

### Speed

A pin write takes about 430 ns at the USB boot clock (2,240 per ms), and 2,368 per ms with the processor twice as fast: the bus of the pins is the limit. A whole picture takes about 0.6 ms, against 8 ms for a scan.

### Processor clock

`0x400004`, `0x0802000F` in USB boot (read on the box):

| Bits | Meaning |
|---|---|
| 5:0 | N: PLL = 4N + 180 MHz (240 in USB boot) |
| 12 | starts a PLL change, reads 0 once done |
| 15 | fast mode: processor at PLL / (A + 1), 120 MHz in USB boot. Works on the box, and the speaker program needs it: at 60 MHz music took 90 to 97 % of its time |
| 20:17 | A (1 in USB boot). Without fast mode the processor gets half of PLL / (A + 1), 60 MHz in USB boot |

The original application starts with `0x8B6980(228 MHz)`: N = 12, A = 0, so 114 MHz without fast mode. Tried once from RAM on 2026-12-24: the two scenes were shown, but the tool then stopped on a USB pipe error before reading the speeds. Cause not known: the clock change, or the tool speaking to the box while the program ran. The RAM programs no longer change the clock and the tool now waits for the program to end.

## Inputs

Read from the original firmware, then checked on the box on 2026-12-24 with `inputs`, a RAM program: every button seen, the battery at 4,150 mV while plugged in, the thermistor at 1,637 mV (25.5 C, not compared with a thermometer yet). Over 40 s the readings moved by 8 mV and 2 mV.

| Input | Where | Meaning |
|---|---|---|
| Power button | GPIO 20, high when pressed, read in `0x40009C` | first from the left |
| Play button | GPIO 16, low when pressed | second |
| Minus button | GPIO 0, low when pressed | third |
| Plus button | GPIO 15, low when pressed | fourth |
| Light button | GPIO 2, high when pressed | fifth |
| Plugged in | `0x400098` bit 23, "GPIO 19" for the original firmware | 1 = external power (0 not seen yet) |
| Cable in the 3.5 mm input | GPIO 42, `0x400098` bit 20 | 1 = something is in. Read from the original (`0x803510`, checked every 50 ms), **not tried on the box** |
| Battery | slow converter, `0x400070` bits 19:10, x 4500 / 1024 mV | empty below 3,600 mV, full from 3,920 mV, 6 steps (`0x82DA3C`) |
| Thermistor | slow converter, `0x400070` bits 9:0, x 3300 / 1024 mV | (23438 - 10 mV) / 277 in Celsius, average of 8 readings (`0x82D15C`) |

- The order on the case comes from the test, the names from the manual.
- USB boot starts when any button but power is held at power on (`0x89983A`), with the box plugged in.
- A conversion (`0x8033F4`, `0x803450`): power on with `0x400008` bit 3 set and `0x400094` bit 0 cleared, choose the input in `0x400094` (`0x142` battery, `0x20` thermistor), start with `0x400064` bit 10, wait for `0x400070` bit 30.
- This converter is not the one of the microphone. The original application sets it up just before it enters USB boot (`0x8997FE`), so our RAM program only starts conversions.
