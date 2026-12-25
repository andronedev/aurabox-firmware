# Firmware architecture

Goal: a box that is better than when it was sold. Rust, the home as first-class user, every feature the hardware allows, microphone never active.

## What the hardware allows

| Wish | Verdict | Why |
|---|---|---|
| Real-time screen | yes | three SM1640 chips on six pins; the chips redraw 125 times a second, so that is the real limit |
| Shades of colour | no | 8 colours, as originally: the chips take a new value at most 125 times per second, so a blinking LED flickers. Seen on the box, see [hardware](hardware.md) |
| On and off from anywhere at home | yes, as standby | the radio must keep listening; after a full power-off nothing can wake it but the button |
| Always plugged in | yes | no automatic power-off of ours; idle current and battery care to measure |
| Wi-Fi | **no** | the only radio is the RTL8761AT, a Bluetooth controller; the radio report declares Bluetooth only |
| Sendspin | yes, through the Pi | the protocol needs a network and encryption |
| Temperature | likely | the original shows it and a thermistor is on wires; reviewers found it inaccurate, so ours needs a calibration |
| Stereo | no | one 3 inch driver |

### Bluetooth

| Wish | Verdict |
|---|---|
| Latest Bluetooth | no: the controller is version 4.0, so no LE Audio, LC3 or Auracast, whatever the firmware |
| Quick connection | yes, without a code; [how](pairing.md) |
| SBC, AAC-LC | yes, both written and tested |
| aptX, LDAC, LHDC | left out: nothing to hear on one 3 inch driver, and Android would prefer them to AAC |
| Google Fast Pair, Apple's card | no: they need a registration with the maker, not code |

From the home, uncompressed 48 kHz audio (768 kbit/s) fits the air but not the serial port of the radio (737 kbit/s): the box will receive mono FLAC, lossless.

## Real-time path

```
Music Assistant --Sendspin--> Pi (nqnt-iot) --Bluetooth, own channel--> Aurabox
halo-api ------events-------> Pi
```

- The Pi is the Sendspin player and visualizer client. It forwards mono audio and frames, each stamped with the moment to play or show it.
- Both ends of a Bluetooth link share the radio's clock, so the box can play and draw at the stamped moment, not on arrival.
- halo-api decides, the box displays. Phones can still connect directly over A2DP.

## Power states

| State | Screen | Speaker | Bluetooth | Leaves by |
|---|---|---|---|---|
| On | on | on when there is sound | connected | command, button |
| Standby | off | off | listening | home command, button, alarm |
| Off (battery only) | off | off | off | button, power plugged in if the hardware allows it |

On mains the box never goes below standby. The home's "off" is standby.

## Layout

| Crate | Role | Runs on |
|---|---|---|
| `display` | canvas, SM1640 protocol | tested on the Mac |
| `sensors` | temperature, battery scale, button debounce | tested on the Mac |
| `audio` | SBC and AAC-LC decoders, hiding of losses, fixed point | tested on the Mac |
| `bluetooth` | host: HCI, L2CAP, SDP, AVDTP, AVRCP, RFCOMM, the home's channel | tested on the Mac, and against Bumble |
| `player` | waiting line, clock following, volume, levels | tested on the Mac |
| `product` | what the box does: views, buttons, phones, commands | tested on the Mac |
| `board` | every register: clocks, interrupts, radio, sound, screen, buttons | the box, and the emulator |
| `ram` | programs run from RAM: `screen`, `inputs`, [`speaker`](speaker.md) | the box, and the emulator |

Three rules keep the microphone off:

1. `bluetooth` has no hands-free profile.
2. All register writes go through one function of `board`, which forces the microphone's bits off and never touches the recorder.
3. The emulator checks every write against its own copy of [the table](audio.md).

## Steps

| # | Step | Writes the flash |
|---|---|---|
| 1 | Screen, buttons, temperature, battery from RAM: done | no |
| 2 | Radio, sound, phones, standby from RAM: done on the box, but for the start of the flash after a real power-off | no |
| 3 | Restore test with the original firmware: **next**, with the owner present | yes, first write |
| 4 | Our firmware beside the original one, chosen by a button at power-on, so that USB boot and the way back always work | yes |
| 5 | Home: on, off, screen, then its own audio | |
| 6 | Sendspin through the Pi | |

Standby starts light: screen, amplifier and converter off, processor asleep, radio powered. What more can be switched off depends on step 2, which measures whether the radio survives without main power (GPIO 41).

Sources: [sendspin crate](https://docs.rs/crate/sendspin/0.2.0/source/src/protocol/messages.rs), [sendspin-cpp](https://components.espressif.com/components/sendspin/sendspin-cpp/versions/0.9.3/readme), [RTL8761ATV](https://www.everythingrf.com/products/wireless-soc-s/realtek/787-969-rtl8761atv), [TechWalls review](https://www.techwalls.com/divoom-aurabox-bluetooth-speaker-with-pixel-art-display-review/).
