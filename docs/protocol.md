# Protocol

Everything another device can ask the box, with our firmware. It is written for whoever makes an application, a script or a bridge. The original firmware understands a part of it, marked in the tables; what else it does is in [original.md](original.md).

## Ways in

| Way | Address | Who | Framing |
|---|---|---|---|
| Sound | A2DP sink, SDP | phones, computers | AVDTP; AAC-LC or SBC |
| Buttons and volume | AVRCP 1.4, both roles | phones, computers | absolute volume, play, pause, next, previous |
| Serial port | RFCOMM channel 1, service `0x1101` | the original application, web pages (Web Serial) | [frames](#frames-of-the-serial-port) |
| Own channel | L2CAP PSM `0x1001`, up to 1017 bytes each way | a server at home | none: one packet is one command |
| Calls, in the version that has them | RFCOMM channel 3, service `0x111E` | phones | Hands-Free 1.6, see [calls.md](calls.md) |

- Bluetooth Classic only, version 4.0. No Bluetooth LE.
- Every way needs a paired and encrypted link. Pairing has no code: hold **play** one second, or send `E2 01`; it stays open 3 minutes. A device that is not paired is refused outside of it.
- 8 devices are remembered; a ninth takes the place of the one unused for longest. 2 can be connected at a time.
- The box is found under the name `AuraBox`.
- A device that opens the own channel is taken for the home: music buttons never go to it, and standby does not disconnect it. All others are phones.
- In standby the box still listens: connect and send `E0 01`.

### From Linux

```python
import socket, struct

box = socket.socket(31, socket.SOCK_SEQPACKET, 0)    # AF_BLUETOOTH, L2CAP
box.setsockopt(274, 4, struct.pack("BB", 2, 0))      # an encrypted link
box.connect(("AA:BB:CC:DD:EE:FF", 0x1001))
box.send(bytes([0xE1]))                              # the state
print(box.recv(1017).hex(" "))                       # 04 e1 55 01 01 47 ...
```

The sound goes beside it: the box is an ordinary A2DP sink for BlueZ, PipeWire or bluealsa. [`home/aurabox/protocol.py`](../home/aurabox/protocol.py) builds and reads all of this in Python.

## Commands and answers

A command is `code | data`. The answer is `04 | code | 55 | values`, or `04 | code | AA` when the box does not know the command or refuses its values. Numbers of several bytes have the lowest first.

### Power, state, music

| Code | Does | Data | Values of the answer | Original |
|---|---|---|---|---|
| `E0` | power | 0 standby, 1 on | | |
| `E1` | reads the state | | 13 bytes, [below](#state) | |
| `E8` | reads the version of the firmware | | major, minor, patch, then 1 for the build with calls. Refused by version 1.0.0-beta and by the original | |
| `E2` | pairing | 0 closed, 1 open | | |
| `E3` | play or pause | | | |
| `E4`, `E5` | next, previous | | | |
| `08` | sets the volume | 0 to 16 | | accepts it, changes nothing |
| `09` | reads the volume | | 0 to 16 | yes |
| `0A` | play, pause | 1, 0 | | yes |
| `0B` | is there music | | 0, 1 | yes |
| `12` | skips | 0 previous, 1 next, other: play or pause | | yes |
| `05` | source | 0 Bluetooth, which switches on; 9 none, which switches off | | yes, more sources |
| `13` | reads the source | | always 0, also when the 3.5 mm input plays | yes |
| `10` | reads the battery | | millivolts, 2 bytes | yes |

### State

| Byte | Content |
|---|---|
| 0 | version of this table: 1. Others may come after its last byte |
| 1 | 1 on, 0 standby |
| 2 | volume, 0 to 127 |
| 3 | 1 when there is music, from a device or the 3.5 mm input |
| 4 | view, see `45` |
| 5 | battery, steps shown on the screen |
| 6 | 1 when plugged in |
| 7 | degrees Celsius, signed; `80` when unknown |
| 8 | devices connected |
| 9 | 1 while pairing is open |
| 10 | brightness, 0 to 7. To set step n, send `32` with 27 × n |
| 11 | colour of the lamp, 1 to 7 |
| 12 | bits 0 and 1: sound, as in `E6`. Bit 2: 1 when the clock shows 12 hours |

Bytes 10 to 12 came with version 1.1.0; 1.0.0-beta sends the first ten only.

### Screen

| Code | Does | Data | Values of the answer | Original |
|---|---|---|---|---|
| `45` | shows a view | 0 clock, 1 temperature, 2 lamp, 3 music, 4 forest, 5 party, 6 rainbow, 7 countdown; ours: 8 pulse, 9 fire, 10 rain, 11 song | | 0 to 7 |
| `46` | reads the view | | the same numbers, `0A` during an animation | yes |
| `32` | brightness | 0 off to `FF`; 8 real steps, full from `D2` | | yes |
| `47` | colour of the lamp, and shows it | 1 to 7 | | yes |
| `44` | shows a picture | `00 0A 0A 04`, then 50 bytes | | yes |
| `49` | one frame of an animation | `00 0A 0A 04`, number (0 to 11), tenths of a second, 50 bytes | | yes |

- **Pixels**: two in a byte, the first in the low half, row by row from the top left. 0 black, 1 red, 2 green, 3 yellow, 4 blue, 5 magenta, 6 cyan, 7 white. There are no other colours nor shades: the chips of the screen have none.
- Frame 0 starts a new animation. A picture stays until a view is asked, or a button changes it.
- For real-time pictures, send `44` as often as needed: 25 a second is comfortable, 40 was taken by the original. Not waiting for the answers is fine, they can be read later.

### Clock, alarm, sleep

| Code | Does | Data | Values of the answer | Original |
|---|---|---|---|---|
| `18` | sets the clock | year (2 digits), century, month (0 to 11), day, hour, minute, second, weekday (Sunday 1) | | yes |
| `43` | sets the alarm | hour, minute, scene (0 to 3), 0 off or `FF` on | | rings once; ours every day |
| `42` | reads the alarm | | hour, minute, scene, 0 or `FF` | yes |
| `40` | sleep timer | minutes, scene, 0 stops or 1 starts | | yes |
| `3E` | reads the sleep timer | | minutes left, 0 for none | never answers |
| `4C`, `4D` | sets, reads the unit | 0 Celsius, 1 Fahrenheit | the same | yes |

Our alarm keeps the scene but always rings the same way: sunrise on the screen, then a ring that grows.

### Sound

| Code | Does | Data |
|---|---|---|
| `E6` | chooses the sound | 0 normal, 1 bass boost, 2 the free one |
| `E7` | changes a filter of the free sound, while it plays | place (0 to 3), then b0, b1, b2, a1, a2 of a second-order filter, each a signed 32-bit number out of 2^29 |

`E7` lets a computer try corrections without a new firmware: [`tools/measure`](../tools/measure) uses it. Filters are lost when the box switches off.

## Frames of the serial port

`01 | length | code | data | sum | 02`

- **length**, 2 bytes: 3 + size of the data, so it counts itself, the code and the data.
- **sum**, 2 bytes: of all bytes of length, code and data.
- Between `01` and `02`, the bytes `01`, `02`, `03` travel as `03 04`, `03 05`, `03 06`.
- Answers have the same frame.

Example, "show the temperature" (`45 01`): `01 03 07 00 45 03 04 4A 00 02`.

Our codes work here too. On macOS, `/dev/cu.*` opened but gave no answer with the original firmware; Chrome's Web Serial did.

## Sound

| | |
|---|---|
| Codecs, best first | AAC-LC, 44.1 or 48 kHz, up to 320 kbit/s; SBC, 44.1 or 48 kHz, any mode, bitpool up to 94 |
| Delay | about 150 ms in the box, told to the phone (AVDTP delay report) so that videos stay in step |
| Clocks | the box follows the sender's, up to 0.2 % |
| Volume | AVRCP absolute volume, both ways |
| One driver | left and right are mixed |

Not offered: aptX, LDAC, LC3. The radio is a Bluetooth 4.0 one, and a single 3 inch driver would not show the difference.

## From a music server

The box has no Wi-Fi: a small computer in Bluetooth range makes it a player of Music Assistant and draws the music on it. See [`home`](../home/README.md).
