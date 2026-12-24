# Power, standby and wake-up

Static reading of the original firmware (stage 1 at `0x800000`, application at `0x829000`, ROM at 0), 2026-12-24.
Nothing here was run on the box.

- **P [address]**: proven by the code at that address. Proves what the original does, not what the hardware does with it.
- **L**: likely. **U**: unknown.
- `|=` sets bits, `&= ~` clears bits. "Unplugged" = GPIO 19 reads 0 (`0x400098` bit 23).

## 0. What to do with it

| Need | Way | Confidence |
|---|---|---|
| Stay on after USB boot | nothing to hold | L |
| Standby, Bluetooth listening | screen, amplifier, DAC, USB off; slower clocks; wait-for-interrupt; Bluetooth reset pin GPIO 7 kept **high** | each step P, the whole never done by the original |
| Remote wake-up from standby | UART0 interrupt | P (the original receives Bluetooth this way) |
| Remote wake-up from deep sleep | UART0 pins GPIO 12 and 13 are on the wake list | L, to try on the box |
| Real power off | section 1, unplugged only | P |

Recommended first version: light standby (section 4), not deep sleep.

## 1. Staying on and switching off

### What holds the power
- No GPIO latch found. GPIO 34 is the speaker amplifier enable: low on "HP IN", high on "HP OUT" **P [0x899222-0x89923E]**.
- Button released early on battery: the software is still running and switches itself off **P [0x8998AA-0x8999B6, 0x888950]**. So the supply holds by itself once started: **L**.
- No ROM access to `0x40008C` was resolved. A RAM program from USB boot runs after stage 1 set up the supply registers: nothing more to do **L**.

### Supply register writes at boot, in order (all P)
| Step | Code | Write |
|---|---|---|
| 1 | 0x808434 | GPIO 34 low, GPIO 41 low, 200 ms |
| 2 | 0x808134 | `0x40008C \|= 0x10020000`, `&= ~0x200`; `0x400098 \|= 0x67`; `0x400050 \|= 8` |
| 3 | 0x803778(1) | `0x400094 \|= 0x20000`, 5 ms, `0x40008C \|= 0x20000000`, 5 ms |
| 4 | 0x803B14(1) | `0x40008C &= ~0x400`, `\|= 0x800` |
| 5 | 0x803B38 | `0x40008C` bit 1 low, then high (**L**: acknowledges the power key; same pulse on each power-key interrupt, 0x8036F0) |
| 6 | 0x803758(4) | `0x40008C` bits 14:12 = 4, `\|= 0x80010008` (internal LDO mode) |
| 7 | 0x8B0C7E(6) | `0x40008C` bits 8:6 = 6 (**L**: 3.3 V setting) |

### Start decision (P [0x899754])
| Case | Result |
|---|---|
| Unplugged, battery below 3500 mV | power off [0x8997DA] |
| Unplugged, power key held 500 ms (25 x 20 ms) | starts [0x899890-0x8998BA] |
| Unplugged, key released early | starts only if the alarm fired (`0x40004C` bit 23), else power off |
| Plugged, key released early | charge loop of section 2, unless alarm |
| Plugged, GPIO 16, 15 or 0 low, or GPIO 2 high | USB boot [0x8997FE-0x899870] |

### Power off (P, same at 0x82BF98, 0x888A6E, 0x888BE6, 0x8997EC, 0x89AFB8)
1. `0x40008C &= ~0x400`, `|= 0x800`
2. `0x40008C &= ~0x200`
3. RTC register 7 `|= 0x80` (bus in section 8), wait 6 ms
4. `0x40008C |= 0x31`, repeat 3 and 4 until the power drops

Always done with GPIO 19 = 0. Effect while plugged in: **U**; the original never tries.

## 2. Switched off while plugged in

P [0x888AA0], same loop at boot [0x888950].

- Triggers: event `0x103A` with `0xFF00` (user), `0xFF01` (battery low), `0xFF02` (auto power off).
- Sequence: alarm prepared, GPIO 34 low, 500 ms, GPIO 41 low, 500 ms, audio off, watchdog off, screen off.
- Then it polls, CPU running, no sleep:

| Polled | Action |
|---|---|
| alarm time reached | restart `0x801DA0` |
| power key (GPIO 20 = 1) | restart |
| battery at or above 4100 mV | LED pin 47 changes |
| unplugged | power off |

**It listens to nothing else: no Bluetooth, no UART.** This is why the box cannot be switched on remotely today.

## 3. Deep sleep

Path P: 0x8A08C0, 0x899730, 0x8291D8, 0x8B1244. Never plugged in: GPIO 19 = 1 restarts the chip before the sleep [0x8291FC-0x829212] and after it [0x829274-0x82928A].

### Entry
1. Watchdog off. `0x40008C &= ~0x20000000`, 5 ms.
2. Button interrupts off, `0x400034 = 0`.
3. **GPIO 7 low**, GPIO 42 high, GPIO 41 low [0x829110].
4. Wake sources in `0x400050`:

| Source | Writes | Code |
|---|---|---|
| Analog keypad off | bits 9, 12 set then cleared; bits 11, 14 cleared | 0x8B11E0(0) |
| USB plug on | bit 25 set then cleared; `0x40003C` bit 26 = 1 if plugged now, else 0; bit 27 set | 0x8B1180(1) |
| Voice off | bit 17 cleared; `0x40006C \|= 0x1000000`; `0x400068 &= ~0x80`; `0x40005C \|= 0x14` | 0x8B10B8(0) |
| Power key on | bit 22 set then cleared; bit 24 set | 0x8B11C2(1) |
| Alarm on (**L**) | bit 4 set | 0x8B1218(1) |

5. Save `0x400074, 7C, 84, 9C, A0, 94, 8C`.
6. `0x400040 = 0xFFFFFFFF`, then 0 (clears the GPIO wake flags).
7. Analog off [0x8B02D4]: call 0x8AFD3E, then `0x40005C |=` 0xC00, 0x1000, 0x30000, 0xE0040000, 8, 0x10, 1, one write each.
8. `0x400094 = saved & ~0x40000`, `0x40008C = saved & ~0x20000000`.
9. **`0x400004 |= 0x3000`, then poll until bit 13 reads 0** [0x8B128E-0x8B129E].

### Exit
- Execution continues after the poll: RAM and CPU state are kept **P**.
- Restore `0x40008C, 94, 74, 7C, 84, 9C, A0`, then the analog part [0x8B031A].
- GPIO 41 high; GPIO 7 stays low, so Bluetooth has to be started again from its reset [0x829158].
- `0x40008C` bit 29 back on with the sequence of step 3 at boot, watchdog on.

### Wake cause, `0x400050` (P [0x8B12C2])
| Source | Status | Enable | Clear | Returned |
|---|---|---|---|---|
| USB plug | 26 | 27 | 25 | 4 |
| Voice | 16 | 17 | 15 | 8 |
| Power key | 23 | 24 | 22 | 0x20 |
| Analog keypad A / B | 10 / 13 | 11 / 14 | 9 / 12 | 0x10 |
| GPIO | `0x400048` | `0x400044` | `0x400040` | (pin << 8) \| 1 |
| Alarm | none of the above | | | 2 |

### GPIO wake-up
- `0x40003C` polarity (bit set = wake on low, **L**, 0x8B073E), `0x400044` enable (0x8B0712), `0x400048` status, `0x400040` clear.
- Bit to GPIO, P [0x8B07D0]:

| Bit | GPIO | Bit | GPIO |
|---|---|---|---|
| 0-2 | 0-2 | 14-15 | 22-23 |
| 3-5 | 5-7 | 16-20 | 25-29 |
| 6-9 | 10-13 | 21 | 43 |
| 10-11 | 15-16 | 22 | 47 |
| 13 | 18 | 23-26 | 51-54 |

- The enable and polarity functions have **no callers found**: the original never uses GPIO wake-up.
- The four other buttons (GPIO 0, 2, 15, 16) are on the list.

### Can Bluetooth wake it?
| Fact | Status |
|---|---|
| GPIO 7 is the reset of the Bluetooth controller, active low: low 100 ms, high, 500 ms, then HCI commands | P [0x899074-0x899078, 0x8B1570, 0x8B157E, 0x8B15A8] |
| The original holds that reset during deep sleep, so it can never be woken by Bluetooth | P [0x829110-0x829124] |
| Bluetooth is on UART0 `0x436000`, 115200 then 921600 baud | P [0x899066-0x899080, 0x888DFC] |
| UART0 takes the pins GPIO 12 and GPIO 13 (`0x400074` bits 22:21 = 1, bit 23 = 1) | P [0x803A10, pin table 0x804FFC] |
| Both can wake the chip: bits 8 and 9 | P for the list, never exercised |
| Which of the two is the receive pin | U |
| The controller keeps its supply when `0x40008C` bit 29 and `0x400094` bit 18 go off, and with GPIO 41 low | U |
| Bytes received while waking up | L lost; the first event has to be recovered |

Test to run: GPIO 7 kept high, both pins set to GPIO, `0x40003C` and `0x400044` bits 8 or 9 set, steps 5 to 9, then a phone connects.

## 4. Lighter savings

### Clock register `0x400004`
| Bits | Meaning | Status |
|---|---|---|
| 5:0 | N, PLL = 4N + 180 MHz | P [0x80488C, 0x8B6A44] |
| 8:6 | S, bus shift, 0 counts as 1 | P [0x80488C] |
| 12 | apply a PLL change, reads 0 when done | P [0x8B6A18-0x8B6A22] |
| 13 | sleep | P [0x8B1290] |
| 14, 26 | apply a divider change, read 0 when done | P [0x829396-0x8293A6] |
| 15 | other CPU clock source ("fast") | L [0x8293D4, 0x8B1984] |
| 20:17 | A | P |
| 25:22 | D | P |
| 30:27 | CPU divider - 1 | L [0x8B6944, 0x8B6A0E] |

Bus clock = PLL / (A+1) / (D+1) >> S. The original starts the PLL at 228 MHz [0x888CC0].

To slow the bus down, P [0x829348]:
1. Interrupts off.
2. `v = [0x400004]`, clear `0x3C00000` (D), `0x1E0000` (A), `0x1C0` (S).
3. `v |= A << 17 | S << 6 | 0x04004000`, write.
4. Wait until bits 26 and 14 read 0.
5. UART dividers again: low part of `0x436000` = bus clock / baud - 1 [0x829300].
6. Interrupts on. When going **up**, the flash and SD timings are set before the change; when going **down**, after [0x829370, 0x8293B4].

Lowest bus clocks the original asks for: 29 MHz with USB device [0x889172], 14 MHz with USB host [0x8BF18C]. The timers run from 26 MHz and do not depend on it (**L**).

### Clock gates `0x40000C`
Bit n = 1 stops block n [0x8048F4]. Bit n+16 set then cleared = block reset [0x8048C4].

| n | Block | Status |
|---|---|---|
| 1, 9 | SD interfaces | L [0x82ABE6-0x82AC12] |
| 3 | UARTs, **keep on** | P [0x888E56] |
| 4 | USB `0x470000` | P [0x8890E0] |
| 5 | DAC | L [0x8B0402] |
| 6 | ADC | L [0x8AF858] |
| 8 | flash controller `0x4A0000` | L [0x8086A8] |
| 12 | second SPI `0x4E0000` | L [0x808680] |
| others | | U |

USB off, P [0x804056]: `[0x470001] = 0` (byte), `0x400058 &= ~4`, gate 4, reset 4.

### Wait for interrupt
`mcr p15, 0, r0, c7, c0, 4` in ARM mode, P [0x80185C]. The original does it in its main loop each time there is no message [0x801A66-0x801A6E], Bluetooth running.

### Supplies on GPIO
| GPIO | Role | Status |
|---|---|---|
| 41 | high at switch-on, low when off or asleep; screen quality depends on it | P [0x8888E0, 0x888AB8]; what else it feeds: U |
| 7 | Bluetooth reset, low = reset | P, see section 3 |
| 42 | set high before and after sleep; elsewhere read as an input, inverted, `0x400098` bit 20 | P [0x82912E, 0x803516]; role L: jack detection |
| 34 | amplifier enable | P |

### Proposed standby (design, not tried)
1. Screen cleared, GPIO 34 low, DAC off. GPIO 41 low **only after checking that Bluetooth survives it**.
2. GPIO 7 stays high, UART0 interrupt stays on.
3. Gates 1, 4, 5, 6, 9, 12. Gate 8 only if nothing reads the flash.
4. Bus clock down, UART divider again, check 921600 baud still fits.
5. Slow tick (up to 2.5 s) and wait-for-interrupt.
6. Wake on Bluetooth data, buttons, alarm or plug.

## 5. Interrupts and timers

### Vectors
- The ROM vectors jump into RAM; stage 1 brings its own table in its image.

| Address | Vector | Original handler |
|---|---|---|
| `0x800004` | undefined instruction | 0x800108 |
| `0x80000C` | prefetch abort | 0x801640 |
| `0x800010` | data abort | 0x8016DC |
| `0x800018` | IRQ | 0x801550 |
| `0x80001C` | FIQ | 0x801518 |

- To install ours: write an ARM branch at `0x800018` (and `0x80001C`), clean the caches if they are on.
- Stacks of the original, P [0x801A78]: FIQ `0x807800`, IRQ `0x828200`, abort `0x807000`. Set our own.

### Controller
Pending `0x4000CC`, IRQ enable `0x400034`, FIQ enable `0x400038`, 1 = enabled. P [0x801518-0x8015A4].

| Line | Source | Status |
|---|---|---|
| 0 | transfer buffers `0x410000` | L [0x8046D8, 0x804A90] |
| 2 | UART0 `0x436000`, Bluetooth, **served as FIQ** | P [0x82C786, 0x82C83C, 0x803EA8] |
| 6, 7 | USB (6 enabled by the driver) | P for 6 [0x8890A2, 0x804F98] |
| 10 | system group, below | P [0x803A84] |
| 16 | UART1 `0x4F6000`, FIQ | P [0x803EB4] |

System group `0x40004C`, enable bit then status bit (+16):

| Enable | Status | Source |
|---|---|---|
| 1 | 17 | timer 1 |
| 4 | 20 | GPIO |
| 5 | 21 | timer 2 |
| 7 | 23 | alarm |
| 8 | 24 (L) | RTC timer |
| | 22 | RTC bus ready |

GPIO interrupts: enable `0x4000E0` (0-31) and `0x4000E4` (32+), level `0x4000F0` / `0x4000F4` (0 = fires when high). The handler flips the level after each event [0x80366C].

UART0: receive setup [0x82C7EC-0x82C81E], flags in `+4`: bits 1, 2, 3, 30 written back to acknowledge [0x803E64-0x803E90].

### Periodic tick
P [0x888D94, 0x803BEC], timers count at 26 MHz:
1. `0x400018 = 26000` (1 ms; 26 bits, so 2.58 s at most)
2. `0x400018 |= 0x0C000000` (load and start)
3. `0x40004C |= 2`
4. `0x400034 |= 0x400`
5. CPSR I bit cleared

Handler: line 10 pending, `0x40004C` bit 17 set, then `0x400018 |= 0x10000000`. It reloads by itself.
Timer 2: `0x40001C`, same layout, enable bit 5. Its current value, counting down: `0x400104` bits 25:0 [0x803D24].

## 6. Watchdog and restart

The watchdog is in the RTC block. **L**: deduced from its use, no text names it.

| Action | Writes | Code |
|---|---|---|
| Start | reg 7 `\|= 0x20`; reg 7 `&= ~0x3C00`; reg 6 = `0x2000 \| 0x1400` | 0x899712 |
| Feed | reg 7 `\|= 0x40` | 0x82DFF4 |
| Stop | reg 7 `&= ~0x3C00`; reg 6 = 0 | 0x8996FC |

- Fed every second (100 x 10 ms) while the main loop is alive [0x888902, 0x89A222, 0x82DFD8].
- Unit of the count: U. 1/1024 s would give 5 s.
- Started after the USB boot test [0x899878]: not running in a program started by USB boot.

| Function | What it does | Status |
|---|---|---|
| 0x801D90 / 0x801D98 | interrupts off / on, nothing more | P |
| 0x801DA0 | **software restart**: interrupts off, caches and MMU off, `0x40000C \|= 0xFFFF0000` then `&= ~0xFFFF0000`, `0x41002C = 0`, jump to 0 | P |
| 0x80180C | **enter USB boot**: caches and MMU off, `0x40000C = 0xFE63`, SVC mode, SP `0x826F00`, `0x410000 = 0x02700020`, `0x41002C = 0`, jump to ROM `0xFCC` | P |

A real hardware reset is not used by the original; letting the watchdog expire should give one (**L**).

## 7. Charging

| Question | Answer |
|---|---|
| Charge state pin or register | none found. "Full" is only battery voltage at or above 4100 mV [0x888A32, 0x82DAE8] |
| Plugged in | `0x400098` bit 23 P |
| Battery steps | 3500 critical, 3600 warning, 3650, 3700, 3800, 3920, 4100 mV P [0x82DA78] |
| Other status bits of `0x400098` (0, 1, 2, 5, 6) | posted as event 5, which the main loop ignores [0x803AC8-0x803ADA, 0x801DE6-0x801DFA]. Meaning U |
| Can software limit or stop the charge | **U**. The original never does |

Setters never called, possible charger settings. **Do not try them blindly on a lithium battery.**

| Code | Field |
|---|---|
| 0x8B0CB6 | `0x40008C` bit 25, bits 24:23 |
| 0x8B0CDE | `0x40008C` bits 22:21, 20:18 |
| 0x8B0CFC | `0x40008C` bits 27:26 |
| 0x8B0C9A | `0x400090` bit 6, bits 2:0 |

Safe way for a box that stays plugged in: a switched socket driven by the battery voltage.

## 8. Clock and alarm

### Bus, P [0x8037B0, 0x803824, 0x8037E0]
- Ready: `0x40004C` bit 22 = 1. Wait for it before and after each access.
- Read: `0x400020 = (old & ~0x3FC000) | reg << 14 | 0x022A0000`; value = `0x400024 & 0x3FFF`; then `0x400020 &= ~0x2000000`.
- Write: `0x400020 = (old & 0xFFC00000) | reg << 14 | value | 0x02280000`; then `0x400020 &= ~0x2000000`.

### Registers
| Reg | Content |
|---|---|
| 0 | seconds 5:0, minutes 11:6 |
| 1 | hour 4:0, day 9:5, weekday 12:10 |
| 2 | month 3:0, year - 2000 10:4 |
| 3, 4, 5 | alarm, same layout, bit 13 = enable |
| 6 | watchdog or timer count, bit 13 = enable |
| 7 | bit 0 clear alarm flag, 3 apply the time (wait for 0), 4 latch before reading, 5 and 6 watchdog, 7 power off, 13:10 mode |

- Init: 0x888D34. Set time 0x8B0E44, get 0x8B0EB4, set alarm 0x8B0F14 (then `0x40004C |= 0x80`), clear flag 0x80386C.
- The alarm can start the box from off: the start code tests `0x40004C` bit 23, "alarm_reg soft_power_on" P [0x899920-0x89993A].

## 9. Flash: settings and updates (description only)

### Low level, P
| Operation | Flash command | Code |
|---|---|---|
| Erase 64 KB, the only size used | `D8` | 0x82BB44 |
| Erase 4 KB, no callers | `20` | 0x82BBA0 |
| Program 256 bytes | `06`, `02`, then status `05` | 0x82BBFC |
| Read | `03` or `6B` | 0x800D88, 0x800DE8 |

Sizes come from the stage 1 header: 4 MB, 256-byte pages, 64 KB blocks [0x800040-0x800050].

### Settings
- File `PROFILE`, start rounded up to a 64 KB block: `0x1B5200` gives **`0x1C0000`** P [0x89A5E2-0x89A5F4]. Not compared with the backup.
- 11 records, `0x1410` bytes in all. Read 0x89F708(id, buffer), write 0x89F638(id, buffer).
- Each write reads everything, erases the 64 KB block and writes it back. No second copy: a power cut at that moment loses the settings.

### Update over Bluetooth
1. The new image is staged from `0x200000`, blocks erased first [0x8AF4D0], received in 64-byte pieces, progress kept in record 0 so that it can resume.
2. Check: a plain sum of all bytes, no signature [0x8AF624, 0x8CC888].
3. Applied **at the next switch-off** [0x8AF39C, 0x82BE98]: the settings block is copied to `0x3F0000`, the files are written, then the boot part, then the settings are put back. Then restart if plugged, power off if not.

The boot part is rewritten too (**L**, "UnpacketSpiBootFile" 0x82C450): a power cut there leaves a box that no longer starts by itself.
`0x200000` to `0x3FFFFF` is therefore not free space as long as the original firmware can receive an update.

### Update over USB
- The application writes nothing itself. It closes its tasks and jumps to the ROM USB boot [0x82C310, 0x889264, 0x80180C]; the computer does the rest.
- Reached at switch-on, or by a **long press on power while running** [0x82CEF0], with GPIO 16, 15 or 0 low or GPIO 2 high, and state flag 1 set (L: USB connected).

## Still unknown

| Question | How to settle it |
|---|---|
| Which of GPIO 12 and 13 is the UART receive pin | watch both while the controller answers an HCI reset |
| Does Bluetooth survive GPIO 41 low, and deep sleep with GPIO 7 high | try on the box |
| Power off or deep sleep while plugged in | try on the box, power key at hand |
| Time and bytes lost on a deep sleep wake-up | measure |
| Current in each mode | USB power meter |
| Watchdog unit | start it, do not feed it, time the restart |
| Charger control, status bits 0, 1, 2, 5, 6 of `0x400098` | read them while plugging, charging and full |
