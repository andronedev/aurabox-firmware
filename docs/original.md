# The original firmware

What it does, read in its code and seen on one box. Only one version is known, the one of the box studied; `tools/install.py` refuses any other.

## What it can do, and what ours keeps

| Function | Original | Ours |
|---|---|---|
| Music over Bluetooth | SBC, the only decoder found | SBC and AAC |
| 3.5 mm input | yes | yes, it plays as soon as a cable is in |
| Several phones | not studied | two connected, eight remembered |
| Volume | its own; the application's command changes nothing | shared with the phone, both ways |
| Tone | one equaliser | measured correction, and a bass boost |
| Standby | none: switched off, Bluetooth is off too | a phone, a server, the alarm, a cable or a button wake it |
| Clock, temperature, lamp, music, forest, party, rainbow, countdown | yes | yes |
| Pictures and animations from the application | yes | yes |
| Alarm | one, rings once for 60 s, no snooze | one, every day, sunrise, growing ring, snooze |
| Sleep timer | stops at once | fades out |
| Settings without a phone | not studied | all of them, in a menu |
| Phone calls | yes | in `speaker-calls.bin` |
| Notifications of an iPhone, as pictures | yes, over Bluetooth LE | **no** |
| Sounds of the alarm scenes | three recordings | **no**, one ring of ours |
| Voice prompts | recordings | short notes |
| Update over Bluetooth | yes | **no**, over USB |
| Memory card, FM | in the code, probably shared with other models: no socket nor radio chip was seen | **no** |

Boxes seen so far have no card slot. If yours has one, please say so.

## Commands only the original knows

The common ones are in [protocol.md](protocol.md).

| Code | Role |
|---|---|
| `06`, `07`, `0E`, `0F`, `11` | memory card: folders, tracks |
| `0C`, `0D` | equaliser |
| `16`, `17`, `51` to `56` | FM |
| `27`, `29` | 3D and bass effects |
| `31` | reads the brightness |
| `41` | plays a scene; answers with the code `39` |
| `48` | reads the lamp |
| `4A`, `4B` | which of 10 applications may notify |
| `50` | shows the picture of a notification |
| `80`, `81` | serial number |
| `90` to `96` | firmware update |

## How it answers

Measured on 2026-12-24 from a Mac, over the serial port.

| | |
|---|---|
| One command and its answer | 35 to 80 ms, 210 at worst |
| Pictures sent without waiting | 40 a second, all acknowledged |
| Pictures, waiting each time | 14 a second |

Quirks: `43` is answered with the code `34`; `3E` and unknown codes get no answer; `08` is acknowledged and has no effect.

## Where it is in the flash

Read from the verified backup of 2026-12-24.

| Part | Flash | Size | Notes |
|---|---|---|---|
| Stage 1 | `0x000000` | `0x871C` | loaded by the ROM at RAM `0x800000`; header `SUPERNNC` at `0x20` |
| File table | `0x010100` | 4 entries of 32 bytes | length, 0, first page (256 bytes), -1, name |
| `PROG` | `0x010200` | `0xC679C` | the application, runs at `0x829000`, entry `0x8884AA` (Thumb) |
| `VOICE` | `0x0D6A00` | `0xBD100` | |
| `codepage` | `0x193B00` | `0x216CC` | |
| `PROFILE` | `0x1B5200` | `0x10000` | |
| Free | from `0x1C5200` | about 2.2 MB | all `FF` |

The base `0x829000` comes from the calls into stage 1: 1143 of them land on function starts, against 1 for the next best base.

The application is larger than the RAM: its pages are read from the flash on demand, through the MMU (likely, stage 1 at `0x8080EC`).
