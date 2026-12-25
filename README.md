# NQNT Aurabox

Custom firmware and notes for the Divoom Aurabox, a 10x10 LED Bluetooth speaker built on an Anyka AK1052. Goal: a speaker and display of the NQNT home, better than when it was sold, with its microphone never active.

## Status

| Step | State |
|---|---|
| Control over Bluetooth | works |
| USB boot mode, box closed | works |
| Copy of the boot ROM and stage 1 | done |
| Full flash backup | done, two identical reads |
| Restore test with the original firmware | next |
| Custom firmware in Rust, on the box | runs from RAM: screen, buttons, battery and temperature work |
| Speaker: phones, SBC and AAC, standby, the home's commands | works on the box from RAM; its tone is being set |

## Rules

1. Nothing is written to the box before a verified full backup: two identical reads, kept in several places.
2. The boot area of the flash is never written.
3. The microphone is never active.
4. Copies of the original firmware stay out of git (`dumps/` is ignored): they belong to Divoom.

## Documentation

- [Firmware architecture and steps](docs/architecture.md)
- [The speaker program](docs/speaker.md): what it does, buttons, how to run it
- [Pairing, codecs and home audio](docs/pairing.md)
- [Protocol of the original application](docs/bluetooth.md)
- [Hardware](docs/hardware.md)
- [What the box sounds like](docs/acoustics.md), measured
- Registers, read from the original firmware: [radio](docs/radio.md), [sound](docs/audio.md), [power](docs/power.md)
- [Original firmware layout](docs/firmware.md)
- [USB boot mode and flashing](docs/usb-boot.md)
- [Prior art](docs/prior-art.md)

## Tools

The tools that talk to the box need pyusb and libusb, and administrator rights on macOS. None writes to the flash.

| Tool | Does |
|---|---|
| `tools/read_boot.py` | copies the boot ROM and the start of RAM; run it first |
| `tools/backup_flash.py` | copies the whole flash twice and compares |
| `tools/run_ram.py` | runs a Rust program from RAM: `screen`, `inputs` or `speaker` |
| `firmware/build.sh` | tests and builds the Rust firmware |
| `tools/build.sh` | rebuilds `flash_reader.bin`, the RAM program of the backup |
| `tools/disassemble.py`, `tools/stack_frames.py` | read a program: its instructions, and the functions that take the most stack |
| `tests/test_backup.py`, `tests/test_run.py` | run the tools against a simulated box |
| `tests/emulate.py`, `tests/speaker.py` | run the real programs in an emulated chip, with a simulated phone (unicorn, bumble, ffmpeg) |
| `tests/bluetooth.py` | runs the Bluetooth host against Bumble, after `cargo build -p bluetooth --example speaker` in `firmware/` |

The tests have their own Python: `python3 -m venv .venv && .venv/bin/pip install -r tests/requirements.txt`, then `.venv/bin/python tests/speaker.py`.
