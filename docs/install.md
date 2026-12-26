# Install, update, go back

> **Beta. Done on one real box**, on 2026-12-26: rehearsal, install, then an update. A cable pulled in the middle has only been tested against a simulated box.

Everything goes through the USB port, box closed. Nothing is written before the original is saved.

## What you need

| | |
|---|---|
| Box | Divoom Aurabox. Only one version of the original firmware is known; the tool recognises it and refuses any other, before writing |
| Cable | micro USB **with data**: many only charge |
| Computer | macOS or Linux, administrator rights for the USB port |
| Software | Python 3.12 or later, libusb (`brew install libusb` or `apt install libusb-1.0-0`) |
| To build, not needed with a release | Rust with `rustup component add rust-src`, LLVM (`brew install llvm`, or your system's with `clang` and `llvm-objcopy`) |

Take the zip of the [last release](https://github.com/andronedev/aurabox-firmware/releases): the tools and the firmware, already built. Open a terminal in its folder:

```bash
python3 -m venv .venv && .venv/bin/pip install pyusb
```

To build it yourself, from a copy of the repository, then:

```bash
firmware/build.sh --no-tests
```

With Rust 1.99.0, a fresh copy gives these files, byte for byte (`shasum -a 256 firmware/target/speaker*.bin`):

| File | SHA-256 |
|---|---|
| `speaker.bin` | `350d4cdc1030caadcee64dc74c23ec159acf7f274c2ba25e0afbe804ea620a72` |
| `speaker-calls.bin` | `7df62c6800fb64627b760c637ec0687ecc20e5626cec45a84b57d1194b8c139c` |

## USB boot

1. Box switched off, plugged into the computer.
2. Hold **play** (second button from the left).
3. Press **power** (first button) for one second, then let both go.

The screen stays dark. The computer sees a device `04d6:038e`. It stays there from one command to the next; if a command does not find it, do these three steps again.

## Save the original

```bash
sudo .venv/bin/python tools/read_boot.py
sudo .venv/bin/python tools/backup_flash.py
```

About 5 minutes. It has to end with `BACKUP VERIFIED`. **Copy the folder `dumps/` to another place**: it is the only way back, and it is yours alone (it contains the pairing keys of your phones, and code that belongs to Divoom). Do not publish it.

## Install

```bash
sudo .venv/bin/python tools/install.py rehearse
```

Proves the way back on your box: writes a free block, changes the block of the original that installing changes, puts all of it back, and compares the whole flash with the backup. Then switch the box off and on: it has to start as always.

```bash
sudo .venv/bin/python tools/install.py install
```

Add `--with-calls` for the version with phone calls, the only one that can open the [microphone](calls.md). When it says `INSTALLED`: switch off, unplug, press power for one second.

The other commands:

| Command | Does |
|---|---|
| `install.py check` | reads everything, says which firmware is there, writes nothing |
| `install.py install` | again, to update or to change version; settings and phones are kept |
| `install.py restore` | the original, exactly as it was |

## If something goes wrong

| What happens | What to do |
|---|---|
| Cable pulled, computer asleep, error in the middle | USB boot, same command again: it does what is left |
| Our firmware is damaged | the box notices it by its checksum and starts the original |
| You want the original just once | unplugged, hold **light** while it starts |
| Our firmware misbehaves | USB boot, then `install.py restore` |
| The computer does not see the box | another cable, no hub, box off before starting |

## Why USB boot always comes back

- The boot code and the original's button test are never written. That test runs first, before ours.
- **One** 4 KB block of the original changes: it sends the start to our program, and back to the original when our checksum is wrong.
- The rest of our firmware goes where the original has nothing.

| Flash | Content |
|---|---|
| `0x000000` | boot code, never written |
| `0x083000` | the block that changes: 8 bytes for the hook, 104 for what it calls |
| `0x1C0000` | settings of the original, never written |
| `0x1D0000` | our check and loader |
| `0x1D1000` | our program |
| `0x1FE000` | our settings, two copies |
| `0x200000` | the rest, never written |

Known limit: plugged in and off, the charging screen is still the original's. Ours starts with the power button.
