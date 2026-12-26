# Sound: how the original firmware plays, and what ours copies

Our driver is `firmware/board/src/sound.rs`; the check of section 6 is in `registers.rs`, and a second time in `tests/chip.py`.

Read-only analysis of the application (base 0x829000), of stage 1 (base 0x800000) and of the boot ROM. Nothing was run on the box.

**P** = proven, code address given. **L** = likely, reason given. **U** = unknown. **mine** = my choice, not in the original.

The original functions were also run in an emulator that logs every register write with its address.

The register writes of section 3 give the same 203 steps (writes and waits, same values, same order) as the original's open, start, stop and close. My additions (preparation, fades, buffer choice, stop order) and the sound data are outside that check.

## 1. Answers in short

| Question | Answer | |
|---|---|---|
| DAC | on-chip, digital part 0x480000/0x480004, analogue part 0x40005C, 0x400068, 0x40006C | P 0x8B03FC, 0x8AFF24 |
| Format | one 32-bit word = one stereo frame, two signed 16-bit samples | P 0x8AFC32, tables 0x8DD90C, 0x8DE59C |
| Which half is left | low half = left, by the usual order | L |
| Mono | no mono setting: channel count and bits are ignored; copy the sample to both halves | P 0x8B059C |
| Polling without DMA | **yes**, the original does it itself for its anti-pop ramps | P 0x8AFA80 |
| Refill deadline | 128 frames: 2.9 ms at 44.1 kHz | P 0x804A58 (512 bytes) |
| Amplifier | GPIO 34, output, **high = on, low = off** | P 0x801D10 |
| Hardware volume | 0x40005C bits 24:20, 6 steps; the original always plays at step 5 | P 0x8B01CC |
| Real volume | software, 17 steps, plus a software EQ | P 0x884260, 0x884BBC |
| Microphone | not touched by playback: 0 forbidden bit in the emulated open, start, stop, close | P trace, section 6 |
| 44.1 kHz from USB boot (120 MHz) | 44117.6 Hz, +0.04 % | P trace |
| 48 kHz from USB boot | 48387 Hz, **+0.81 %**; needs 114 MHz (47979.8 Hz) or resampling | P trace, 0x8B04CA |

## 2. Registers

Short names used below: **R5C** 0x40005C, **R64** 0x400064, **R68** 0x400068, **R6C** 0x40006C, **CLK8** 0x400008, **CLK10** 0x400010, **GATE** 0x40000C, **R58** 0x400058.

R58, R68, CLK8 and GATE are shared with other blocks (USB, microphone, other clocks): **always read, modify, write**.

| Register | Bits | Meaning | Proof |
|---|---|---|---|
| GATE | 5 | DAC clock, 1 = stopped | P 0x8048F4 (id 5) |
| GATE | 21 | DAC reset, pulse to 1 | P 0x8048C4 |
| CLK8 | 20:13 | DAC divider - 1 | P 0x8B05D4 |
| CLK8 | 21 | DAC divider on | P 0x8B05F4, off 0x8B04A6 |
| CLK8 | 24 | 0 while the divider changes, then 1 | P 0x8B05BA, 0x8B05FA |
| CLK8 | 26 | 1 when the DAC is off | P 0x8B0416, 0x8B04AA |
| CLK10 | 7:0, 8, 9 | second divider n; bit 8 = load, reads 0 when done; bit 9 = off | P 0x8B063C-0x8B0652, 0x8B04B6 |
| R64 | 13 | DAC on | P 0x8B042E, 0x8B048E |
| R64 | 16:14 | oversampling index | P 0x8B05E0-0x8B05EE |
| R58 | 24, 25 | set 24, clear 25 at DAC start; meaning U | P 0x8B0436-0x8B0440 |
| 0x480000 | 0 / 1 | bit 0 = run; bit 1 = pulsed 0 then 1 before each new stream (FIFO restart, L) | P 0x8B0498, 0x8AFAAC |
| 0x480000, 0x480004 | all | 0x13 and 0x2F at start; other bits U | P 0x8B0442-0x8B044C |
| R5C | 11:10 | DAC analogue power down, 1 = off | P 0x8AFF84, 0x8B002C |
| R5C | 12 | pulsed 1 then 0 after power-up and after a rate change | P 0x8AFF8E, 0x8B0600 |
| R5C | 13 / 14 / 15 | DAC / line-in / **microphone** to headphone | P 0x8B013E-0x8B0154 |
| R5C | 24:20 | headphone gain | P 0x8B01E4-0x8B01F4 |
| R5C | 0, 3, 4, 17:16, 31:25, 18 | bias and output stage | P 0x8AFB44, 0x8B0042 |
| R5C | 1, 2, 9:5 and R68 21:17, R6C 13, 14 | anti-pop ramp switches | P 0x8AFBE0, 0x8AFD3E |

### L2 buffer (the DAC's FIFO) and DMA

| Register | Meaning | Proof |
|---|---|---|
| 0x410000 [31:20] | RAM page of the buffers; 0x027 gives 0x827000, set by the ROM and by stage 1 | P ROM 0x421C-0x4240, 0x8082F0 |
| 0x410000 [10:7], [15:12], 11 | buffer number, mode (0 = flush), strobe | P 0x804AB0 |
| 0x410000 17 | set by the original, **not** by the ROM; meaning U, set it | P 0x8082E6 |
| 0x410000 16 | DMA started / interrupt enable | P 0x804E56, 0x804E68 |
| 0x410020 [9:5] | buffer of the DAC (DMA id 1): 0x10 + 4 x n for a 512-byte buffer n | P 0x80495C |
| 0x41002C bit n | buffer n enabled | P 0x804CD4 |
| 0x410010 [4n+3:4n] | 64-byte blocks waiting in buffer n (n = 0 to 3) | P 0x804AE4 |
| buffer n address | 0x827000 + n x 0x200, n = 0, 1, 2 | P 0x804A3C |

Clock formulas (P 0x8B6944, 0x8B04CA, 0x8B0614):

- asic = (4 x 0x400004[5:0] + 180) MHz / (0x400004[30:27] + 1). USB boot value 0x0802000F gives 120 MHz.
- rate = asic / (osr x div). osr by index 0..7: 256, 272, 264, 248, 240, 136, 128, 120 (table 0x8DF228). div is 1 to 256 with asic/div below 25 MHz.
- n = floor(osr x div / 1500), minus 1 if it is 1 or more.

| Wanted | asic | index (osr) | div | n | R64 [16:14] | CLK8 [20:13] | Real rate | Error |
|---|---|---|---|---|---|---|---|---|
| **44100** | 120 MHz | 1 (272) | 10 | 0 | 0x4000 | 0x12000 | 44117.6 | +0.04 % |
| 48000 | 120 MHz | 3 (248) | 10 | 0 | 0xC000 | 0x12000 | 48387.1 | +0.81 % |
| **16000** (ramps) | 120 MHz | 5 (136) | 55 | 3 | 0x14000 | 0x6C000 | 16042.8 | +0.27 % |
| 22050 | 120 MHz | 1 (272) | 20 | 2 | 0x4000 | 0x26000 | 22058.8 | +0.04 % |
| 32000 | 120 MHz | 3 (248) | 15 | 1 | 0xC000 | 0x1C000 | 32258.1 | +0.81 % |
| 44100 | 114 MHz | 5 (136) | 19 | 0 | 0x14000 | 0x24000 | 44117.6 | +0.04 % |
| 48000 | 114 MHz | 2 (264) | 9 | 0 | 0x8000 | 0x10000 | 47979.8 | -0.04 % |

The 120 MHz lines come from running the original code; the 114 MHz lines from the same formula.

**On the box the converter runs twice as fast as this formula says** (2026-12-25, USB boot, settings of the 120 MHz lines). Three measures agree with a clock of 240 MHz and not with 120:

| | Box | Emulator, 120 MHz | Emulator, 240 MHz |
|---|---|---|---|
| Opening ramps | 0.14 s | 0.18 s | 0.15 s |
| Closing ramps | 0.15 s | 0.18 s | 0.15 s |
| Blocks missing while the radio starts | 237 | 8150 | 261 |

Why is unknown. So `board::sound` measures: at opening, amplifier off, it counts the blocks taken in 20 ms at the lowest rate (20 with 120 MHz, 40 with 240; `SoundOpened` in the log), then takes one of these:

| Wanted | 120 MHz: osr, div | 240 MHz: osr, div | Real rate at 240 |
|---|---|---|---|
| 44100 | 272, 10 | 272, 20 | 44117.6 |
| 48000 | 248, 10 | 128, 39 | 48076.9 |
| 16000 (ramps) | 136, 55 | 272, 55 | 16042.8 |

## 3. Play a quiet 440 Hz tone, then shut down

CPU interrupts off, caches as USB boot leaves them. `|=`, `&= ~` are separate read-modify-write accesses, in this order. **Put a timeout on every wait** (mine).

Never call this with the amplifier already on: the anti-pop ramps move the output over its full range.

### 3.0 Preparation

| # | Action | Source |
|---|---|---|
| 1 | GPIO 41 high (`set_main_power(true)`), wait 200 ms | GPIO: [hardware](hardware.md); 200 ms = my margin |
| 2 | **Amplifier off**: 0x400108 &= ~0x1800; 0x400088 &= ~4 (low); 0x400084 &= ~4 (output) | P 0x801D22; level before direction is mine, it avoids a short high pulse (the original does direction first) |
| 3 | Read 0x400094 bit 17 and 0x40008C bit 29. If 0: 0x400094 \|= 0x20000, 5 ms, 0x40008C \|= 0x20000000, 5 ms | P 0x803778, done by stage 1 at 0x80845C; what it feeds is U |
| 4 | Microphone check of section 6; stop if it fails | mine |
| 5 | R5C &= ~0xE000 (all three paths open) | mine: bits 14, 15 are never cleared by the original playback |

### 3.1 `dac_digital_on` (P 0x8B03FC)

| # | Write |
|---|---|
| 1 | GATE &= ~0x20 |
| 2 | GATE \|= 0x200000, then GATE &= ~0x200000 |
| 3 | v = CLK8; v &= ~0x05000000; v \|= 0x001FE000; CLK8 = v |
| 4 | v \|= 0x01200000; CLK8 = v |
| 5 | R64 \|= 0x2000 |
| 6 | R58 = (R58 \| 0x01000000) & ~0x02000000 |
| 7 | 0x480004 = 0x2F |
| 8 | 0x480000 = 0x13 |

### 3.2 `l2_open`, once

Buffer 1 (0x827200) is advised (mine). Buffer 0, the original's pick, is 0x827000-0x8271FF and overlaps the ROM's serial port buffers 6 and 7 at 0x827100-0x8271FF (P ROM 0xA30-0xA54, 0xAD8).

| # | Write | Proof |
|---|---|---|
| 1 | Check 0x410000 [31:20] = 0x027, then 0x410000 \|= 0x20020 | P 0x8082F0 |
| 2 | 0x410020 = (0x410020 & ~0x3E0) \| 0x280 (0x200 for buffer 0) | P 0x80495C |
| 3 | v = (0x410000 & 0xFFFF087F) \| 0x80 \| 0x800; write v; write v & ~0x800 (no 0x80 for buffer 0) | P 0x804AB0 |
| 4 | 0x41002C \|= 2 (1 for buffer 0) | P 0x804CE0 |

Leave 0x410028 alone: it holds the ROM's serial mapping (P ROM 0x4410-0x4490).

### 3.3 `play_polled(words)` (P 0x8AFA80)

```text
count() = (0x410010 >> 4*n) & 0xF          n = buffer number
restart():                                  before each new stream
    wait count() == 0
    0x480000 &= ~2 ; 0x480000 |= 2
    index = 0
push(16 words):
    wait count() <= 6
    write the 16 words, in order, at buffer + 4*index
    index = (index + 16) % 128
```

- Always push whole blocks of 16 words. The counter works in 64-byte units.
- `hold(value)` = restart, push 8 blocks (128 words) of the value, wait count() == 0. The original's own hold writes only every second word (P 0x8AFB1A-0x8AFB2E, looks like a bug); filling all 128 is mine.
- The DAC keeps its last value when the buffer is empty: L, the ramps rely on it.

### 3.4 `set_rate(index, div, n)` (P 0x8B059C, 0x8B0614)

| # | Write |
|---|---|
| 1 | All of 3.1 again |
| 2 | CLK8 &= ~0x01000000 |
| 3 | CLK10 = (CLK10 & ~0x2FF) \| n \| 0x100, then wait until CLK10 bit 8 = 0 |
| 4 | CLK8 = (CLK8 & ~0x001FE000) \| (div - 1) << 13 |
| 5 | R64 = (R64 & ~0x1C000) \| index << 14 |
| 6 | CLK8 \|= 0x00200000 |
| 7 | CLK8 \|= 0x01000000 |
| 8 | R5C \|= 0x1000, then R5C &= ~0x1000 |

### 3.5 `headphone_on` (P 0x8AFF52-0x8AFF9C, 0x8AFB44, 0x8AFBE0)

| # | Write | Wait after |
|---|---|---|
| 1 | R68 &= ~0x40 | |
| 2 | R5C &= ~0x19 | |
| 3 | R5C &= ~0x00010000 | 1 ms |
| 4 | R5C \|= 0xE0040000; R5C &= ~0x1E000000 | 1 ms |
| 5 | R5C &= ~0x00020000 | 1 ms |
| 6 | R5C \|= 0x10000000 | 1 ms |
| 7 | R5C \|= 0x08000000 | 1 ms |
| 8 | R5C \|= 0x04000000 | 1 ms |
| 9 | R5C \|= 0x02000000 | 1 ms |
| 10 | R5C &= ~0xE0000000 | 1 ms |
| 11 | R5C &= ~0x00040000 | 1 ms |
| 12 | R5C &= ~0xC00; R5C \|= 0x1000; R5C &= ~0x1000 | |
| 13 | R5C &= ~0x3E0; R5C \|= 0xE0040000 | |
| 14 | `set_rate(5, 55, 3)` (16 kHz), then `hold(0x80008000)` | |
| 15 | R6C \|= 0x4000 | |
| 16 | base = R68 & ~0x003E0000; R68 = base \| 30 << 17 | |
| 17 | R5C &= ~4; R5C &= ~2 | 5 ms |
| 18 | table A: for each (value, ms) R68 = base \| value << 17, wait ms | table |
| 19 | restart, play **ramp up**, wait count() == 0 | |
| 20 | R6C \|= 0x2000 | |
| 21 | R68 = (R68 & ~0x003E0000) \| 30 << 17 | |
| 22 | R6C &= ~0x4000 | |
| 23 | `hold(0)` | 5 ms |
| 24 | R5C &= ~0xE0040000 | |
| 25 | 0x480000 &= ~2; 0x480000 \|= 2 | |
| 26 | R5C = (R5C & ~0x01F00000) \| 0x10 << 20 (gain step 5) | |

Table A (P 0x8DF19C): (16,5) (15,30) (16,8) (30,10) (16,1) (30,0) **(255,1)** (16,1) (15,1) (14,1) (7,1) (12,1) (6,1) (3,1) (8,1) (4,1) (2,1) (1,1).
Value 255 is not a value: do R6C &= ~0x2000, wait 1 ms, R6C \|= 0x2000 (P 0x8AFC90-0x8AFCA6).

Ramp up: the original plays 804 frames at 16 kHz from -32696 to -1716, S-shaped (P 0x8DD90C). To compute instead (mine): 768 frames, `x = -32696 + 30988 * (1 - cos(pi*i/767)) / 2`, same value on both sides. That shape stays within 646 of the original's.

### 3.6 Tone

| # | Action | Source |
|---|---|---|
| 1 | `set_rate(1, 10, 0)` (44.1 kHz) | P 0x8A2872 |
| 2 | R5C \|= 0x2000 (DAC to headphone) | P 0x8A28D2 |
| 3 | restart, start pushing silence (0) | mine: data first |
| 4 | **Amplifier on**: 0x400088 \|= 4 | P 0x8A28F8 |
| 5 | Silence for 50 ms, never letting count() reach 0 | mine, amplifier wake time U |
| 6 | 440 Hz sine, peak 328 (-40 dBFS), both halves equal, 20 ms fade in and out, 2 s | mine |
| 7 | Silence for 20 ms | mine |

Phase step per frame: 440 / 44117.647 of a turn. -40 dBFS is about what full-scale music gives between steps 1 and 2 of the original's 16 volume steps.

### 3.7 Shutdown (steps P 0x8AFD3E, 0x8B000E, 0x8B0486)

Amplifier before path is the original's order for close and mute (P 0x8A2A9C-0x8A2AB0, 0x883B48). Its plain stop does path, then amplifier (P 0x8A2996-0x8A29BC). Amplifier first is the safer one.

| # | Write | Wait after |
|---|---|---|
| 1 | **Amplifier off**: 0x400088 &= ~4, still pushing silence | 20 ms, mine |
| 2 | Let the buffer empty, then R5C &= ~0x2000 | |
| 3 | R68 &= ~0x40 | |
| 4 | `set_rate(5, 55, 3)`, `hold(0)` | 5 ms |
| 5 | R6C \|= 0x4000 | 5 ms |
| 6 | restart, play **ramp down**, wait count() == 0 | |
| 7 | b = (R5C & ~0x3E0) \| 2; for v = 1, 3, 5 ... 31: R5C = b \| v << 5 | 1 ms each |
| 8 | R5C \|= 4 | 60 ms |
| 9 | R6C &= ~0x4000 | |
| 10 | R5C \|= 0xC00; R5C \|= 0x1000 (stays set) | |
| 11 | R5C \|= 0x30000; \|= 0xE0040000; \|= 8; \|= 0x10; \|= 1 | |
| 12 | R64 &= ~0x2000 | |
| 13 | 0x480000 &= ~1 | |
| 14 | CLK8 = (CLK8 & ~0x00200000) \| 0x04000000 | |
| 15 | CLK10 \|= 0x200 | |
| 16 | GATE \|= 0x20 | |
| 17 | 0x41002C &= ~2; 0x410020 [9:5] = 0x1C (buffer 3 = none) | |

Ramp down: 768 frames at 16 kHz from 0 to -32768, S-shaped (P 0x8DE59C). To compute (mine): `x = -16384 * (1 - cos(pi*i/767))`, within 383 of the original's.

Waits alone: 85 ms to open, 86 ms to close (trace). With the ramps, about 150 ms each.

Switching the whole box off, in the original: amplifier off, 500 ms, GPIO 41 low, 500 ms (P 0x888AA0).

## 4. DMA, when polling is not enough

| # | Start of one transfer (P 0x804D60, trace) |
|---|---|
| 1 | Wait 0x41000C bit 13 = 0 |
| 2 | 0x410004 = buffer address & 0x3FFFF |
| 3 | 0x410008 = 128 << 20 \| 0x80000 \| (L2 buffer - 0x800000): 0x080A7200 for buffer 1 |
| 4 | 0x41000C = bytes / 4 \| 0x2000 |
| 5 | 0x410000 \|= 0x10000 |

- **Done** = 0x41000C bit 13 reads 0. Then 0x410000 &= ~0x10000 and start the next (P 0x8046D8).
- **Interrupt**: pending bit 0 of 0x4000CC. Enable in 0x400034 bit 0 (IRQ) or 0x400038 bit 0 (FIQ) (P 0x801518-0x8015A4). It is shared by every transfer of this engine.
- Other lines of 0x4000CC: 2 = UART0, 6 and 7 = USB, 10 = timers and GPIO, 16 = UART1 (P same place; USB and UART names L).
- **One engine only**, shared by the DAC and the recorder (P 0x804E16-0x804E44). The sister chip has two.
- No data ready: the original fills the L2 buffer with zeros (P 0x804720).
- Stop: 0x410000 &= ~0x10000, then wait for bit 13 = 0, at most 1 s, repeating the flush of 3.2 step 3 (P 0x8B1FEA, 0x8B6AB6).

## 5. Volume and speaker protection

| Item | Value | |
|---|---|---|
| Gain codes, step 0 to 5 | 0x00, 0x18, 0x14, 0x12, 0x11, 0x10 | P 0x8DD904 |
| Step used for music | 5, always | P 0x82D5A0, 0x868876, 0x8689BA, 0x88645E |
| Step 0 / size of the steps in dB | probably mute / unknown | L / U |
| Mute | amplifier off first, then path off | P 0x883B48 |
| Software volume, 0 to 16, out of 1024 | 0, 6, 15, 34, 60, 91, 125, 170, 250, 284, 340, 390, 450, 535, 680, 825, 950 | P 0x8E3D2C, 0x884260 |
| The same in dB, 1 to 16 | -44.6, -36.7, -29.6, -24.6, -21.0, -18.3, -15.6, -12.2, -11.1, -9.6, -8.4, -7.1, -5.6, -3.6, -1.9, -0.7 | computed |
| EQ for Bluetooth music | 5 to 6 bands that change with the volume, table below, -1 dB before | P 0x884BBC |
| First EQ band | 70 Hz (steps 1-7), 80 Hz (8-14), 90 Hz (15-16) | P 0x884BDE, 0x884CAC, 0x884D38 |
| Its type | high-pass: only types 1 and 2 are accepted with 0 dB, and a low-pass at 70 Hz would remove the music | L 0x8D3004 |
| Automatic level control ("ASLC") | code present in the EQ library; whether it is active for music is U | P 0x8D0C40 |

The bands of the equaliser, by volume step, in Hz and dB (P 0x884BBC). The kinds are numbers in the code: 1 high-pass is L, and so are 3 high shelf, 4 low shelf and 5 bell, which fit their frequencies.

| Steps | High-pass | Low bands | High shelves |
|---|---|---|---|
| 1, 2 | 70 | bell 250 +3.5, shelf 300 +1.0 | 16000 +0.2, 20000 +2.0 |
| 3 to 5 | 70 | bell 250 +3.2, shelf 300 +1.0 | 16000 +0.2, 20000 +2.0 |
| 6, 7 | 70 | shelf 250 +3.0, shelf 300 +3.0 | 16000 +0.2, 20000 +2.0 |
| 8 to 11 | 80 | shelf 250 +2.4, shelf 300 +2.5 | 16000 +0.2, 20000 +2.0 |
| 12 to 14 | 80 | shelf 250 +2.2, shelf 300 +2.1 | none |
| 15, 16 | 90 | bell 100 +1.5, 180 0, 250 +1.2 | 16000 +0.1, 20000 +0.5 |

The high-pass and most bands have a Q of 1.2, the first low band 4.0 below step 15. The original also has "MvBass" and "3DEnhance" effects; whether music uses them is U.

No hardware limiter was found. **The bass cut and the -0.7 dB ceiling are the only protection seen, both in software.** A driver of ours should (mine): cut below 90 Hz, cap the signal, and start near step 5 (-21 dB).

## 6. Microphone: bits that must never be active

The playback of section 3 contains none of these.

| Register | Must stay **0** | Must stay **1** | Role | Proof |
|---|---|---|---|---|
| R6C 0x40006C | 0x00001000 | | microphone on | P 0x8AFE62 |
| R68 0x400068 | 0x00000100 | 0x00000014 | microphone amplifier | P 0x8AFE68, 0x8AFEE4 |
| R68 | 0x40000000 | | microphone to recorder | P 0x8B0172 |
| R68 | 0x20000000, 0x10000000 | 0x00000003 | line-in and DAC to recorder, line-in amplifier | P 0x8B0172, 0x8AFEC4 |
| R68 | 0x0C000000, 0x00000040 | 0x03C00000 | recording converters | P 0x8AF966-0x8AF990, 0x8AFFBC, 0x8B008C |
| R5C 0x40005C | 0x0000C000 | | microphone, line-in to headphone | P 0x8B013E |
| CLK8 0x400008 | 0x00001000 | 0x02000000 | recorder clock | P 0x8AF864, 0x8AF8C6 |
| GATE 0x40000C | | 0x00000040 | recorder clock gate | P 0x8AF858, 0x8AF8DE |
| 0x400028 | | 0x00000003 | recorder divider off | P 0x8AF87A, 0x8AF8BA |
| R58 0x400058 | | 0x04000000 | cleared by the recorder start | P 0x8AF888; idle value U |
| 0x490000 | 0x00000001 | | recorder run | P 0x8AF892, 0x8AF8D6 |

Two rules for an automatic check: (1) no write to 0x490000 or 0x400028 at all; (2) for every other register, `new & must_be_0 == 0`, and no bit of the *must stay 1* column goes from 1 to 0.

### The 3.5 mm input

It goes through the same recorder, so our firmware has two locks (`board/src/registers.rs`):

| Lock | Holds | Opened |
|---|---|---|
| microphone | R6C bit 12, R68 bits 2, 4, 8 and 30, R5C bit 15 | never in `speaker.bin`; during a call in `speaker-calls.bin` |
| recorder | the rest of the table | while the input plays, or during a call |

| Step | Bits |
|---|---|
| Amplifier on | R68 1:0 cleared |
| To the recorder | R68 bit 29, both channels: 27:26 set, 25:22 cleared |
| Gain | R68 16:13, 3 of 15 as the original |
| Stereo | 0x490000 bit 14 |
| Rate | 0x400064 bit 12 for 256 times; 240 MHz / 21 / 256 = 44643 Hz |
| Settling | 300 ms, as the original |

Gain-only bits, no power: R68 [12:10], 9 (microphone), [16:13] (line-in) (P 0x8B0218, 0x8B01FA).

**Shared bits, to know when reading the check:**

| Bits | Playback | Recorder start |
|---|---|---|
| R5C [9:0] (bias) | cleared by steps 2, 13, 17 of 3.5 | cleared too (P 0x8AFFB4) |
| R68 [21:17] | anti-pop values | cleared (P 0x8AFFC2) |
| R68 bit 6 | only ever **cleared** | set (P 0x8AFFC0) |
| CLK8, GATE, R58, R64 | DAC bits only | its own bits of the same registers |

These shared bits power common bias. With the table above respected, the microphone amplifier, its path and the converters stay off.
GATE bit 8 is also cleared by the recorder start, but the ROM already leaves it at 0 (writes 0xFE63 at ROM 0x28): not a microphone sign.

## 7. RAM and DMA limits

| Range | State in USB boot | |
|---|---|---|
| 0x800000-0x803FFF | ROM exception vectors, stage 1 copy: leave | P ROM 0x4-0x1C, [usb-boot](usb-boot.md) |
| 0x80C000-0x80FEFF, 0x80FF00 | our program, its report | `firmware/ram/small.ld` |
| **0x810000-0x81FFFF** | free, best place for audio buffers | L: the ROM never names it, and the backup tool already uses 0x818000-0x81FFFF |
| up to 0x826F00 | ROM stack, going down; our program runs on it | P ROM 0x34 |
| 0x827000-0x8275FF | L2 buffers, never use as plain RAM | P 0x804A3C |
| 0x827600-0x827FFF | U | |
| from 0x828000 | not real RAM for us (the original maps flash pages from 0x829000) | L 0x8080EC |

| DMA rule | |
|---|---|
| Address | 18 bits: 0x800000-0x83FFFF window, so all real RAM | P 0x804E2A |
| Alignment | 4 bytes | P 0x804D9E |
| Length | at most 4096 bytes, counted in words | P 0x804DA2 |
| Multiples of 64 bytes | advised | L, counter unit |
| Must be contiguous | yes | P 0x804DB8-0x804DD0 |
| Cache | the original cleans the data cache first; nothing to do while it is off | P 0x804E0E |

## 8. 114 MHz for a good 48 kHz (not needed for the first tone)

The original switches the PLL to 228 MHz, so asic = 114 MHz (P 0x8B142C, 0x888CC2; steps P 0x8B69FA-0x8B6A22):
v = 0x400004; v [5:0] = 12; v [30:27] = 1; v [20:17] = 0; v |= 0x1000; write; wait until bit 12 = 0.

- [20:17] = 0 also runs the CPU at 228 MHz instead of 120. Keeping it at 1 (114 MHz) was not seen in the original.
- Effect on the ROM's USB is U: restore the first value before returning to the ROM.

## 9. Still unknown

| Unknown | How to find out |
|---|---|
| How it sounds: the converter opened on the real box, nobody has heard it yet | the two notes at the start, then music |
| Register values at the start in USB boot | read them before the first write |
| Whether count() falls at the right speed | 0x410010 after a push: one block per 363 us at 44.1 kHz |
| 0x410000 bit 17, other bits of 0x480000 / 0x480004 | copy the original |
| What 0x40008C bit 29 feeds | compare on the box |
| Amplifier wake time, its gain, its model | listen, or read the chip |
| Gain steps in dB, step 0 | measure at low level |
| Behaviour when the buffer runs dry | L: last value held |
| First power-up click | the sister chip clicks on its first power-up after boot, so keep the amplifier off then |
| Whether both channels reach the single speaker | send the same sample on both |
