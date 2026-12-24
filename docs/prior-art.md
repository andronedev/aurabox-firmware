# Prior art

https://github.com/nataloko/MyTimeBox is a full custom firmware for the Divoom Timebox Evo, built on the AK1052D. One author, two clocks, personal use only (BTstack licence). It must not be flashed on the Aurabox:

| | Timebox Evo (its target) | Aurabox |
|---|---|---|
| Main chip | AK1052D, 48 pins | AK1052C, 64 pins |
| Bluetooth radio | inside the AK1052D | separate Realtek RTL8761AT |
| Flash | 16 MB | 2 MB |
| Display | GD32 controller over UART | three driver chips on a flat cable |

Reusable: chip start-up, flash file tools, power key, clock, audio and microphone knowledge. To redo: Bluetooth and display.
On the Evo the power latch sits inside the AK1052 (the firmware cuts the power, the power key wakes it), and a boot strap opens a USB boot mode. Both to confirm on the Aurabox.

Order: idle test, then flash backup, then a small patch of the original firmware (no hands-free, no auto-off) before any rewrite. Fallback: an ESP32 in place of the main board.
