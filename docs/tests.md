# What has been tried

The firmware is installed for good on one real box since 2026-12-26. The rest passes its tests in a simulated box.

| | Simulated box | Real box |
|---|---|---|
| Phones, AAC, buttons, bass boost, standby | yes | **yes**: 3 min 50 s without a lost packet, processor 54 % busy, phone back in 0.3 s |
| SBC, two phones | yes | no |
| Normal sound of today | yes | **yes**, measured and chosen by ear. Bass boost of today: not heard |
| Menu, views | yes | **yes** |
| Song, title and beat | yes, and on eight real songs | installed, not checked in detail |
| Alarm | yes | yes |
| Sleep timer, 3.5 mm input | yes | no |
| Calls | yes | no. It is not known yet if the radio gives the voice |
| Backup of the original | yes | **yes**, two identical reads |
| Install, update | yes | **yes**, once each |
| Restore | yes | rehearsed: the way back was tried before installing |
| Cable pulled in the middle | yes | no |
| [Player for Music Assistant](../home/README.md) | yes, with a real Sendspin server | no |

The simulated box runs the real program on an emulated chip, with a simulated phone on the other side:

| Test | Result |
|---|---|
| Whole-program scenarios | 26 of 26, and 28 of 28 with calls |
| Pure note, AAC or SBC, 44.1 and 48 kHz | everything else 57 to 60 dB below |
| Through the 3.5 mm input | 55 dB below |
| Processor, music | 71 to 80 %, counted high on purpose |
| Processor, standby | 0.7 % |
| Crash, hang, silent radio, silent flash | the box recovers each time |
| Microphone | every register write checked, no bit moved outside of a call |

What was seen on the real box, run by run: [the speaker program](speaker.md#on-the-real-box).
