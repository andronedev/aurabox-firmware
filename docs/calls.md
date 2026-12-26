# Phone calls and the microphone

Two firmwares come out of the same code:

| File | Microphone | Calls |
|---|---|---|
| `speaker.bin`, the default | **cannot be opened**: the code that could is not in it, no hands-free service is published, every voice link is refused | the phone keeps them |
| `speaker-calls.bin` | open during a call whose sound goes through the box, closed by everything else | hands-free |

The feature is called `calls` in the crates `bluetooth`, `player`, `product` and `ram`, and `microphone` in `board`. `build.sh` builds both.

**State: proven in the simulated box, not yet on a real one.** What only a real box can tell is marked below.

## How it is used

| Button | A call rings | During a call |
|---|---|---|
| play, short | answers | hangs up |
| play, long | refuses | hangs up |
| power | refuses | hangs up |
| light | | closes the microphone, opens it again |
| minus, plus | volume | volume |

![Ringing, in a call, muted](images/calls.png)

- The red dot is on exactly when the microphone is heard.
- The box rings by itself when the phone does not send its own ring.
- From standby it wakes for the call, then goes back.
- Music from another phone is paused.

## What keeps it closed

1. `board::registers::write` is the only way to a register. In the default build it forces the bits of the microphone off, always. With `microphone` it does the same until `recorder::open(Source::Microphone)`, which only the start of a voice link calls.
2. The 3.5 mm input uses the same recorder of the chip. While it plays, the bits they share are unlocked; those of the microphone itself (its amplifier, its supply, its way to the recorder) stay forced off.
3. The simulator has its own copy of the rule. It fails any test in which a bit moves outside of a call, and checks the registers after the call.
4. A test of the default build has a phone ask for a voice link: refused, and nothing in the program could listen.

## Hands-free profile

The phone opens RFCOMM channel 3 (SDP `0x111E`, version 1.6, features `0x0010`: volume only).

| Order | Box | For |
|---|---|---|
| 1 | `AT+BRSF=16` | says what it can do |
| 2 | `AT+CIND=?` | learns where `call` and `callsetup` are |
| 3 | `AT+CIND?` | their values |
| 4 | `AT+CMER=3,0,0,1` | asks to be told (`+CIEV`) |
| then | `ATA`, `AT+CHUP` | answers, hangs up |

The voice link is accepted with `0x0429`: 8000 bytes each way, any delay, setting `0x0060` (16 bits on our side, CVSD in the air), packets `0x003F`, as the original does. Sound then comes in packets of type 3 on the radio's serial port; the box sends as many bytes as it receives.

**Only a real box can tell** whether the radio, with the settings Divoom gave it, sends voice on the serial port. The original relies on it, so it should.

- **Echo**: the phone removes it. The box helps by lowering the microphone 18 dB while the other side speaks and 250 ms after. The original had its own canceller (Speex).
- **Delay**: 30 ms of the other side waits in the box, 8 to 20 ms of the microphone.

## The recorder of the chip

Read from the original firmware. Addresses are complete; the converter is shared with the battery's.

| Address | Bits |
|---|---|
| `0x400008` | 11..4 divider less 1 of the recorder's clock, 12 its power, 23 on, 25 off |
| `0x40000C` | 6 gate, off when set; 22 reset |
| `0x400028` | 1..0 stop; 2 while it records |
| `0x400058` | 26 off |
| `0x400064` | 12 oversampling, 0 is 512 |
| `0x400068` | 2, 4 off; 6, 8 supplies; 9 more gain; 12..10 gain; 25..22 and 27..26 inputs; 30 on |
| `0x40006C` | 12 amplifier |
| `0x410020` | 4..0 buffer of the recorder: `0x10` + 4 times its number |
| `0x410010` | 4 bits per buffer: pieces of 64 bytes ready |
| `0x490000` | 0 on; 14, 15 number of channels |

`board/src/recorder.rs` has the order. The 3.5 mm input goes through it too: [audio.md](audio.md#the-35-mm-input). At 240 MHz a divider of 59 gives 7945 Hz, brought to 8000 before it leaves.
