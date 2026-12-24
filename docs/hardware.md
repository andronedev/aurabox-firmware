# Hardware

Read from the maker's certification photos (2015 sample) and manual; this unit was not opened.

| Part | Finding |
|---|---|
| Main chip | Anyka AK1052C0064 |
| Bluetooth | Realtek RTL8761AT |
| Flash | 2015 sample: 25Q16 (2 MB). This unit declares a 4 MB part (`C8 40 16`), see [USB boot](usb-boot.md) |
| LED board | separate 10x10 board, three 28-pin driver chips (reference unreadable), flat cable, unpopulated test header |
| Main board | one pad labelled "Debug", thermistor on wires, "Aurabox MAIN_PCB" |
| Audio | one 3 inch driver, 5 W, 4 ohm, 60 Hz to 20 kHz |
| Power | 5 V 1 A micro USB, 3.7 V 2000 mAh battery, about 6 h playback |
| Buttons | long press on power = on/off, a momentary switch |
| Input | 3.5 mm aux |

The manual says nothing about an automatic power-off.

## Open

- Does it stay on for hours when idle, plugged in, screen off?
- Can it be woken after a full power-off? Not expected over Bluetooth.
- LED driver reference and the flat cable's signals (needs opening the box).
- Commands only the original app or the flash content would reveal.

Sources: download.divoom.com (`aurabox-Specification.rar`, `aurabox-fcc-CE-rohs.rar`), github.com/4serega/aurabox-web, derHeinz/divoom-adapter, d03n3rfr1tz3/hass-divoom.
