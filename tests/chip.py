"""The Anyka AK1052C of the box, in an ARM emulator: enough of it to run our programs.

Needs unicorn. The registers behave as `docs/` says they do, which comes from reading
the original firmware: this proves that a program follows the documentation, not that
the documentation is right. Time comes from counting instructions, so speeds are
estimates.
"""
import struct
from collections import deque

from unicorn import (UC_ARCH_ARM, UC_ERR_INSN_INVALID, UC_HOOK_INTR, UC_HOOK_MEM_INVALID, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE, UC_MODE_ARM, Uc, UcError)
from unicorn.arm_const import *

# Instructions in a microsecond. The box spent 93 % of its time on music in AAC at 60 MHz
# (2026-12-25), which makes 38; at full speed, 120 MHz, this counts on less than twice that.
PER_US, PER_US_FAST, PROCESSOR, FULL_SPEED = 38, 60, 0x400004, 1 << 15
SLICE = 1200
RETURN = 0x100
STACK = 0x826C00  # about where the boot ROM's stack is when it calls a program
DIRT = bytes(range(1, 256)) * 612
WAIT = 0xEE070F90

GATES, CLOCKS, DIVIDER, SUPPLY = 0x40000C, 0x400008, 0x400010, 0x40008C
TIMER, STOPWATCH, STOPWATCH_NOW, EVENTS = 0x400018, 0x40001C, 0x400104, 0x40004C
NORMAL, FAST, PENDING = 0x400034, 0x400038, 0x4000CC
CONVERTER, HEADPHONE, RECORDER, MICROPHONE = 0x400064, 0x40005C, 0x400068, 0x40006C
MUX_A, MUX_B, IN_A, OUT_A, IN_B, OUT_B = 0x400074, 0x400108, 0x40007C, 0x400080, 0x400084, 0x400088
PINS_PLUG, PINS_20, PINS_LOW, PULLS_B = 0x400098, 0x40009C, 0x4000BC, 0x4000A0
ADC_START, ADC_RESULT, ADC_INPUT = 0x400064, 0x400070, 0x400094
CLOCK_BUS, CLOCK_VALUE = 0x400020, 0x400024
BUFFERS, SOUND_LEVELS, SOUND_USERS, UART_USERS, IN_USE, UART_LEVELS = (0x410000 + o for o in (0, 0x10, 0x20, 0x28, 0x2C, 0x30))
RECORDER_USERS = SOUND_USERS
UART, UART_STATUS, UART_COUNTS, UART_SETUP = 0x436000, 0x436004, 0x436008, 0x43600C
SOUND, SOUND_FORMAT = 0x480000, 0x480004
FLASH, FLASH_STATUS, FLASH_COUNT, FLASH_SEND, FLASH_RECEIVE = 0x4A0000, 0x4A0004, 0x4A000C, 0x4A0018, 0x4A001C

# What USB boot leaves: the clocks of the ROM, the pull-ups, nothing of the sound.
START = {
    0x400004: 0x0802000F, GATES: 0xFE63, CLOCKS: 0x07000000, DIVIDER: 0x200, 0x400058: 0x04000000,
    HEADPHONE: 0xE0070C19, RECORDER: 0x03C00017, MICROPHONE: 0, MUX_A: 0xFFFFFFFF, MUX_B: 0xFFFFFFFF,
    IN_A: 0xFFFFFFFF, IN_B: 0xFFFFFFFF, OUT_A: 0, OUT_B: 0, SUPPLY: 0, ADC_INPUT: 1, BUFFERS: 0x02700020,
    SOUND_USERS: 0x380, UART: 0x00200208, NORMAL: 0, FAST: 0,
}
PLAIN = {PULLS_B, TIMER, STOPWATCH, EVENTS, CONVERTER, ADC_RESULT, UART_USERS, IN_USE, UART_STATUS, UART_SETUP, SOUND, SOUND_FORMAT,
         FLASH, FLASH_COUNT, 0x4A0010, 0x4A0014, FLASH_SEND, CLOCK_BUS}
READ_ONLY = {PENDING, STOPWATCH_NOW, PINS_PLUG, PINS_20, PINS_LOW, SOUND_LEVELS, UART_LEVELS, UART_COUNTS, FLASH_STATUS, FLASH_RECEIVE, CLOCK_VALUE}

# Where the program may write in the flash, and only when the box started it by itself.
SETTINGS, ORIGIN, FROM_FLASH = range(0x1FE000, 0x200000), 0x803EC0, b"FLSH"

# Bits that keep the microphone off, from the original firmware: (must stay 0, must stay 1).
# Written here a second time on purpose: the program is not to be its own judge.
NO_MICROPHONE = {MICROPHONE: (0x1000, 0), RECORDER: (0x40000100, 0x14), HEADPHONE: (0x8000, 0)}
# And those that keep the recorder off, when nothing is in the 3.5 mm input.
NO_RECORDER = {MICROPHONE: (0x1000, 0), RECORDER: (0x7C000140, 0x03C00017), HEADPHONE: (0xC000, 0),
               CLOCKS: (0x1000, 0x02000000), GATES: (0, 0x40), 0x400058: (0, 0x04000000)}

SEND_BUFFER, RECEIVE_BUFFER, SOUND_BUFFER, VOICE_BUFFER = 0x827100, 0x827180, 0x827200, 0x827400
RECORDER_CONTROL, RECORDER_START = 0x490000, 0x400028
CLOCK, DATA = [6, 49, 38], [50, 48, 1]
PRESSED_HIGH = {20: True, 2: True, 0: False, 15: False, 16: False}


class Leds:
    """One SM1640."""

    def __init__(self):
        self.clock = self.data = 1
        self.bits, self.message, self.memory, self.control = [], [], [0] * 16, 0x80

    def change(self, clock, data):
        """Returns the message that ends with this change, if one does."""
        ended = None
        if clock and self.clock and data != self.data:
            if data:
                ended = self.message
            self.message, self.bits = [], []
        elif clock and not self.clock:
            self.bits.append(data)
            if len(self.bits) == 8:
                self.message.append(sum(b << n for n, b in enumerate(self.bits)))
                self.bits = []
        self.clock, self.data = clock, data
        return ended


class Chip:
    def __init__(self, program, address, entry, flash=None, microphone_on=False, empty_word=False,
                 converter_mhz=240, flash_is_silent=False):
        self.now, self.errors, self.regs, self.finished = 0.0, [], dict(START), False
        self.regs.update({a: 0 for a in PLAIN})
        if microphone_on:  # what a program that recorded would leave
            self.regs[MICROPHONE], self.regs[RECORDER], self.regs[HEADPHONE] = 0x1000, 0x40000100, 0x8000
        self.battery_mv, self.thermistor_mv, self.is_plugged, self.held = 4100, 1650, True, set()
        self.deadline = None
        self.tick_period = None
        self.stopwatch, self.polls = 0.0, 0
        self.leds, self.scenes, self.last_lit = [Leds() for _ in CLOCK], [], None
        self.flash, self.flash_command = bytearray(flash or b""), []
        self.flash_is_open, self.flash_busy, self.flash_changes = False, 0.0, []
        self.clock, self.clock_set = [0] * 8, (0.0, [0, 0, 0])
        self.ended = None  # "off" or "restart", for a program that does not go back to the boot ROM
        self.flash_listens = False  # the box lost the first command after its start
        self.flash_is_silent = flash_is_silent
        self.converter_mhz = converter_mhz  # 240 is what the box showed, 120 what the original's formula gives
        # The radio port. `radio` takes what is sent; `to_box` waits to be received.
        self.radio = lambda data, speed: None
        self.sending_until, self.sent, self.to_box = 0.0, b"", deque()
        self.words, self.rest, self.part, self.next_byte, self.quiet_at, self.unread = 0, 0, b"", 0.0, None, set()
        self.since_event = 0
        self.empty_word = empty_word
        # The converter: samples that reached the speaker, and when.
        self.level, self.next_block, self.play_place, self.heard, self.dry = 0, None, 0, [], 0
        self.idle, self.deepest = 0.0, STACK
        # The recorder: `says(time)` is what is said there. Only a test of phone calls lets the
        # microphone run, and only a cable the rest of it. `plays(time)` is left and right of the cable.
        self.has_cable, self.plays = False, lambda us: (0, 0)
        self.may_record, self.says, self.next_piece, self.voice_level = False, lambda us: 0, None, 0
        self.voice_place = self.voice_read = self.voice_lost = 0
        self.cable_until = 0
        mu = self.mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        mu.ctl_set_cpu_model(UC_CPU_ARM_926)
        mu.mem_map(0, 0x8000)
        mu.mem_map(0x800000, 0x28000)
        mu.mem_map(0x400000, 0x100000)
        mu.mem_write(0, struct.pack("<I", 0xEAFFFFFE))  # a restart stays here
        for vector in range(4, 0x20, 4):  # as in the ROM
            mu.mem_write(vector, struct.pack("<I", 0xE59FF070))
            mu.mem_write(vector + 0x78, struct.pack("<I", 0x800000 + vector))
        mu.mem_write(0x800020, DIRT)  # memory is never clean
        mu.mem_write(address, program)
        mu.hook_add(UC_HOOK_MEM_READ, self.on_read, begin=0x400000, end=0x4FFFFF)
        mu.hook_add(UC_HOOK_MEM_WRITE, self.on_write, begin=0x400000, end=0x4FFFFF)
        mu.hook_add(UC_HOOK_MEM_READ, self.on_buffer_read, begin=RECEIVE_BUFFER, end=RECEIVE_BUFFER + 127)
        mu.hook_add(UC_HOOK_MEM_READ, self.on_voice_read, begin=VOICE_BUFFER, end=VOICE_BUFFER + 511)
        mu.hook_add(UC_HOOK_MEM_WRITE, self.on_sound_write, begin=SOUND_BUFFER, end=SOUND_BUFFER + 511)
        mu.hook_add(UC_HOOK_MEM_INVALID, self.on_invalid)
        mu.hook_add(UC_HOOK_INTR, self.on_exception)
        self.exception = None
        mu.reg_write(UC_ARM_REG_CPSR, 0xD3)
        mu.reg_write(UC_ARM_REG_SP, STACK)
        mu.reg_write(UC_ARM_REG_LR, RETURN)
        self.pc = entry

    def wrong(self, what):
        what = f"{what} (pc {self.mu.reg_read(UC_ARM_REG_PC):#x})"
        if len(self.errors) < 50:
            self.errors.append(f"{self.now / 1000:.1f} ms: {what}")

    # Registers.

    def pin(self, number):
        output, direction = (OUT_A, IN_A) if number < 32 else (OUT_B, IN_B)
        bit = 1 << number % 32
        return bool(self.regs[output] & bit) if not self.regs[direction] & bit else None

    def on_read(self, uc, access, address, size, value, _):
        self.now += 0.05
        regs = self.regs
        self.polls = self.polls + 1 if address == TIMER else 0
        if address == TIMER:
            # A program that does nothing but look at the timer: no need to look with it.
            if self.polls > 8 and self.deadline: self.now = max(self.now, self.deadline)
            v = regs[TIMER] & ~(1 << 29) | (self.deadline is not None and self.now >= self.deadline) << 29
        elif address == PENDING: v = (self.tick_waits() << 10) | (self.uart_waits() << 2)
        elif address == EVENTS: v = regs[EVENTS] & 0xFFFF | self.tick_waits() << 17 | 1 << 22
        elif address == STOPWATCH_NOW: v = (0x3FFFFFF - int((self.now - self.stopwatch) * 26)) & 0x3FFFFFF
        elif address == PINS_PLUG:
            if ~regs[IN_B] & 1 << 10 or regs[PULLS_B] & 1 << 10: self.wrong("the detection of the cable is not ready")
            v = self.is_plugged << 23 | self.has_cable << 20
        elif address in (PINS_20, PINS_LOW):
            pins = [20] if address == PINS_20 else [2, 0, 15, 16]
            if address == PINS_LOW and ~regs[IN_A] & 0x18005: self.wrong("a button that is not an input")
            v = sum(1 << b for b in pins if (b in self.held) == PRESSED_HIGH[b])
        elif address == SOUND_LEVELS: self.play(); self.record(); v = self.level << 4 | self.voice_level << 8
        elif address == UART_LEVELS: v = 0
        elif address == UART_STATUS: v = self.regs[address] & ~(1 << 19) | (self.now >= self.sending_until) << 19
        elif address == UART_COUNTS: self.arrive(); v = self.words << 13 | self.rest << 23
        elif address == FLASH_STATUS: v = 0x100
        elif address == FLASH_RECEIVE:
            if not self.flash_listens: v = 0
            elif self.flash_command[:1] == [0x9F]: v = 0x1640C8
            elif self.flash_command[:1] == [5]: v = (self.now < self.flash_busy) | self.flash_is_open << 1
            else:
                start = int.from_bytes(bytes(self.flash_command[1:4]), "big")
                if self.flash_command[:1] != [3]: self.wrong(f"flash command {self.flash_command}")
                v = int.from_bytes(self.flash[start:start + 4].ljust(4, b"\xff"), "little")
                self.flash_command[1:4] = (start + 4).to_bytes(3, "big")
        elif address == CLOCK_VALUE: v = self.clock[self.regs[CLOCK_BUS] >> 14 & 7]
        elif address == DIVIDER: v = regs[DIVIDER] & ~0x100
        elif self.recorder_is_allowed() and address in (RECORDER_CONTROL, RECORDER_START): v = regs.get(address, 3)
        elif address in regs: v = regs[address]
        else: self.wrong(f"read of {address:#x}"); v = 0
        uc.mem_write(address, struct.pack("<I", v & 0xFFFFFFFF))

    def on_write(self, uc, access, address, size, value, _):
        self.now += 0.05
        self.polls = 0
        value &= 0xFFFFFFFF
        old = self.regs.get(address, 0)
        if self.recorder_is_allowed() and address in (RECORDER_CONTROL, RECORDER_START): pass
        elif address & ~0xFFFF == 0x490000 or address == 0x400028: self.wrong("the recorder was touched")
        elif address in READ_ONLY or address not in self.regs: self.wrong(f"write to {address:#x}")
        locked = {} if self.may_record else NO_MICROPHONE if self.recorder_is_allowed() else NO_RECORDER
        if address in locked:
            zero, one = locked[address]
            if value & zero or ~value & old & one: self.wrong(f"microphone bits: {address:#x} = {value:#x}")
        self.regs[address] = value
        if address == TIMER:
            if value >> 28 & 1:
                if self.deadline is not None and self.tick_period: self.deadline += self.tick_period
                self.regs[TIMER] &= ~(1 << 28)
            if value >> 26 & 3 and (not old >> 26 & 3 or not self.tick_period):
                self.tick_period = (value & 0x3FFFFFF) / 26
                self.deadline = self.now + self.tick_period
            elif not value >> 26 & 3: self.deadline = self.tick_period = None
        elif address == STOPWATCH: self.stopwatch = self.now
        elif address in (OUT_A, OUT_B): self.pins_changed(address, old ^ value)
        elif address == ADC_START and value & 1 << 10: self.regs[address] &= ~(1 << 10); self.convert()
        elif address == UART_STATUS:
            self.regs[address] = old & ~(value & 0x4000000E) & ~0x10000 | value & 0xFFFFFFF0 & ~0x40010000 | old & 0x4000000E & ~value
            if value & 0x10000: self.send(value >> 4 & 0xFFF)
        elif address == FLASH and not value & 0x20:
            if self.flash_command: self.flash_listens = not self.flash_is_silent
            self.change_flash(bytes(self.flash_command))
            self.flash_command = []
        elif address == CLOCK_BUS and value & 0x2280000 == 0x2280000 and not value & 0x20000: self.write_clock(value >> 14 & 7, value & 0x3FFF)
        elif address == FLASH_SEND:
            self.flash_command.append(value & 0xFF)
            if self.flash_command[0] not in (2, 3, 5, 6, 0x20, 0x9F): self.wrong(f"flash command {self.flash_command[0]:#x}")
        elif address == SOUND and value & ~old & 2: self.play_place = 0

    def write_clock(self, register, value):
        self.clock[register] = value
        if register != 7: return
        if value & 0x80:
            self.ended, self.finished = "off", True
            self.mu.emu_stop()
        if value & 8: self.clock_set, self.clock[7] = (self.now, self.clock[:3]), value & ~8
        if value & 0x10:  # the time goes on, within the day
            since, (low, middle, high) = self.clock_set
            seconds = ((middle & 31) * 60 + (low >> 6)) * 60 + (low & 63) + int((self.now - since) / 1e6)
            self.clock[:3] = [seconds // 60 % 60 << 6 | seconds % 60, middle & ~31 | seconds // 3600 % 24, high]

    def change_flash(self, command):
        if not command or self.flash_is_silent or command[0] in (3, 5, 0x9F): return
        if self.now < self.flash_busy: return self.wrong(f"flash command {command[0]:#x} while it works")
        if command[0] == 6: self.flash_is_open = True; return
        place, data = int.from_bytes(command[1:4], "big"), command[4:]
        if not self.flash_is_open: return self.wrong("a write that was not allowed first")
        if place not in SETTINGS: return self.wrong(f"the flash was written at {place:#x}")
        if self.mu.mem_read(ORIGIN, 4) != FROM_FLASH: return self.wrong("the flash was written by a program run from RAM")
        if command[0] == 0x20:
            place &= ~0xFFF
            self.flash[place:place + 0x1000] = b"\xff" * 0x1000
            self.flash_busy = self.now + 60_000
        else:
            if place & 0xFF or len(data) != 256: return self.wrong(f"{len(data)} bytes written at {place:#x}")
            self.flash[place:place + 256] = bytes(a & b for a, b in zip(self.flash[place:place + 256], data))
            self.flash_busy = self.now + 1_000
        self.flash_is_open = False
        self.flash_changes.append((self.now, command[0], place))

    def on_exception(self, uc, number, _):
        self.exception = number
        uc.emu_stop()

    def raise_exception(self):
        """What the processor does by itself after a bad instruction or address."""
        number, self.exception = self.exception, None
        if number not in (1, 3, 4): return self.wrong(f"exception {number}")
        cpsr = self.mu.reg_read(UC_ARM_REG_CPSR)
        mode, vector, after = {1: (0x1B, 0x04, 2 if cpsr & 0x20 else 4), 3: (0x17, 0x0C, 4), 4: (0x17, 0x10, 8)}[number]
        self.mu.reg_write(UC_ARM_REG_CPSR, cpsr & ~0x3F | 0x80 | mode)
        self.mu.reg_write(UC_ARM_REG_SPSR, cpsr)
        self.mu.reg_write(UC_ARM_REG_LR, (self.pc & ~1) + after)
        self.pc = vector

    def on_invalid(self, uc, access, address, size, value, _):
        self.wrong(f"access to {address:#x}")
        return False

    # Time and interrupts.

    def tick_waits(self):
        return bool(self.regs[EVENTS] & 2 and self.deadline is not None and self.now >= self.deadline)

    def uart_waits(self):
        return bool(self.regs[UART_STATUS] & 0x4000000E)

    def interrupt(self):
        cpsr = self.mu.reg_read(UC_ARM_REG_CPSR)
        lines = self.tick_waits() << 10 | self.uart_waits() << 2
        if lines & self.regs[FAST] and not cpsr & 0x40: mode, vector, masks = 0x11, 0x1C, 0xC0
        elif lines & self.regs[NORMAL] and not cpsr & 0x80: mode, vector, masks = 0x12, 0x18, 0x80
        else: return
        self.mu.reg_write(UC_ARM_REG_CPSR, cpsr & ~0x3F | masks | mode)
        self.mu.reg_write(UC_ARM_REG_SPSR, cpsr)
        self.mu.reg_write(UC_ARM_REG_LR, (self.pc & ~1) + 4)
        self.pc = vector

    def run(self, us):
        """Runs for some microseconds, or until the program returns."""
        end = self.now + us
        while self.now < end and not self.finished:
            self.arrive()
            self.play()
            self.interrupt()
            begin = self.now
            try:
                self.mu.emu_start(self.pc, RETURN, count=SLICE)
            except UcError as e:
                self.exception = None
                if e.errno == UC_ERR_INSN_INVALID:
                    self.exception, self.pc = 1, self.mu.reg_read(UC_ARM_REG_PC)
                    self.raise_exception()
                    continue
                self.wrong(f"stopped: {e}")
                self.finished = True
                return
            cpsr = self.mu.reg_read(UC_ARM_REG_CPSR)
            if cpsr & 0x1F == 0x13: self.deepest = min(self.deepest, self.mu.reg_read(UC_ARM_REG_SP))
            thumb = cpsr >> 5 & 1
            pc = self.mu.reg_read(UC_ARM_REG_PC)
            self.pc = pc | thumb
            if self.finished: return
            if pc == RETURN: self.finished = True; return
            if pc == 0: self.ended, self.finished = "restart", True; return
            if self.exception is not None: self.raise_exception(); continue
            if not thumb and struct.unpack("<I", self.mu.mem_read(pc - 4, 4))[0] & 0xFFFF0FFF == WAIT & 0xFFFF0FFF:
                # Asleep: straight to the next event.
                self.now += 2
                if not (self.tick_waits() and self.regs[NORMAL] or self.uart_waits()):
                    wake = min([t for t in (self.deadline, self.next_arrival()) if t is not None], default=self.now + 100)
                    if wake > self.now: self.idle += wake - self.now; self.now = wake
            else:
                self.now = max(self.now, begin + SLICE / (PER_US_FAST if self.regs[PROCESSOR] & FULL_SPEED else PER_US))

    # The screen.

    def pins_changed(self, address, changed):
        for i, chip in enumerate(self.leds):
            message = chip.change(*(bool(self.regs[OUT_A if p < 32 else OUT_B] >> p % 32 & 1) for p in (CLOCK[i], DATA[i])))
            if not message: continue
            if message[0] == 0xC0:
                if len(message) != 16: self.wrong(f"frame of {len(message)} bytes")
                chip.memory[:len(message) - 1] = message[1:]
                if i == 1:
                    picture = self.picture()
                    if not self.scenes or self.scenes[-1][1] != picture: self.scenes.append((self.now, picture))
            elif message[0] != 0x40: chip.control = message[0]
            if len(message) not in (1, 16): self.wrong(f"message of {len(message)} bytes")

    def picture(self):
        rows = []
        for y in range(10):
            leds = [10 * y + 9 - x for x in range(10)]
            rows.append("".join(".RGYBMCW"[sum((self.leds[i // 40].memory[i % 40 // 8 * 3 + k] >> i % 8 & 1) << k for k in range(3))] for i in leds))
        return "\n".join(rows)

    def is_lit(self):
        return all(chip.control & 0x88 == 0x88 for chip in self.leds)

    # Battery and temperature.

    def convert(self):
        values = {0x142: self.battery_mv * 1024 // 4500 << 10, 0x20: self.thermistor_mv * 1024 // 3300}
        if not self.regs[CLOCKS] & 8 or self.regs[ADC_INPUT] & 0x163 not in values: self.wrong(f"conversion of {self.regs[ADC_INPUT]:#x}")
        self.regs[ADC_RESULT] = 1 << 30 | values.get(self.regs[ADC_INPUT] & 0x163, 0)

    # The radio port.

    def baud(self):
        return 60e6 / ((self.regs[UART] & 0xFFFF) + 1)

    def uart_works(self):
        return self.regs[MUX_A] >> 21 & 7 == 5 and self.regs[UART] & 1 << 21 and not self.regs[GATES] & 8

    def send(self, length):
        if self.now < self.sending_until: self.wrong("sending while the port is busy")
        if not 0 < length <= 128: self.wrong(f"sending {length} bytes")
        data = bytes(self.mu.mem_read(SEND_BUFFER, length))
        self.sending_until = self.now + length * 10e6 / self.baud()
        if self.uart_works() and self.pin(7): self.radio(data, self.baud())

    def receive(self, data):
        """From the radio to the box."""
        if not self.uart_works() or not self.pin(7): return
        if not self.to_box: self.next_byte = max(self.now, self.next_byte) + 10e6 / self.baud()
        self.to_box.extend(data)

    def next_arrival(self):
        # Eight words, or the end of the message.
        if self.to_box: return self.next_byte + min(31, len(self.to_box) - 1) * 10e6 / self.baud()
        return self.quiet_at

    def store(self, word):
        self.mu.mem_write(RECEIVE_BUFFER + 4 * self.words, word)
        if self.words in self.unread: self.wrong("received bytes were overwritten")
        self.unread.add(self.words)
        self.words = (self.words + 1) % 32

    def arrive(self):
        byte_time = 10e6 / self.baud()
        while self.to_box and self.next_byte <= self.now:
            if self.quiet_at is not None and self.quiet_at < self.next_byte: self.go_quiet()
            self.part += bytes([self.to_box.popleft()])
            self.quiet_at = self.next_byte + 4 * byte_time
            self.next_byte += byte_time
            if len(self.part) == 4:
                self.store(self.part)
                self.part = b""
                self.since_event += 1
                if self.since_event == 8: self.regs[UART_STATUS] |= 1 << 30; self.since_event = 0
        if self.quiet_at is not None and self.quiet_at <= self.now and (not self.to_box or self.next_byte > self.quiet_at): self.go_quiet()

    def go_quiet(self):
        self.quiet_at = None
        self.since_event = 0
        if self.part or self.empty_word:
            if self.regs[UART_STATUS] & 4: self.wrong("a second message ended before the first was read")
            self.rest = len(self.part)
            if self.part: self.store(self.part.ljust(4, b"\xee"))
            else: self.store(b"\xee" * 4); self.unread.discard((self.words - 1) % 32)
            self.part = b""
            self.regs[UART_STATUS] |= 4

    def on_buffer_read(self, uc, access, address, size, value, _):
        if size != 4: self.wrong("the receive buffer is read by words")
        self.unread.discard((address - RECEIVE_BUFFER) // 4)

    # The recorder.

    def recorder_is_allowed(self):
        # A cable that has just been taken out takes a moment to be believed.
        if self.has_cable: self.cable_until = self.now + 500_000
        return self.may_record or self.now < self.cable_until

    def is_recording_cable(self):
        regs = self.regs
        return (regs[RECORDER] & 0x20000040 == 0x20000040 and regs[RECORDER] & 0x03C00003 == 0 and regs[RECORDER] & 0x0C000000 == 0x0C000000
                and regs[CLOCKS] & 0x02801000 == 0x00801000 and not regs[GATES] & 0x40 and regs[CONVERTER] & 0x1000
                and regs.get(RECORDER_CONTROL, 0) & 0x4003 == 0x4003 and regs.get(RECORDER_START, 0) & 3 == 0
                and regs[RECORDER_USERS] & 0x1F == 0x18 and regs[IN_USE] & 4 and not regs[0x400058] & 0x04000000)

    def is_recording(self):
        """Everything the original sets before the samples come."""
        regs = self.regs
        return (regs[RECORDER] & 0x40000140 == 0x40000140 and regs[RECORDER] & 0x03C00014 == 0x02800000
                and regs[MICROPHONE] & 0x1000 and not regs[CONVERTER] & 0x1000 and regs[CLOCKS] & 0x02801000 == 0x00801000 and not regs[GATES] & 0x40
                and regs.get(RECORDER_CONTROL, 0) & 0xC003 == 0x8003 and regs.get(RECORDER_START, 0) & 3 == 2
                and regs[RECORDER_USERS] & 0x1F == 0x18 and regs[IN_USE] & 4 and not regs[0x400058] & 0x04000000)

    def is_microphone_off(self):
        return not self.is_recording() and all(
            not self.regs[address] & zero and self.regs[address] & one == START.get(address, 0) & one
            for address, (zero, one) in NO_RECORDER.items() if address != 0x400058)

    def record(self):
        is_cable = self.is_recording_cable()
        if not is_cable and not self.is_recording(): self.next_piece, self.voice_level = None, 0; return
        # A piece is 16 words: 32 samples of the microphone, 16 of both sides of the cable.
        count, ticks = (16, 256) if is_cable else (32, 512)
        sample = ticks * ((self.regs[CLOCKS] >> 4 & 0xFF) + 1) / self.converter_mhz
        if self.next_piece is None: self.next_piece, self.voice_place, self.voice_read = self.now + count * sample, 0, 0
        while self.next_piece <= self.now:
            moments = [self.next_piece + (i - count) * sample for i in range(count)]
            said = [int(side) for t in moments for side in self.plays(t)] if is_cable else [int(self.says(t)) for t in moments]
            if self.voice_level == 8: self.voice_lost += 1
            else:
                self.mu.mem_write(VOICE_BUFFER + 64 * self.voice_place, struct.pack("<32h", *said))
                self.voice_place, self.voice_level = (self.voice_place + 1) % 8, self.voice_level + 1
            self.next_piece += count * sample

    def on_voice_read(self, uc, access, address, size, value, _):
        if size != 4 or (address - VOICE_BUFFER) // 4 != self.voice_read: self.wrong("the microphone is read in order, by words")
        if not self.voice_level: self.wrong("read more than was said")
        self.voice_read = (self.voice_read + 1) % 128
        if self.voice_read % 16 == 0: self.voice_level -= 1

    # The sound.

    def rate(self):
        over = (256, 272, 264, 248, 240, 136, 128, 120)[self.regs[CONVERTER] >> 14 & 7]
        return self.converter_mhz * 1e6 / over / ((self.regs[CLOCKS] >> 13 & 0xFF) + 1)

    def on_sound_write(self, uc, access, address, size, value, _):
        if address & 0x3F == 0x3C:
            self.play()
            self.level += 1
            if self.level > 8: self.wrong("the sound buffer overflowed")
            if self.next_block is None: self.next_block = self.now + 16e6 / self.rate()

    def play(self):
        while self.next_block is not None and self.next_block <= self.now:
            block = 16e6 / self.rate()
            if self.level == 0:
                self.dry += 1
                self.next_block = None
                return
            frames = struct.unpack("<32h", self.mu.mem_read(SOUND_BUFFER + 64 * self.play_place, 64))
            if frames[::2] != frames[1::2]: self.wrong("the two sides differ")
            self.play_place = (self.play_place + 1) % 8
            self.level -= 1
            self.heard.append((self.next_block, self.rate(), self.regs[HEADPHONE] >> 13 & 1, self.pin(34), frames[::2]))
            self.next_block += block


def draw(picture):
    return "\n".join("    " + row for row in picture.split("\n"))
