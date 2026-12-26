# USB boot mode, from the inside

How to use it: [install.md](install.md). This page is what was found, in the order it was found, and how the tools work.

| Way | Known | On this Aurabox |
|---|---|---|
| Bluetooth | Evo: 97 reads the version, 98 announces size and byte sum, 99 sends 256-byte pages | unknown, never send 98 or 99 |
| USB | AK1052D datasheet: "USB Mass Storage Boot", chosen by GPIO6 at start-up. REvoom lists the Aurabox among devices with a USB flashing kit (not published). The certification photo shows DM and DP on the USB board. The MyTimeBox author never got USB boot to appear on the Evo | to try: plug into a computer, look only |
| Flash chip | read and write the 25Q16 with a programmer, off the board if in-circuit reads fail | independent of the state of the firmware |

USB test on 2026-12-24, Mac through a hub: no USB device, disk or serial port appears, neither switched on nor switched off. Each of the two plug-ins made the same port report a connection that then failed its reset (`reset did not enable port`). It suggests a live data line, but the cable alone was not tested. No button combination was tried: the ROM mode may need the battery disconnected to leave.

**USB boot reached on 2026-12-24 at 15:14:01**, by powering on with a button held (any button but power, see [hardware](hardware.md)). The box appears as `04d6:038e`, 12 Mbps, no name, mass storage class (SCSI, bulk only), and no disk. This matches the datasheet's USB Mass Storage Boot. macOS holds the interface, so talking to it needs administrator rights.
Anyka's vendor commands on a newer chip (catplay-labs/catplay-firmware, `anyka_bootrom.py`): CDB `F1 01 "ANYKA Inc."` identifies, `F1 7F` reads memory, `F1 3F` writes memory, `F1 9F` runs code. On this box, 2026-12-24: INQUIRY answers `DISK UNIVERSAL 6168` and the identify command answers `ANYKA DESIGNE`, the signature these tools expect. maehw/snowbirdopter uses the same read command. Reader: `tools/read_boot.py`.

Rule: two identical reads of the whole flash, copied to several places, before any write. Never write the boot area.

## First copy, 2026-12-24

`tools/read_boot.py` worked: every region read twice, both reads identical.

| Region | Address | Size | Content |
|---|---|---|---|
| Boot ROM | `0x00000000` | 32 KB | ARM vectors, prompt `SNOWBIRDC_Massboot>#`, commands download, upload, goto |
| RAM | `0x00800000` | first 16 KB | the original stage 1 boot code, already loaded: tag `SUPERNNC`, version `RM2.0.10`, flash routines, flash name `FH25Q32B` |

The stage 1 header declares the flash as JEDEC `C8 40 16`, `0x400000` bytes (4 MB), 256-byte pages. The 2015 certification sample carried a 2 MB part, so size reads from this header, not from the photo.

## Full flash backup

**Done and verified on 2026-12-24**: two full reads, identical, 4,194,304 bytes, sha256 `3596d1cd3fabde1fdeb552467b9d3a396ae615410488a3fef6d25bef76d2a031`, about 2 min 30 s each. The start matches the stage 1 read from RAM. The size comes from the stage 1 header and is proved by the address wrapping to zero exactly there; the identifier command answered `00 00 00` on one run and `c8 40 16` on the next (see below). Kept in `dumps/`, which git ignores. Simulated box: `python3 tests/test_backup.py`.

The boot ROM has no command to read the flash, only memory. `tools/backup_flash.py` therefore puts a 720-byte program (`tools/flash_reader.c`) in RAM at `0x80C000`, runs it for each 32 KB block, and reads the block back from RAM at `0x818000`. The program knows two flash commands, `9F` (identifier) and `03` (read). Nothing is written to the flash, and switching off erases the program.

**The first command to the flash after USB boot is lost**: it answers zeros, the next ones are right. Seen on 2026-12-24 (identifier) and on 2026-12-25 (the speaker program did not find the radio's patch). Why is unknown. `board::flash` reads the tag `SUPERNNC` until it is right, six times at most, before it trusts anything (`FlashTries`, `FlashWrong` in the log).

It stops at the first doubt: program not intact in RAM, flash not starting with `SUPERNNC` or not matching the stage 1 copied earlier, transfer checksum wrong. A backup counts only when both full reads are identical.

Read from the ROM and stage 1 code:

| Fact | Where |
|---|---|
| Flash controller at `0x4A0000`: control `+0`, status `+4` (bit 8 done), count `+C`, DMA `+10` `+14`, transmit `+18`, receive `+1C` | ROM `0xD34`-`0xFC8`, stage 1 `0x800EB4`-`0x800FDC` |
| The original driver can leave DMA selected in `+14`; clear it before reading by hand | stage 1 `0x800F7A` |
| The original firmware enters USB boot itself: turns off caches and MMU, sets the stack to `0x826F00`, jumps to ROM `0xFCC` | stage 1 `0x80180C` |
| A command sent while a program runs is lost: the ROM clears the USB packet again when the program returns | ROM `0x1CA0` |
| Free RAM used by the tool: `0x80C000`-`0x80C840` and `0x818000`-`0x820000` | outside the ROM's stack |

## What brings USB boot back

| Situation | USB boot | Source |
|---|---|---|
| Original application starts | yes, if one of four inputs is active at power on: GPIO 16, 15 or 0 low, or GPIO 2 high | application `0x8997FE`-`0x899870` |
| Flash blank or without the `SUPERNNC` header | yes, by itself: the ROM tries SPI, then SD, then USB | ROM `0x1E4`, `0x60C`, `0xFCC` |
| Header valid, stage 1 intact, application broken | **no**: the button test lives in the application | |
| Header valid, stage 1 damaged | **no**: the ROM jumps into it | ROM `0x37C` |

Read from the code, not tried on the box, except the first line. In the two "no" cases the way back is to open the box and keep the flash from answering at power on.

So the installer never writes the header, stage 1 or the start of the application. Ours takes over after the test of the buttons, and `install.py` writes its hook last.

## The installer

`tools/flash_writer.c` runs from the RAM like the reader, for one block of 4 KB at a time: it compares, erases and writes only if needed, and reads back. It holds its own list of the blocks it may write, and refuses all others whatever it is asked. `tests/test_install.py` cuts it at ten places and checks that running it again always ends right.
