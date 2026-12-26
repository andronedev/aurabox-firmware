# Research: pairing, codecs, synchronised sound

Notes of 2026-12-24, written **before** the firmware and kept for their sources. What was built is in [speaker.md](speaker.md), [protocol.md](protocol.md) and [`home`](../home/README.md): our own channel carries commands and pictures, not sound.

 Host: ARM926, 200 MHz, no floating-point unit, about 160 KB of RAM.

Evidence marks:

| Mark | Meaning |
|---|---|
| **S** | source read, URL given |
| **M** | measured by me on the local copy of the box's own firmware (bytes only, no disassembly) |
| **B**, **A** | read in [radio](radio.md) and [audio](audio.md) |
| **I** | inference from the above |
| **U** | from memory or a second-hand extract, not checked |

## 1. Decisions

| # | Do | Gain | Effort |
|---|---|---|---|
| 1 | Speaker calls its last phones at wake-up, scans fast, pairs without a code | nothing to do on the phone after the first time | medium, all ours |
| 2 | Correct class, name and inquiry response | found by name at once | very low |
| 3 | NFC sticker with a Bluetooth record | first pairing by a tap on Android, without Play services | sticker, no firmware code |
| 4 | Prove EDR on the box | Android SBC goes from 229 to 328 kbit/s | low, a test |
| 5 | AAC-LC | best codec the iPhone offers; Pixel too | medium |
| 6 | Home audio: A2DP from the Pi first, then our channel carrying mono FLAC | lossless, timestamps, screen frames | low, then high |
| 7 | Raise the UART above 921600 baud | needed for raw PCM or LDAC 990 only | low to try: the divisor exists on paper |

Skip: Google Fast Pair, Apple proximity card, aptX, LDAC, LHDC, LC3.

## 3. Controller

### Features

| Feature | Verdict | Evidence |
|---|---|---|
| Core version | **4.0** | S: `hci_ver=06`, `lmp_subver=8761` in a [2026 log](https://ratatoskr.run/linux-bluetooth/2026/04/9706131/t) of the USB sibling with linux-firmware's patch 0x0e3e4380. The version is printed before the patch loads; after it, not shown |
| EDR 2 and 3 Mbit/s | yes | S: [Realtek product page, archived](https://web.archive.org/web/2020id_/https://www.realtek.com/en/products/communications-network-ics/item/rtl8761atv): all packet types, basic rate and EDR |
| Low energy, dual mode at once | yes, LE links in master mode | S: same page. LE peripheral *connections* are not promised; advertising is used by the original firmware (M) |
| Secure Simple Pairing | yes | S: same page; the original firmware uses it (M) |
| Secure Connections | expect no | I: a [4.1 feature](https://support.apple.com/guide/security/sec82597d97e/web), absent from Realtek's page |
| Extended inquiry response | expect yes | I: arrives with 2.1, like Simple Pairing |
| Interlaced inquiry and page scan | expect yes | M: the commands exist in the original firmware; it uses a standard page scan every 800 ms (B), so ours can be faster |
| Several links | yes, as master and slave at once (scatternet) | S: same page; **no number given** |
| LE 2M, extended advertising, isochronous channels | no | I: later than 4.0 |

Ask the chip at step 3: Read Local Version, Supported Commands, Supported Features, Extended Features pages 1 and 2, Buffer Size. That settles every "expect".

### Which patch, which transport

| Question | Answer | Evidence |
|---|---|---|
| Does Linux know this part on a UART? | **No.** The 8761A entry is `lmp_subver 0x8761, hci_rev 0xa, hci_ver 0x6, HCI_USB`. The only UART 8761 entry is the B | S: [btrtl.c](https://raw.githubusercontent.com/torvalds/linux/master/drivers/bluetooth/btrtl.c) |
| How is a patch picked inside the file? | project id 3 = 8761A; the patch whose chip id = ROM version + 1; last 4 bytes replaced by the version; config appended | S: btrtl.c |
| H4 or H5? | **H4 on this box** | M: `01 03 0C 00`, then `01 17 FC 04 04 60 00 00` (921600 baud) |
| "AT" vs "ATV" | Realtek's own tool has two entries: "RTL8761AT H4" (raw patch `rtl8761at_fw`, no version query) and "RTL8761ATV" (H5, `rtl8761a_fw`) | S: [hciattach_rtk.c copy](https://pastebin.com/raw/xZ1Lh8aY) |
| Which file to load | **the box's own**: patch 19,060 bytes at 0xb6290, config 64 bytes at 0xb6250 of the firmware copy; revision 14655, newer than linux-firmware's 12928 | M |
| linux-firmware's `rtl8761a_fw.bin` | fallback only: container to parse, probably meant for USB and H5 | I |

### Bring-up over H4

1. Start at 115200, wait about 1 s after power. S: hciattach_rtk.c
2. Send 0xFC17 with the 4-byte baud code, wait 50 ms, change our baud. S: same
3. Send patch then config with 0xFC20: 252-byte pieces, index byte, 0x80 on the last, index wraps 0x7F to 1. S: btrtl.c
4. HCI Reset, then read the version again.

[hci_h5.c](https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/plain/drivers/bluetooth/hci_h5.c) shows the same order for H5, with even parity: do not copy its framing.

| Baud | Code (hciattach table) | Payload ceiling 8N1 |
|---|---|---|
| 921600 | 0x6004 | 737 kbit/s |
| 1.5 M | 0x4003, or 0x01128002 commented "8761AT" | 1200 kbit/s |
| 2 M | 0x5002 | 1600 kbit/s |

- The box's config leaves hardware flow control off (M). Above 921600 without RTS/CTS, overruns are the risk (I).
- The SoC's divisor formula, clock / baud - 1 at 60 MHz (B), gives exact values for 1.5 M (39) and 2 M (29). Never tried on the box. The 128-byte buffer then fills in 0.85 or 0.64 ms (I).

### Licence

| Point | Reading (not legal advice) |
|---|---|
| linux-firmware's file | S: [licence](https://git.kernel.org/pub/scm/linux/kernel/git/firmware/linux-firmware.git/plain/LICENSES/LICENCE.rtlwifi-firmware.txt): unmodified binary use and redistribution allowed with the notice; **no reverse engineering or disassembly**. Fine for private loading (I) |
| The box's own patch | not covered by that licence. Read it from the box at install time, do not commit or publish it (I) |

## 4. Quick connection

### Ranked

| Rank | Method | On the speaker | Registration | GrapheneOS | iPhone |
|---|---|---|---|---|---|
| 1 | Code-free pairing + speaker calls back | host stack | none | yes | expected yes (I) |
| 2 | Class, name, inquiry response | a few bytes | none | yes | yes |
| 3 | NFC sticker | nothing; must accept pairing at that moment | none | **yes, in its own code** | not directly |
| 4 | Swift Pair | one LE advertisement | none | no effect | no effect |
| 5 | Apple proximity card | one LE advertisement | needed, EU only | no effect | yes, or test mode |
| 6 | Google Fast Pair | LE service + cryptography | needed | poor | no |

### Rank 1: reconnection

| Setting | Value | Evidence |
|---|---|---|
| Who calls | the speaker pages the last phones at wake-up, most recent first | I |
| Android accepts it | incoming A2DP allowed if bonded and policy not forbidden | S: [A2dpService.java](https://android.googlesource.com/platform/packages/modules/Bluetooth/+/refs/heads/main/android/app/src/com/android/bluetooth/a2dp/A2dpService.java), `okToConnect` |
| iPhone accepts it | common behaviour, no text found | U |
| Page scan | interlaced, every **160 ms**: Linux's "fast connectable" value. Default is 1.28 s, not interlaced | S: [hci_sync.c](https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/plain/net/bluetooth/hci_sync.c), [hci_core.c](https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/plain/net/bluetooth/hci_core.c) |
| Cost | the radio listens about 14 % of the time (two 11.25 ms windows per 160 ms): fine on mains, slower in battery standby | I |
| Memory | link keys of 8 devices | S: a [hobby A2DP sink](https://github.com/DRMx86/esp32-hifi-a2dp-sink) does 8 with automatic reconnection |
| Pairing | Simple Pairing, "no input, no output" | S: [Apple guidelines](https://developer.apple.com/accessories/Accessory-Design-Guidelines.pdf) 56.6 require it |
| Role | accept every role switch; do not insist on being master | S: Apple 56.4 |

Pairing without a code means anyone in range can pair while the window is open. Proposed: known phones always; new ones for 3 minutes after a button press or a home command (I).

### Rank 2: what the phone shows

| Item | Value | Evidence |
|---|---|---|
| Class of device | **0x240414**: audio + rendering services, audio/video, loudspeaker | S: constants in [BluetoothClass.java](https://android.googlesource.com/platform/packages/modules/Bluetooth/+/refs/heads/main/framework/java/android/bluetooth/BluetoothClass.java); it also says a sink must declare rendering |
| Inquiry response | full name and transmit power (Apple 56.5), plus the Audio Sink service | S, I |
| Name | no colon or semicolon | S: Apple 56.5 |
| Icon on stock Android | **headset or headphones, never a speaker**: the settings code has no loudspeaker case | S: [BluetoothUtils.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/packages/SettingsLib/src/com/android/settingslib/bluetooth/BluetoothUtils.java), [A2dpProfile.java](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/packages/SettingsLib/src/com/android/settingslib/bluetooth/A2dpProfile.java) |
| iPhone | uses the class for its interface | S: Apple 56.8 |

### Rank 3: NFC sticker

| Point | Fact | Evidence |
|---|---|---|
| Record | first record, type `application/vnd.bluetooth.ep.oob`: length, address, then name, services, class. Only the address is required | S: [AOSP handover code](https://android.googlesource.com/platform/packages/modules/Nfc/+/refs/heads/main/NfcNci/src/com/android/nfc/handover/) |
| GrapheneOS | same logic in branch 17-qpr2 | S: [its Nfc repository](https://github.com/GrapheneOS/platform_packages_modules_Nfc) |
| First tap | one question on the phone, then pairs and connects | S: `BluetoothPeripheralHandover` |
| Later taps | connects if away, **disconnects if connected** | S: same |
| Discoverable? | no, the phone goes straight to the address | I |
| Pairable? | **yes, and the speaker cannot feel the tap**. A new phone still needs the pairing window open, or a speaker that is pairable but hidden while idle | I |
| Microphone rule | declare Audio Sink only: the phone then does not try the hands-free profile | S: same code |
| iPhone | background reading acts only on a [web address record](https://developer.apple.com/documentation/corenfc/adding-support-for-background-tag-reading); a Bluetooth record is ignored. Way round: a Shortcuts automation ([user report](https://discussions.apple.com/thread/256239486), untested) | S, U |

### Ranks 4 to 6

| Method | Why there |
|---|---|
| Swift Pair | [Microsoft](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/bluetooth-swift-pair): no certification, "BR/EDR only" variant exists. Useful only with a Windows PC |
| Apple proximity card | [Specification R1.1](https://developer.apple.com/download/files/Accessory-Proximity-Triggered-Pairing-Specification.pdf): simple advertisement, no cryptography, but production needs a company ID, self-certification and an EU account. Test mode (company ID 0xFF20) works with our own iPhone app and a developer profile. Return to it with the app |
| Fast Pair | [Google](https://developers.google.com/nearby/fast-pair/fast-pair-faq): company, model ID, three samples to a lab. The phone side is [Play services](https://medium.com/androiddevelopers/connect-your-android-users-with-a-tap-fast-pair-ce31d486baff) (search extract). GrapheneOS users report [no popup or failed pairing](https://discuss.grapheneos.org/d/20046-buds-pro-2-with-pixel-9-fast-pairing-problem). It also had a [hijacking flaw](https://whisperpair.eu) |

## 5. Codecs from phones

### What the phones send

| Phone | Codec | Settings | Evidence |
|---|---|---|---|
| Android | SBC | 44.1 kHz, joint stereo, bitpool up to 53, **328 kbit/s; 229 if the sink has no EDR** | S: [a2dp_sbc.cc](https://android.googlesource.com/platform/packages/modules/Bluetooth/+/refs/heads/main/system/stack/a2dp/a2dp_sbc.cc), a2dp_sbc_encoder.cc |
| Android | AAC-LC | 44.1 kHz stereo, up to 320 kbit/s, bounded by our packet size: announce at least 1021 bytes, the original announces 820 (B) | S: a2dp_aac.cc, same folder |
| Android order | SBC < AAC < aptX < aptX HD < LDAC | the phone takes the highest we announce | S: config.xml, same module |
| iPhone | SBC | stereo, 2 to 53, loudness | S: [Apple guidelines](https://developer.apple.com/accessories/Accessory-Design-Guidelines.pdf), table 52-1 |
| iPhone | AAC-LC | **264,630 bit/s, variable** | S: same, table 52-2 |
| Linux (PipeWire) | SBC XQ | dual channel, 452 kbit/s at bitpool 38 | S: [README](https://gitlab.freedesktop.org/pipewire/pipewire/-/raw/master/spa/plugins/bluez5/README-SBC-XQ.md) |
| LineageOS | SBC dual channel | | S: [LineageOS](https://lineageos.org/engineering/Bluetooth-SBC-XQ) |
| Android 18 beta | SBC dual channel switch, not working yet | | U: [teardown](https://androidauthority.com/android-18-beta-1-sbc-dual-channel-mode-teardown-3745931), search extract only |

### What the box can decode

| Codec | Cost | Open decoder | Verdict |
|---|---|---|---|
| SBC | not measured here; the original does it on this SoC (M) | easy to write | **first**. Announce all modes and a maximum bitpool well above 53, so XQ senders can use it |
| AAC-LC | 33 to 52 MHz at 256 to 320 kbit/s on ARM926 players, up to 73 with slow memory. S: [Rockbox](https://www.rockbox.org/wiki/CodecPerformanceComparison). RAM 21 to 56 KB by project | fixed-point, several | **second**, 17 to 37 % of our CPU |
| HE-AAC | 130 to 200 MHz. S: Rockbox | | never announce |
| aptX | 20 KB RAM; [one ESP32 project](https://github.com/Zapadenec1982/ModESP_BT_Satellite) needed 240 MHz | [libfreeaptx](https://sources.debian.org/copyright/license/libfreeaptx/0.2.2-1), LGPL 2.1+ | rewrite needed; patents not checked. Skip |
| LDAC | about 62 MHz at 96 kHz on a chip **with** floating point. S: [DRMx86](https://github.com/DRMx86/esp32-hifi-a2dp-sink) | [libldacdec](https://github.com/hegdi/libldacdec), MIT, early stage | 330 and 660 kbit/s fit the UART, 990 does not. Later curiosity |
| LC3 | | | impossible: needs [core 5.2](https://www.bluetooth.com/media/le-audio-faqs/) |
| aptX Adaptive, Lossless | | none | impossible |
| LHDC | | licence unclear | pointless |

Do not announce aptX or LDAC "to see": Android would prefer them over AAC at once.

### Where it stops being audible

| Claim | Evidence |
|---|---|
| SBC XQ measures close to aptX HD | S: [SoundExpert](https://soundexpert.org/articles/-/blogs/audio-quality-of-sbc-xq-bluetooth-audio-codec), objective measure, not a listening panel |
| No rigorous public blind test of these codecs was found | search result |
| On one 3 inch mono driver of 5 W, **SBC 328 or AAC is the end of the road**. LDAC and aptX HD would change the label, not the sound | I, judgement |
| Real gains here, in order | EDR (229 to 328), clean mono mix without clipping, equaliser and limiter for the driver, a buffer that never empties, correct delay report for video | I |

Two cheap ideas (I):
- Mix to mono *before* the SBC synthesis filter: one filter bank instead of two.
- Report our delay: the iPhone supports [delay reporting](https://developer.apple.com/accessories/Accessory-Design-Guidelines.pdf) (56.10) for lip sync; maximum 1000 ms, at most once per second.

## 6. Home audio through the Pi

### Sendspin

S: [specification](https://github.com/Sendspin/spec), read today, still changing often.

| Point | Fact |
|---|---|
| Transport | WebSocket found by mDNS, Noise encryption, JSON and binary |
| Audio chunk | type byte 4, 8-byte server time in µs, 4-byte lead, then the audio |
| Codecs | opus, flac, pcm; servers must offer FLAC and 16-bit PCM, one or two channels, 44.1 or 48 kHz |
| Clock | time messages and a two-state Kalman filter in double precision |
| Accuracy | within ±1 ms once stable, target ±0.5 ms |
| Known delay | `output_delay_ms`, 0 to 5000 |
| Lights | loudness, beat, spectrum and peak in binary messages |

The box has no network, so **a bridge on the Pi is the natural design** (I). It terminates Sendspin, keeps the clock filter, and sends the box simple stamped packets.

### Two stages

| | Stage 1: A2DP from the Pi | Stage 2: our L2CAP channel |
|---|---|---|
| Work | none on the Pi: [an existing bridge](https://trudenboy.github.io/sendspin-bt-bridge/) with a delay per speaker | both ends to write |
| Codec | SBC XQ, 452 kbit/s | **mono FLAC**, lossless |
| Screen frames | separate channel | same clock as the sound |
| Delay | 150 to 250 ms (U) | 60 to 100 ms possible (I, to measure) |
| Sync quality | fixed offset, tuned by ear or measured | time stamps |

For synchronised music a *stable, known* delay matters more than a short one. Keep 150 ms or more of buffer for music and use the short path for sounds and lights (I).

### What to send on our channel

| Format | Rate | Through 921600 baud | CPU |
|---|---|---|---|
| PCM 48 kHz mono 16-bit | 768 kbit/s, about 802 with headers in 5 ms packets | **no** | none |
| PCM 44.1 kHz mono | 706 kbit/s | no margin | none |
| **FLAC 48 kHz mono** | typically 400 to 550 kbit/s (U), variable | yes, the buffer absorbs peaks | S: 8 to 13 MHz for *stereo* on ARM926, [Rockbox](https://www.rockbox.org/wiki/CodecPerformanceComparison) |
| SBC 48 kHz mono, bitpool 64 | 408 kbit/s, 2.7 ms frames | yes | low; good for short sounds |

Sendspin servers must be able to send mono FLAC: the Pi can pass the frames on without re-encoding (I).

Prefer **44.1 kHz**: phones use it, and the box's converter makes it within 0.04 % from the boot clock, while 48 kHz needs another clock setting (A).

### BlueZ details

| Point | Evidence |
|---|---|
| Audio packets can be dropped when late only if the socket is flushable **and** the link has a flush timeout; the default is never | S: [l2cap(7)](https://man.archlinux.org/man/l2cap.7.en), [kernel commit](https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/commit/?id=e702112ff68a554bcac16bb03ddc2b8e5425bcbf) |
| Shared radio clock: Android uses HCI Read Clock this way during streaming | S: [commit](https://android.googlesource.com/platform/packages/modules/Bluetooth/+/cbe8d23dd1). To test on our controller with a connection handle |
| If the same Pi radio also serves Wi-Fi at 2.4 GHz, both share the air. A USB Bluetooth adapter, or Wi-Fi at 5 GHz, avoids it | I |

## 7. Two devices at once

| Question | Answer | Evidence |
|---|---|---|
| Two links at once | plausible: Realtek declares active links as master and slave together | S: Realtek page. To prove on the box |
| Two phones | connected together, **one audible** | I: one decoder in RAM |
| Phone and Pi | same; the Pi yields when a phone plays, returns when it stops | I |
| How to know who plays | playback status by AVRCP; an iPhone sends none for system sounds, so a beep need not steal the speaker | S: Apple 56.12.2 |
| Cost | time lost switching between two masters | S: Apple 56.4 |
| Better topology | the Pi's link with the box as master, or one role switch when the phone allows it; never insist | I |

Start with one audio link and the Pi's control channel. Add the second phone after sound is stable.

## 8. Limits no firmware can remove

| Limit | Consequence |
|---|---|
| Controller at core 4.0 | no LE Audio, LC3 or Auracast; Secure Connections not expected |
| No Wi-Fi | Sendspin always needs the Pi |
| UART speed | 737 kbit/s today, 1200 to 1600 on paper; no hardware flow control seen |
| One 3 inch mono driver, 5 W | no stereo; codecs above SBC 328 or AAC are not heard |
| Phones choose the codec | Pixel: SBC 328 or AAC up to 320; iPhone: AAC about 265 |
| iPhone and NFC | Bluetooth stickers ignored |
| Fast Pair and Apple's card | registration, not code |
| Stock Android icon | headphones, not a speaker |
| Full power-off | only the button wakes it |

## 9. Still open

| Point | How to close it |
|---|---|
| Real features, EDR, number of links, buffer sizes | step 3, read commands on the box |
| UART above 921600 | loopback, then HCI at 1.5 M |
| iPhone answering the speaker's call | test with an iPhone |
| AAC and SBC cost on this SoC | benchmark from RAM |
| Delay of A2DP and of our channel | measure; figures here are estimates |
| EDR and the radio report | the original already leaves EDR allowed on outgoing links (B), yet the report covers basic rate only: if EDR is used, it is outside what was tested (I) |
| aptX and AAC patents | not checked; matters only if the firmware is distributed |
