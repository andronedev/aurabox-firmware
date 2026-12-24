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

### Bluetooth codecs

| Codec | Verdict |
|---|---|
| SBC | yes, mandatory |
| AAC | likely, fixed-point decoder; best choice for Apple devices |
| aptX, aptX HD | possible, light decoders |
| LDAC | to measure: 200 MHz, no floating-point unit, about 160 KB of RAM |
| LC3 (LE Audio) | no, needs a Bluetooth 5.2 controller |
| aptX Adaptive and Lossless, LHDC | no, closed |

From the home none of them is needed: the box is mono, so uncompressed 48 kHz 16-bit audio is 768 kbit/s, which fits a Bluetooth link with the enhanced data rate (EDR). The radio report says the original *software* had neither EDR nor low energy, basic rate only (1 Mbit/s); step 3 asks the controller itself. Without EDR about 700 kbit/s remain at best, so the link would use a light codec instead.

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
| `ram` | programs run from RAM: `screen`, `inputs`, and the registers they share | the box |
| later: `hal`, `bluetooth`, `audio`, `link`, `app` | registers; host stack (L2CAP, SDP, AVDTP, AVRCP); decoders and mixer; home protocol; the product | logic tested on the Mac, only `hal` needs the box |

Two rules keep the microphone off: no hands-free profile in `bluetooth`, and no function in `hal` that can start the recording converters.

## Steps

| # | Step | Writes the flash |
|---|---|---|
| 1 | Screen from RAM: done | no |
| 2 | Buttons, temperature, battery from RAM: done. Charging and power latch: to do | no |
| 3 | Bluetooth controller from RAM: version, features, data rate | no |
| 4 | Sound from RAM: amplifier, converter | no |
| 5 | Restore test with the original firmware | yes, first write |
| 6 | Our firmware installed, buttons tested first so USB boot always works | yes |
| 7 | Home link: screen, on and off, then audio | |
| 8 | A2DP with SBC, then AAC, aptX, LDAC if it fits | |
| 9 | Sendspin through the Pi | |

Steps 2 to 4 decide what is promised after them.

Sources: [sendspin crate](https://docs.rs/crate/sendspin/0.2.0/source/src/protocol/messages.rs), [sendspin-cpp](https://components.espressif.com/components/sendspin/sendspin-cpp/versions/0.9.3/readme), [RTL8761ATV](https://www.everythingrf.com/products/wireless-soc-s/realtek/787-969-rtl8761atv), [TechWalls review](https://www.techwalls.com/divoom-aurabox-bluetooth-speaker-with-pixel-art-display-review/).
