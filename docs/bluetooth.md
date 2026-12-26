# Protocol of the original application

First measurements, before our firmware. The full and current description is in [protocol.md](protocol.md).

Measured on 2026-12-24 on the real device, from the Mac through Chrome's Web Serial (Bluetooth Classic, SPP, service UUID 0x1101, name `AuraBox-audio`).
An acknowledgement proves the device accepted a command, not what the screen showed.

## Framing

`01 | length (2, LE) | command | data | checksum (2, LE) | 02`

- length = 3 + data size; checksum = sum of length, command and data bytes
- between 01 and 02, bytes 01, 02, 03 are escaped as `03 04`, `03 05`, `03 06`
- reply: command 04, data `<command> 55 <value...>`; `AA` instead of `55` is a refusal (from aurabox-web, not seen here)

## Commands

| Cmd | Role | Data | Status |
|---|---|---|---|
| 09 | read volume | none | answered (5) |
| 08 | set volume | level | acknowledged, but 09 still read 5 after setting 4: effect unproven |
| 0B | read play state | none | answered (00) |
| 46 | read current view | none | answered; 0A after an animation; also answers with the screen off |
| 45 | set view | 0 clock, 1 temperature, 2 lamp, 3 music, 4 forest, 5 party, 6 rainbow, 7 countdown | all acknowledged |
| 32 | brightness | 0 off, 3F dim, D2 bright | acknowledged; 0A, 1E, 64, 96 too, visible steps not checked |
| 44 | image | `00 0A 0A 04` + 50 bytes | acknowledged |
| 49 | animation frame | `00 0A 0A 04`, index, delay, 50 bytes | 12 frames acknowledged |
| 42 | read alarm | none | answered |
| 3E | read sleep timer | none | no reply in two tries |
| 18 | set clock | YY, CC, month (0-based), day, h, m, s, weekday (Sunday = 1) | known, not sent |
| 47 | lamp colour | 1 to 7 | known, not sent |
| 4C | temperature unit | 0 or 1 | known, not sent |
| 43 | set alarm | h, m, scene 0-3, 00/FF | known, not sent |
| 40 | set sleep timer | minutes (10, 20, 30, 60, 90), scene 0-3, 00/FF | known, not sent |

Pixels: two per byte, low half first, row by row. 0 black, 1 red, 2 green, 3 yellow, 4 blue, 5 magenta, 6 cyan, 7 white.

## Timing

- Round trip: usually 35 to 80 ms, worst seen 210 ms
- Images sent blindly at 15, 25 and 40 per second: 80 of 80 acknowledged each time (bursts of 2 to 5 s)
- Waiting for each reply: 13.9 images per second

## Traps

- `/dev/cu.AuraBox-audio` opened and accepted writes, but no reply ever came back; Chrome's Web Serial works.
- Unknown commands are not probed blindly: one could start a firmware update.

## With our firmware

The same serial port and commands are kept, so the original application should still work: checked by a test that sends its frames, not yet with the application itself. See [speaker](speaker.md).

## Microphone rule

The microphone must never be active without the owner's wish: the first rule of this project.

| Firmware | How |
|---|---|
| Original | connect the serial channel only, never the hands-free profiles (HFP, HSP). A Mac takes the box as microphone by itself: check after each connection |
| Ours, `speaker.bin` | nothing to do: the box does not offer those profiles, and cannot open it |
| Ours, `speaker-calls.bin` | open during a call only, see [calls](calls.md) |

Hardware option: remove the microphone from the main board.
