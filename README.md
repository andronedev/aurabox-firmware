# A new firmware for the Divoom Aurabox

[![Sponsor](https://img.shields.io/badge/Sponsor-%E2%9D%A4-ea4aaa?logo=githubsponsors&logoColor=white)](https://github.com/sponsors/andronedev)
[![Version 1, beta](https://img.shields.io/badge/version-1.0.0--beta-orange)](https://github.com/andronedev/aurabox-firmware/releases)
[![MIT licence](https://img.shields.io/badge/licence-MIT-blue)](LICENSE)

The Aurabox is a Bluetooth speaker with a screen of 10 by 10 lights, sold in 2015. This firmware, in Rust, replaces the one it came with: better sound, a menu, new scenes, a standby it wakes from by itself, and an open protocol. It works alone; nothing goes through an account or an application.

An independent project, with no link to Divoom. Aurabox is the name of their product.

![The views](docs/images/views.gif)

> **Version 1, beta.** It works every day on one box, its author's. Expect bugs, save the original first, and [tell what you find](https://github.com/andronedev/aurabox-firmware/issues). Phones, sound, screen, buttons and standby have been used on a real box, and the firmware is **installed for good on one** since 2026-12-26. The rest passes its tests in a simulated box. The [table below](#what-is-proven) says which is which.

## Before and after

| | Original | This firmware |
|---|---|---|
| Sound from phones | SBC | **AAC** and SBC |
| Tone | one equaliser, highs lost above 6 kHz | corrected from measurements, **bass boost** on two buttons |
| Lost packets | not studied | hidden, no click |
| 3.5 mm input | yes | yes, plays when plugged in, and leaves its place to a phone that starts |
| Phones | not studied | 8 remembered, 2 connected, the last ones called when it wakes |
| Volume | the application's command does nothing | one volume, shared with the phone |
| Standby | none, off is off | wakes for a phone, a cable, the alarm, a button or a command |
| Views | 8 | the same, and **song, pulse, fire and rain** |
| Title, artist and time of the song | not studied | **yes**, when the phone gives them |
| Views that follow the music | not studied | each octave on its own, and the **beat** |
| Settings without an application | not studied | all in a **menu** on the box |
| Alarm | once, 60 s | every day, sunrise, growing ring, snooze |
| Sleep timer | stops at once | fades out |
| Phone calls | yes | in a separate build |
| Microphone | always there | **not in the default build**: the code to open it is absent |
| Protocol | closed | [documented](docs/protocol.md), the original's commands kept |
| Notifications from an iPhone | yes | no |
| Recorded sounds and prompts | yes | short notes of its own |
| Update | Bluetooth | USB |

[All of what the original does](docs/original.md).

## The sound

![Level of each note, original and ours](docs/images/sound.svg)

From 110 Hz to 8 kHz, ours stays 0.8 dB from the goal on average, 3.1 at worst; the original 2.3 and 7.8. One box, one place on a desk, a laptop's microphone. **Ours was measured; the original's curve is computed**, from the box without correction and the equaliser read in its firmware. [Method and numbers](docs/acoustics.md).

## Use

![The menu](docs/images/menu.png)

| Button, from the left | Short | Long |
|---|---|---|
| power | battery | standby |
| play | play, pause | pair a phone |
| minus, plus | volume | previous, next |
| light | next view | menu |
| light and plus | bass boost | |

First start: look for `AuraBox` on the phone, no code. [Everything else](docs/speaker.md).

## Install

Over USB, box closed. The original is saved first, and can be put back. Only one version of the original firmware is known; the tool refuses another before writing.

**[Installation guide](docs/install.md)**, with the [ready-made files](https://github.com/andronedev/aurabox-firmware/releases) or your own build. To try it without writing anything: [run it from the memory](docs/speaker.md#try-it-without-installing).

| Build | Microphone |
|---|---|
| `speaker.bin`, by default | cannot be opened |
| `speaker-calls.bin` | open during a phone call only. [How](docs/calls.md) |

## What is proven

| | Simulated box | Real box |
|---|---|---|
| Phones, AAC, buttons, bass boost, standby | yes | **yes**: 3 min 50 s without a lost packet, processor 54 % busy, phone back in 0.3 s |
| SBC, two phones | yes | no |
| Normal sound of today | yes | **yes**, measured and chosen by ear. Bass boost of today: not heard |
| Menu, views | yes | **yes** |
| Song, title and beat | yes, and on eight real songs | no |
| Alarm, sleep timer, 3.5 mm input | yes | no |
| Calls | yes | no. It is not known yet if the radio gives the voice |
| Backup of the original | yes | **yes**, two identical reads |
| Install, update | yes | **yes**, once each |
| Restore | yes | rehearsed: the way back was tried before installing |
| Cable pulled in the middle | yes | no |
| [Player for Music Assistant](home/README.md) | yes, with a real Sendspin server | no |

The simulated box runs the real program on an emulated chip, with a simulated phone on the other side:

| Test | Result |
|---|---|
| Whole-program scenarios | 25 of 25, and 27 of 27 with calls |
| Pure note, AAC or SBC, 44.1 and 48 kHz | everything else 57 to 60 dB below |
| Through the 3.5 mm input | 55 dB below |
| Processor, music | 71 to 80 %, counted high on purpose |
| Processor, standby | 0.7 % |
| Crash, hang, silent radio, silent flash | the box recovers each time |
| Microphone | every register write checked, no bit moved outside of a call |

## For developers

```bash
python3 -m venv .venv && .venv/bin/pip install -r tests/requirements.txt
```

```bash
firmware/build.sh
```

```bash
.venv/bin/python tests/speaker.py
```

The second needs Rust with `rust-src` and LLVM, the third ffmpeg.

| Page | |
|---|---|
| [Architecture](docs/architecture.md) | crates, limits of the hardware |
| [Protocol](docs/protocol.md) | drive the box from a script or an application |
| [Hardware](docs/hardware.md), [radio](docs/radio.md), [sound](docs/audio.md), [power](docs/power.md) | registers, each with its evidence |
| [USB boot](docs/usb-boot.md), [original protocol](docs/bluetooth.md) | how the box was opened up |
| [Research](docs/pairing.md), [prior art](docs/prior-art.md) | notes from before |

## Notes

- Made without Divoom, for boxes one owns. It is at your own risk.
- No copy of the original firmware is here, nor of Realtek's radio patch: yours are read from your own box, and stay on your computer.
- [MIT licence](LICENSE).
