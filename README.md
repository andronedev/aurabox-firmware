<div align="center">

# Aurabox firmware

**A new life for the Divoom Aurabox, the Bluetooth speaker with a screen of 10 by 10 lights.**

[![Sponsor](https://img.shields.io/badge/Sponsor-%E2%9D%A4-ea4aaa?logo=githubsponsors&logoColor=white)](https://github.com/sponsors/andronedev)
[![Version 1.1, beta](https://img.shields.io/badge/version-1.1.0--beta-orange)](https://github.com/andronedev/aurabox-firmware/releases)
[![MIT licence](https://img.shields.io/badge/licence-MIT-blue)](LICENSE)

![The box going through its views: music, pulse, fire, song, party, clock, menu, alarm](docs/images/hero.gif)

*Drawn by the firmware's own code, listening to a small tune.*

**[Install](docs/install.md)** · **[Use](docs/speaker.md)** · **[Protocol](docs/protocol.md)** · **[Download](https://github.com/andronedev/aurabox-firmware/releases)** · **[Android app](https://github.com/andronedev/aurabox-android)**

</div>

The Aurabox came out in 2015. This firmware, written in Rust from scratch, replaces the one it was sold with. The box works alone, with no account; an [Android application](#the-android-application), open too, puts it in your hand.

| | |
|---|---|
| **Better sound** | AAC, a tone corrected from measurements, a bass boost on two buttons |
| **It follows the music** | ten octaves, the beat, the title and the time of the song |
| **All on the box** | brightness, lamp, alarm, sleep timer and clock in a menu |
| **Always ready** | wakes by itself for a phone, a cable, the alarm or a command |
| **Private** | the default build does not contain the code that opens the microphone |
| **Open** | a documented protocol, and a [player for Music Assistant](home/README.md) |

## The Android application

[![Fire, a drawing, the settings and the clock, in the application](docs/images/app.png)](https://github.com/andronedev/aurabox-android)

What the box shows, the phone shows, and takes its colour.

- Swipe through the views, play, skip, set the volume
- **Paint on the LEDs**, live on the box, and keep your drawings
- Lamp, brightness, bass, alarm and sleep timer on one page
- Says when a new firmware is out. No account, no tracking, no microphone, no position

**[Download the APK](https://github.com/andronedev/aurabox-android/releases)** · [Source](https://github.com/andronedev/aurabox-android) · Android 8 or later, a beta as well. It has a demo, to look around without a box.

## Install

> [!WARNING]
> **Version 1 is a beta.** It is installed on one real box, its author's. Save the original firmware first: the guide starts with that, and it can be put back. [What has been tried, and where](docs/tests.md).

Over USB, box closed, from macOS or Linux.

1. **Save** the original firmware, on your computer.
2. **Rehearse**: the tool proves on your box that the way back works.
3. **Install**, and switch the box on.

**[Follow the guide](docs/install.md)** with the [ready-made files](https://github.com/andronedev/aurabox-firmware/releases) or your own build. To try it without writing anything, [run it from the memory](docs/speaker.md#try-it-without-installing). Only one version of the original firmware is known; the tool refuses any other before writing.

| Build | Microphone |
|---|---|
| `speaker.bin`, by default | cannot be opened |
| `speaker-calls.bin` | open during a phone call only. [How](docs/calls.md) |

## Use

Look for `AuraBox` on the phone, no code.

| Button, from the left | Short | Long |
|---|---|---|
| power | battery | standby |
| play | play, pause | pair a phone |
| minus, plus | volume | previous, next |
| light | next view | menu |
| light and plus | bass boost | |

![The menu: brightness, sound, lamp, sleep, alarm, clock, unit](docs/images/menu.png)

[Everything the box does](docs/speaker.md).

## The sound

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/sound-dark.svg">
  <img alt="Level of each note, original and ours" src="docs/images/sound.svg">
</picture>

From 110 Hz to 8 kHz, ours stays 0.8 dB from the goal on average, the original 2.3. One box, on a desk, with a laptop's microphone. **Ours was measured; the original's curve is computed** from the box without correction and the equaliser read in its firmware. [Method and numbers](docs/acoustics.md).

## Before and after

| | Original | This firmware |
|---|---|---|
| Sound from phones | SBC | **AAC** and SBC |
| Tone | one equaliser, highs lost above 6 kHz | corrected from measurements, **bass boost** on two buttons |
| 3.5 mm input | yes | yes, plays when plugged in, and leaves its place to a phone that starts |
| Volume | the application's command does nothing | one volume, shared with the phone |
| Standby | none, off is off | wakes for a phone, a cable, the alarm, a button or a command |
| Views | 8 | the same, and **song, pulse, fire and rain** |
| Title, artist and time of the song | not studied | **yes**, when the phone gives them |
| Settings without an application | not studied | all in a **menu** on the box |
| Application | Divoom's | [ours](https://github.com/andronedev/aurabox-android), open source, for Android |
| Alarm | once, 60 s | every day, sunrise, growing ring, snooze |
| Sleep timer | stops at once | fades out |
| Phone calls | yes | in a separate build |
| Microphone | always there | **not in the default build**: the code to open it is absent |
| Protocol | closed | [documented](docs/protocol.md), the original's commands kept |
| Notifications from an iPhone | yes | no |
| Recorded sounds and prompts | yes | short notes of its own |
| Update | Bluetooth | USB |

[All of what the original does](docs/original.md).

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

The second needs Rust with `rust-src` and LLVM, the third ffmpeg. The last one runs the real program in an emulated chip, with a simulated phone: [tests](docs/tests.md).

| Page | |
|---|---|
| [Architecture](docs/architecture.md) | crates, limits of the hardware |
| [Protocol](docs/protocol.md) | drive the box from a script or an application |
| [Hardware](docs/hardware.md), [radio](docs/radio.md), [sound](docs/audio.md), [power](docs/power.md) | registers, each with its evidence |
| [USB boot](docs/usb-boot.md), [original protocol](docs/bluetooth.md) | how the box was opened up |
| [Research](docs/pairing.md), [prior art](docs/prior-art.md) | notes from before |

## Notes

- An independent project, with no link to Divoom. Aurabox is the name of their product. For boxes one owns, at your own risk.
- No copy of the original firmware is here, nor of Realtek's radio patch: yours are read from your own box, and stay on your computer.
- Found a bug? [Tell me](https://github.com/andronedev/aurabox-firmware/issues). Does it give your box a second life? [Sponsor](https://github.com/sponsors/andronedev).
- [MIT licence](LICENSE).
