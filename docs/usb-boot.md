# Writing firmware and USB boot mode

| Way | Known | On this Aurabox |
|---|---|---|
| Bluetooth | Evo: 97 reads the version, 98 announces size and byte sum, 99 sends 256-byte pages | unknown, never send 98 or 99 |
| USB | AK1052D datasheet: "USB Mass Storage Boot", chosen by GPIO6 at start-up. REvoom lists the Aurabox among devices with a USB flashing kit (not published). The certification photo shows DM and DP on the USB board. The MyTimeBox author never got USB boot to appear on the Evo | to try: plug into a computer, look only |
| Flash chip | read and write the 25Q16 with a programmer, off the board if in-circuit reads fail | independent of the state of the firmware |

USB test on 2026-12-24, Mac through a hub: no USB device, disk or serial port appears, neither switched on nor switched off. Each of the two plug-ins made the same port report a connection that then failed its reset (`reset did not enable port`). It suggests a live data line, but the cable alone was not tested. No button combination was tried: the ROM mode may need the battery disconnected to leave.

**USB boot reached on 2026-12-24 at 15:14:01**, by powering on with a button held (which button: to confirm). The box appears as `04d6:038e`, 12 Mbps, no name, mass storage class (SCSI, bulk only), and no disk. This matches the datasheet's USB Mass Storage Boot. macOS holds the interface, so talking to it needs administrator rights.
Anyka's vendor commands on a newer chip (catplay-labs/catplay-firmware, `anyka_bootrom.py`): CDB `F1 01 "ANYKA Inc."` identifies, `F1 7F` reads memory, `F1 3F` writes memory, `F1 9F` runs code. On this box, 2026-12-24: INQUIRY answers `DISK UNIVERSAL 6168` and the identify command answers `ANYKA DESIGNE`, the signature these tools expect. maehw/snowbirdopter uses the same read command. Reader: `tools/read_boot.py`.

Rule: two identical reads of the whole flash, copied to several places, before any write. Never write the boot area.

## First copy, 2026-12-24

`tools/read_boot.py` worked: every region read twice, both reads identical.

| Region | Address | Size | Content |
|---|---|---|---|
| Boot ROM | `0x00000000` | 32 KB | ARM vectors, prompt `SNOWBIRDC_Massboot>#`, commands download, upload, goto |
| RAM | `0x00800000` | first 16 KB | the original stage 1 boot code, already loaded: tag `SUPERNNC`, version `RM2.0.10`, flash routines, flash name `FH25Q32B` |

The stage 1 header declares the flash as JEDEC `C8 40 16`, `0x400000` bytes (4 MB), 256-byte pages. The 2015 certification sample carried a 2 MB part, so size reads from this header, not from the photo.

The flash itself is not copied yet.
