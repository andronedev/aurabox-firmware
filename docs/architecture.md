# How the firmware is made

Rust without a standard library, one program of 137 KB loaded from the flash into the RAM of the chip. No code of the original is copied, but one thing is taken from it, on the box itself: the patch of the radio, which belongs to Realtek and is not in this repository.

## What the hardware allows

| Wish | Verdict | Why |
|---|---|---|
| Real-time screen | yes | three SM1640 chips on six pins, 125 scans a second |
| Shades of colour | no | 8 colours, as originally: tried, it [flickers](hardware.md#colours-eight-no-shades) |
| On and off from a distance | yes, as standby | the radio must keep listening; switched off, only the button and the alarm wake the box |
| Wi-Fi | **no** | the only radio is a Bluetooth controller, RTL8761AT |
| Bluetooth LE Audio, LC3, Auracast | no | the controller is version 4.0 |
| aptX, LDAC, LHDC | left out | nothing to hear on one 3 inch driver, and Android would prefer them to AAC |
| Stereo | no | one driver |

## Layout

Everything is in `firmware/`, one crate per role. Only `board` and `ram` need the box.

| Crate | Role |
|---|---|
| `display` | canvas of 10 by 10, protocol of the screen's chips |
| `sensors` | temperature, battery, button debounce |
| `audio` | SBC and AAC-LC decoders, hiding of losses, fixed point |
| `bluetooth` | the host: HCI, L2CAP, SDP, AVDTP, AVRCP, RFCOMM, hands-free, the own channel |
| `player` | waiting line, clock following, volume, filters, chimes |
| `product` | what the box does: views, buttons, menu, alarm, phones, commands |
| `board` | every register: clocks, interrupts, radio, sound, screen, buttons, flash |
| `ram` | the programs: [`speaker`](speaker.md), and two small tests, `screen` and `inputs` |
| `start` | not a crate: the few hundred bytes of C and assembly that start the program from the flash |

Next to it: `tools/` (install, backup, measures), `tests/` (the simulated box), `home/` ([Music Assistant](../home/README.md)).

## The microphone

Off by default, by construction rather than by a setting:

1. The code that opens it is a build option, `calls`. `speaker.bin` is built without it.
2. All register writes go through one function of `board`, which forces the microphone's bits off. It also locks the rest of the recorder, except while the 3.5 mm input plays: that input shares it.
3. The simulator checks every write against its own copy of [the table](audio.md#6-microphone-bits-that-must-never-be-active).

[Calls and the microphone](calls.md) has the other build.

## Two separate parts

| | Firmware | Home |
|---|---|---|
| Needs | nothing: phone, cable, buttons | a small Linux computer near the box |
| Knows of the other | an open [protocol](protocol.md) | uses that protocol |

Nothing in the firmware names a home system. For synchronised music and pictures drawn by a server, `home/` computes the moments, and the box shows and plays what it gets.
