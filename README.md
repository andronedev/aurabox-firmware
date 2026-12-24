# NQNT Aurabox

Custom firmware and notes for the Divoom Aurabox, a 10x10 LED Bluetooth speaker built on an Anyka AK1052. Goal: a display of the NQNT home that lights up by itself, with its microphone never active.

## Status

| Step | State |
|---|---|
| Control over Bluetooth | works |
| USB boot mode, box closed | works |
| Copy of the boot ROM and stage 1 | done |
| Full flash backup | next |
| Restore test with the original firmware | to do |
| Custom firmware | not started |

## Rules

1. Nothing is written to the box before a verified full backup: two identical reads, kept in several places.
2. The boot area of the flash is never written.
3. The microphone is never active.
4. Copies of the original firmware stay out of git (`dumps/` is ignored): they belong to Divoom.

## Documentation

- [Bluetooth protocol](docs/bluetooth.md)
- [Hardware](docs/hardware.md)
- [USB boot mode and flashing](docs/usb-boot.md)
- [Prior art](docs/prior-art.md)

## Tools

`tools/read_boot.py` copies the boot ROM and the start of RAM. It only reads. It needs pyusb and libusb, and administrator rights on macOS.
