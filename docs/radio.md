# The radio: Bluetooth controller link (AK1052C to RTL8761AT)

Our driver is `firmware/board/src/uart.rs` and `radio.rs`. The patch is read from the box and never committed.

Static reading of the original firmware (V2.0.05) and of the chip's boot ROM. Nothing was run on the box.

| Mark | Meaning |
|---|---|
| **P** `addr` | proven: the code at that address does it |
| **L** | likely: inferred, reason given |
| **U** | unknown |

Addresses: `0x829000+` = application (flash offset = address − 0x829000 + 0x10200), `0x800000`–`0x808FFF` = stage 1 in RAM, below `0x8000` = boot ROM.

## 1. Answers

| Question | Answer | Mark |
|---|---|---|
| UART | UART0, base `0x436000` | P `0x8996cc`, `0x8996e2`, `0x8996ee`, `0x803F92` |
| Pins | GPIO 12 and GPIO 13, function "UART0" in `0x400074` bits 23:21 | P `0x803A10`, table `0x804FFC` |
| Which one is TX | not visible, both are switched together | U |
| Reset/enable | GPIO 7, low = controller off, high = running | P `0x8B15A8` |
| Protocol | H4, 8 data bits, no parity, no RTS/CTS | H4: P `0x8C908C`. No parity: L (no such bit is ever set) |
| Baud | 115200, then 921600 for good | P `0x899066`, `0x89907C` |
| Patch | 19060 bytes at flash `0xC6490`; config 64 bytes at flash `0xC6450` | P `0x8B1624` |
| EDR | allowed: 2 and 3 Mbit/s not excluded | P `0x8741A0` |
| Wake pins | none found; standby puts the controller in reset | P for the reset, L for "none" |

## 2. UART0 registers (`0x436000`; UART1 `0x4F6000` has the same layout)

There is no data register: bytes go through two 128-byte buffers in RAM ("L2", section 3).

| Reg | Bits | Meaning | Mark |
|---|---|---|---|
| +0 | 15:0 | divisor = peripheral clock / baud − 1 | P `0x888E68`, `0x82C910` |
| +0 | 21 | port enable, cleared on close | P `0x82C726` |
| +0 | 22 | set by the application, not by the ROM | U |
| +0 | 23 | receive timeout enable | L (set before waiting for status bit 2, cleared after: `0x82C89E`, `0x82C8C4`) |
| +0 | 28 | write 1 before every transmission (resets the TX side) | P `0x803FF0`, ROM `0xB10`; meaning L |
| +0 | 29 | write 1 to restart reception | P written `0x82C894`; meaning L |
| +0 | 30 | written 1 once when reception is set up | P `0x82C7EC`; meaning U |
| +4 | 15:4 | number of bytes to send | P `0x804000`, ROM `0xB28` |
| +4 | 16 | start sending | P `0x804006`, ROM `0xB24` |
| +4 | 19 | 1 = transmitter idle | P `0x803FBA` |
| +4 | 2 | receive timeout: a last incomplete word is available | P used so `0x803ED4` |
| +4 | 1, 2, 3, 30 | status, cleared by writing 1 | P `0x803E64`–`0x803E90` |
| +4 | 28, 26, 23, 22 | interrupt enables, `0x14C00000` | P `0x82C7FE`; bit by bit U |
| +8 | 12:0 | bytes still to send, 0 = done | L (the ROM waits for 0 after a send: `0xB30`–`0xB4C`) |
| +8 | 17:13 | receive write position, in 4-byte words, 0 to 31 | P `0x803ED8` |
| +8 | 24:23 | valid bytes in the last word, used only with +4 bit 2 | P `0x803EDE`, `0x803EEE` |
| +C | 4:0 | receive threshold, set to 7 (8 words = 32 bytes: L) | P `0x82C80A` |
| +C | 11, 5 | bit 11 set; bit 5 written 1 then 0 | P `0x82C812`–`0x82C81E`; meaning U |

Interrupt: `0x400038` bit 2 = UART0 (P `0x82C83C`). Handler `0x803EA8`. `power.md` reports that this line is served as FIQ; I did not check that point.

Divisors:

| Peripheral clock | 115200 | 921600 |
|---|---|---|
| 60 MHz (USB boot, `0x400004` = `0x0802000F`) | 519 = `0x207` (+0.16 %) | 64 = `0x40` (+0.16 %) |
| 114 MHz (original application) | 988 = `0x3DC` (+0.06 %) | 122 = `0x7A` (+0.57 %) |

Clock formula P `0x80488C`: `(N×4+180) MHz / (A+1) / (B+1) >> max(1, C)`, N = bits 5:0, A = 20:17, B = 25:22, C = 8:6 of `0x400004`. Cross-check: the ROM uses divisor 520 for its 115200 console (`0x100C`), which gives 115163 at 60 MHz.

## 3. L2 buffers (`0x410000`)

| Reg | Use | Mark |
|---|---|---|
| `0x410000` 26:20 | base = `0x800000` + (page << 12) | P `0x8082E0`, ROM `0x4234` |
| `0x410000` 10:7 / 14:12 / 11 | buffer number / mode / "apply" | P `0x804AB0` |
| `0x410028` 13:10 / 17:14 | buffer of UART0 TX / RX, value = number − 4 | P `0x80495C`, ROM `0x4410`, `0x4454` |
| `0x41002C` | bit n = buffer n in use | P `0x804CD2`, ROM `0x4288` |
| `0x410030` | 2 bits per small buffer, `(value >> ((n−4)×2)) & 3`, 2 = full | P `0x804AE4`, `0x804ED8` |

| Buffer n | Address | Size |
|---|---|---|
| 0–2 | base + n × 512 | 512 bytes |
| 4–15 | base + (n − 4) × 128 | 128 bytes |

Buffers 4–15 lie in the same 1536 bytes as 0–2 (P `0x804A3C`).

| Who | Base | UART0 TX | UART0 RX | Mark |
|---|---|---|---|---|
| Boot ROM, so also after USB boot | `0x827000` | buffer 6, `0x827100` | buffer 7, `0x827180` | P `0x3C`, `0xA30`–`0xA54`, `0xAD8` |
| Original application | `0x807000` | allocated from 15 down | same | P `0x8083F6`, `0x808082`, `0x804E78` |

`l2_set(n, mode)`, interrupts off (P `0x804AB0`):

| Step | Write to `0x410000` |
|---|---|
| 1 | `v = (old & 0xFFFF087F) \| n<<7 \| mode<<12 \| 0x800` |
| 2 | `v & ~0x800` |

**Writing a TX buffer** (P `0x804B18`): the buffer is two halves of 64 bytes. The 32-bit write at half + `0x3C` hands the half over, so it always comes last, even when those bytes are unused. The ROM does the same for one character: data at `0x827100`, then 0 at `0x82713C` (P `0xAD8`–`0xAF8`). Before each half, wait while the buffer status is 2 (10 µs steps, P `0x804ED8`).

## 4. Power-up sequence for our driver

State left by USB boot (P `0x100C`, `0xA1C`): UART0 on GPIO 12/13 at 115200, buffers 6 and 7 mapped, reception not started. **The ROM prints its console on this line, so the controller may have received text: always reset it.**

| # | Action | Value | Source |
|---|---|---|---|
| 1 | `0x400074` clear bits 18:17 | GPIO 7 as plain GPIO (field shared with GPIO 0–2) | `0x8038C4` |
| 2 | `0x40007C` clear bit 7 | GPIO 7 output | `0x803558` |
| 3 | `0x400080` clear bit 7 | controller in reset | `0x8034C4` |
| 4 | `0x400074` = `(old & ~0x00600000) \| 0x00A00000` | pins to UART0 | `0x803A10` |
| 5 | `0x400108` clear bits 5:3 | GPIO 31 function off | `0x888E44` |
| 6 | `0x40000C` clear bit 3 | UART clock on | `0x8048F4` |
| 7 | `0x40000C` set bit 19, then clear it | UART reset pulse | `0x8048C4` |
| 8 | `0x436000` = `0x30600000 \| 0x207` | 115200 at 60 MHz | `0x888E70` |
| 9 | map TX: `0x410028` 13:10 = 2; `l2_set(6, 0)`; `0x41002C` \|= `0x40` | done by the ROM already, harmless to repeat | `0x804C68` |
| 10 | map RX: `0x410028` 17:14 = 3; `l2_set(7, 0)`; `0x41002C` \|= `0x80` | same | `0x804C68` |
| 11 | `0x436000` \|= bit 30, then \|= bit 23 | reception | `0x82C7EC` |
| 12 | `0x436004` \|= `0x14C00000` | interrupt enables (whether polling needs them: U, keep them) | `0x82C7FE` |
| 13 | `0x43600C`: clear 4:0, then \|= `0x827`, then clear bit 5 | threshold 7, restart | `0x82C808` |
| 14 | software read position = 0 | | `0x82C83A` |
| 15 | wait 100 ms | after step 3 | `0x8B15C2` |
| 16 | `0x400080` set bit 7 | controller runs | `0x8B15C8` |
| 17 | wait 500 ms | | `0x8B15CC` |
| 18 | send `01 17 FC 04 04 60 00 00` | switch to 921600 | `0x8B15D4` |
| 19 | wait 50 ms | answer not checked by the original; expect `04 0E 04 xx 17 FC 00` at 115200 (L, Realtek's own Linux tool reads it there) | `0x8B15DC` |
| 20 | `0x436000` = `0x30E00000 \| 0x40` | 921600 at 60 MHz | `0x82C914` |
| 21 | `0x436004` \|= `0x14400000`; read position = 0 | | `0x82C920` |
| 22 | send the patch, section 6 | | `0x8B1624` |
| 23 | HCI start-up, section 7 | | `0x881760` |

- In the original, steps 4–14 come before 1–3. Holding reset first is our change, because of the ROM console.
- Steps 9 and 10 use the ROM's buffers. The original takes other numbers with the same registers.
- Before each write of `0x400080` the original clears `0x400034` bit 10 and sets it again after (P `0x8034C4`). It masks an interrupt: not needed when polling (L).
- No other clock or supply is given to the controller by the Bluetooth code (P for that code). GPIO 41 rises at switch-on; whether it also feeds the controller is U, so raise it first.

## 5. Sending and receiving

### Send (P `0x803F88`), per chunk of at most 128 bytes

| # | Action |
|---|---|
| 1 | wait `0x436004` bit 19 = 1 |
| 2 | `l2_set(6, 0)` |
| 3 | copy into `0x827100`; per half, 60 bytes then the word at +`0x3C` (always written) |
| 4 | `l2_set(6, 3)` |
| 5 | `0x436000` \|= bit 28 |
| 6 | `0x436004` = `((old & 0xFFFF000F) \| len<<4 \| 0x10000) & 0xBFFFFFFB` |

Shorter variant from the ROM, one byte (P `0xAC4`): word at `0x827100`, 0 at `0x82713C`, `0x436000` \|= bit 28, `0x436004` = `0x10010`, wait `0x436008` & `0x1FFF` = 0. Good first test.

### Receive (P `0x803E48`, `0x803EC0`)

| # | Action |
|---|---|
| 1 | `st` = `0x436004`; write back each status bit that is set (1, 2, 3, 30) |
| 2 | `w` = `0x436008` bits 17:13, `r` = bits 24:23 |
| 3 | `st` bit 2 set and `w` > 0: `end = (w−1)×4 + r`; bit 2 set and `w` = 0: `end = r`; else `end = w×4` |
| 4 | `w` > `prev`: read `prev×4` to `end` |
| 5 | `w` < `prev`, `w` = 0, bit 2 set: read `0x7C − prev×4 + r` bytes from `prev×4` |
| 6 | `w` < `prev`, other cases: read `prev×4` to 128, then 0 to `end` |
| 7 | `w` = `prev`: if buffer status is 2, `l2_set(7, 0)` |
| 8 | `prev = w` (after a timeout the next byte starts on the next word) |

| Point to watch | Detail |
|---|---|
| Time limit | 128 bytes without flow control fill in **1.39 ms** at 921600. Use the interrupt, or poll faster than that at all times, screen refresh included |
| Fallback | a 5 ms timer reads leftovers when the position moved and then stayed still (P `0x803D54`). It suggests that no timeout event comes when a message is a multiple of 4 bytes (L) |
| Timeout with `r` = 0 | the formula then drops 4 bytes unless the hardware adds an empty word: U. Test: HCI Reset answers 7 bytes, a patch chunk answers 8 |
| Race (our remark) | the position can move between the reads of +4 and +8: read again until both are stable |

## 6. Patch download

| Item | Value | Mark |
|---|---|---|
| Patch | flash `0xC6490`–`0xCAF03`, `0x4A74` = 19060 bytes, RAM `0x8DF290` | P `0x8B163C`, `0x8B16F0` |
| Config | flash `0xC6450`, 64 bytes, RAM `0x8DF250` | P `0x8B167E` |
| Stream | patch then config = 19124 bytes | P `0x8B1756` |
| Packet | `01 20 FC (n+1) index data[n]`, n = 252 | P `0x8B16C2` |
| Count | 76 packets, index 0 to 75; the last carries 224 bytes and index `0xCB` (75 with bit 7) | P `0x8B16E4` |
| Answer | Command Complete, expected `04 0E 05 xx 20 FC status index` | only byte 0 = 04 and the length are checked: P `0x8B178A`. Content L |
| Wait | 40 ms per packet, 1100 ms for the last | P `0x8B1632`, `0x8B1730` |
| On error | no retry, start-up goes on | P `0x8B174C`, `0x899090` |
| Version choice | none: no version is read, the only patch is always sent | P `0x899058` |
| After it | nothing special; next command is HCI Reset | P `0x89908A` |
| Speed after it | stays 921600, the config holds the same code `0x6004` | P `0xC6464` (flash) |

Config bytes (`55 AB 23 87`, length `003A`, then offset, length, data):

| Offset | Data | Meaning |
|---|---|---|
| `0x00F4` | `00 00 00 00 05 50 00 00` | U |
| `0x000C` | `04 60 00 00 50 C5 EA 19 E0 1B F1 AF 58 01 A4 0B` | UART: 921600; byte 12 = `0x58`, bit 2 clear = no RTS/CTS (rule of Linux `btrtl.c`) |
| `0x0027` | `63` | U |
| `0x00FE` | `01` | U |
| `0x015B` | `0B 0B 0B 0A` | U (transmit power is a guess) |
| `0x01E3` | `00` | U |
| `0x003C` | `78 56 34 AA AA AA` | Bluetooth address, low byte first. **Replace it** at config offset `0x3A` (P `0x8B1692`) |

The box's address is in its settings at flash `0x1C05F4`, high byte first (P `0x8990A8` reverses it).

### Compared with Linux

| Point | Result |
|---|---|
| Patch format | different: `rtl8761a_fw.bin` is a "Realtech" container of 4 patches; ours is one bare patch, no header. It can be sent as is |
| Patch content | none of the 4 matches (9048, 20204, 22176, 22640 bytes; ours 19060) |
| Last 4 bytes | `46 EA 4C 1C`, version `0x1C4CEA46` (L, Linux puts the version there) |
| Config format | same as Linux (`55 AB 23 87`) |
| Realtek's tool `hciattach_rtk.c` | lists a separate "RTL8761AT H4" with its own `rtl8761at_fw`, no version check, same speed code: agrees with the above |


| Extracted file | Bytes | SHA-256 |
|---|---|---|
| `rtl8761at_patch.bin` | 19060 | `c20fcabcaed00419d58f6a4414cc2b9bb835fb11aaaaa5ed65754fcd3d318d79` |
| `rtl8761at_config.bin` | 64 | `4e1c0f21729067d057b57b195aea6d1730f7a911062e1580e67827e425798905` |

## 7. HCI commands after the patch

Order P: state machine `0x881760`, table `0x881784`. Each waits for the previous answer, 5 s limit (`0x8823BC`).

| # | Opcode | Command | Parameters |
|---|---|---|---|
| 0 | 0C03 | Reset | |
| 1 | 1001 | Read Local Version | |
| 2 | 1005 | Read Buffer Size | |
| 3 | 0C31 | Controller to Host Flow Control | `01` (ACL) |
| 4 | 0C33 | Host Buffer Size | `34 03 B4 04 00 04 00` (ACL 820 × 4, SCO 180 × 4) |
| 5 | 1009 | Read BD_ADDR | `FC1A` + address instead if HCI version < 6 |
| 6 | 0C56 | Simple Pairing Mode | `01` |
| 7 | 0C20 | Authentication Enable | `00` |
| 8 | 0C01 | Event Mask | `FF` × 8 |
| 9 | 0C47 | Page Scan Type | `00` standard |
| 10 | 0C43 | Inquiry Scan Type | `01` interlaced |
| 11 | 0C52 | Extended Inquiry Response | FEC `01`, name only |
| 12 | 0C24 | Class of Device | `04 04 24` (`0x240404`) |
| 13 | 0C18 | Page Timeout | `0x1F40` (5 s) |
| 14 | 0C13 | Local Name | `AuraBox-audio`, 248 bytes |
| 15 | 0C1C | Page Scan Activity | `00 05 12 00` (800 ms, 11.25 ms) |
| 16 | 0C1E | Inquiry Scan Activity | `00 0A 12 00` (1.6 s, 11.25 ms) |
| 17 | 0C1A | Scan Enable | `02` |
| 18 | 0C1A | Scan Enable | `03` |
| 19 | 080F | Default Link Policy | `05 00` or `01 00` |
| 20 | 0C6D | LE Host Support | `01 01` |
| 21 | 2002 | LE Read Buffer Size | |
| 22 | 2009 | LE Scan Response | `02 01 02` |
| 23 | 2008 | LE Advertising Data | `02 01 02` + name `AuraBox-light` |
| 24 | 2006 | LE Advertising Parameters | `00 01 00 10 00 00 00`, address 0, `07 00` |
| 25 | 200A | LE Advertising Enable | from a flag |
| 26 | 200B | LE Scan Parameters | `00 20 00 10 00 00 00` |
| 27 | 200C | LE Scan Enable | from a flag |

| Topic | Finding | Mark |
|---|---|---|
| EDR, outgoing link | Create Connection packet types `0xCC18`: all EDR "do not use" bits are 0, so 2 and 3 Mbit/s allowed | P `0x8741A0` |
| EDR, incoming link | Change Packet Type (`040F`) never sent, controller defaults stay | P (all callers of `0x882390` read) |
| Voice setting | `0C25` never sent; `0060` given inside the SCO commands | P `0x874144`, `0x87424C` |
| Pairing | IO capability `03 00 00`: no screen, no keys | P `0x882594` |
| Role when accepting | `01`, stays peripheral | P `0x8742D0` |
| Link timeout | `0C37`, 5 s | P `0x8813A0` |

Room for improvement in our driver: page scan is standard with an 800 ms interval (an interlaced scan or a shorter interval makes reconnection faster), and the host announces 820-byte ACL packets while a 3-DH5 packet holds 1021.

## 8. Wake and sleep

| Point | Finding | Mark |
|---|---|---|
| Pins used by the Bluetooth code | GPIO 7, 12, 13 only | P for this code |
| Host-wake / controller-wake pin | none found in the GPIO calls. A pin reached through a variable cannot be excluded | L |
| Sleep command to the controller | none; Sniff (`0803`) exists for a link only | P |
| Bluetooth stop | GPIO 7 low, then UART closed | P `0x899094` |
| Entering standby | stops Bluetooth (`0x8A0B04`), then GPIO 7 low, GPIO 42 high, GPIO 41 low | P `0x829110` |
| After wake-up | GPIO 7 low, GPIO 42 high, GPIO 41 high | P `0x829158` |
| GPIO 42 | input with a 50 ms check in normal use, output high in standby; role U | P `0x899190` |

**Consequence**: in original standby the controller is off, so a phone cannot wake the box. To wake it over Bluetooth, our firmware must keep GPIO 7 high and stay able to notice traffic on the UART. Whether GPIO 12/13 can wake the main chip from its deep sleep is U here; the separate `power.md` finds them on the wake list, to try on the box.

## 9. Still unknown

| Unknown | How to settle it |
|---|---|
| TX/RX order of GPIO 12 and 13 | not needed by the driver; a probe on the board |
| Receive timeout with `r` = 0 | log +4 and +8 for the 7-byte and 8-byte answers |
| Bits +0:22, +0:30, +C:5, +C:11 | copy the original values |
| Whether polling works with interrupts left off at `0x400038` | first test: HCI Reset at 115200, no patch |
| Config entries `F4`, `27`, `FE`, `15B`, `1E3` | keep as they are |
| Chip and Bluetooth version | read the answer to `1001`, before and after the patch |
| GPIO 41 and the controller's supply | HCI Reset with GPIO 41 low, then high |
