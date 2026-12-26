"""Run the real speaker program in the emulated box, with a simulated radio and phone.

Needs unicorn and bumble. Usage: [CALLS=1] speaker.py [part of a test name]
CALLS=1 tests the firmware that takes phone calls.
"""
import asyncio, cmath, dataclasses, logging, math, os, random, re, struct, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent.parent / "tools"))
from bumble import a2dp, avdtp, avrcp, core, hci, hfp, l2cap, rfcomm
from bumble.device import Device
from bumble.host import Host
from bumble.link import LocalLink
from bumble.pairing import PairingConfig, PairingDelegate
from bumble.transport.common import AsyncPipeSink
from unicorn.arm_const import UC_ARM_REG_CPSR

import image, speaker_log
from bluetooth import BOX, PHONE, Radio, Trust
from chip import FROM_FLASH, IN_A, NO_MICROPHONE, ORIGIN, PROCESSOR, STACK, START, Chip

ROOT = Path(__file__).parent.parent
# With phone calls, or the one that has no microphone.
HAS_CALLS = os.environ.get("CALLS") == "1"
PROGRAM = ROOT / "firmware/target" / image.name(HAS_CALLS)
ENTRY = 0x804040
PLAY, LIGHT = 16, 2
LIMIT = 100  # seconds; a test takes about ten on a computer at rest
SPARE = 0x803F80  # RAM that a program run from RAM does not use
PATCH, PATCH_LENGTH, CONFIG, ADDRESS = 0xC6490, 19060, 0xC6450, 0x1C05F4


def make_flash():
    """The backup of the box when it is there, else something shaped like it."""
    for dump in sorted((ROOT / "dumps").glob("flash-*-a.bin")): return dump.read_bytes()
    flash = bytearray(b"\xff" * 0x400000)
    flash[PATCH:PATCH + PATCH_LENGTH] = random.Random(1).randbytes(PATCH_LENGTH)
    flash[CONFIG:CONFIG + 64] = bytes([0x55, 0xAB, 0x23, 0x87, 0x3A, 0]) + bytes(58)
    flash[ADDRESS:ADDRESS + 6] = bytes.fromhex("112233445566")
    return bytes(flash)


class Realtek:
    """The part of the controller that Bumble does not have: speed and patch."""

    def __init__(self, chip, forward):
        self.chip, self.forward, self.buffer = chip, forward, b""
        self.speed, self.pieces, self.is_patched, self.noise = 115200, [], False, 0
        self.reset_until, self.voice = None, []
        chip.radio = self.receive

    def receive(self, data, baud):
        if abs(baud / self.speed - 1) > 0.03:
            self.noise += len(data)
            return
        self.buffer += data
        while len(self.buffer) >= 4:
            kind = self.buffer[0]
            if kind not in (1, 2, 3): self.chip.wrong(f"the radio received {self.buffer[:8].hex()}"); self.buffer = b""; return
            length = 4 + self.buffer[3] if kind in (1, 3) else 5 + int.from_bytes(self.buffer[3:5], "little") if len(self.buffer) >= 5 else 5
            if len(self.buffer) < length: return
            packet, self.buffer = self.buffer[:length], self.buffer[length:]
            self.packet(packet)

    def answer(self, opcode, rest):
        self.chip.receive(bytes([4, 0x0E, 3 + len(rest), 1]) + opcode + rest)

    def packet(self, packet):
        opcode = packet[1:3]
        if packet[0] == 3: self.voice.append((self.chip.now, packet))
        elif self.is_patched: self.forward(packet)
        elif opcode == b"\x03\x0c": self.reset_until = self.chip.now + 65_000  # about what the box showed
        elif opcode == b"\x01\x10": self.answer(opcode, bytes([0, 6, 0x11, 0x22, 6, 0x5D, 0, 0x61, 0x87]))
        elif opcode == b"\x17\xfc":
            self.answer(opcode, b"\0")
            assert packet[4:] == bytes([4, 0x60, 0, 0]), packet
            self.speed = 921600
        elif opcode == b"\x20\xfc":
            index = packet[4]
            if index & 0x7F != len(self.pieces): self.chip.wrong(f"piece {index} of the patch out of order")
            self.pieces.append(packet[5:])
            self.answer(opcode, bytes([0, index]))
            if index & 0x80: self.check()
        else: self.chip.wrong(f"command {opcode.hex()} before the patch")

    def tick(self):
        if not self.chip.pin(7):  # held in reset
            self.pieces, self.is_patched, self.reset_until, self.buffer = [], False, None, b""
            if self.speed == 921600: self.speed = 115200
        if self.reset_until and self.chip.now >= self.reset_until:
            self.reset_until = None
            self.answer(b"\x03\x0c", b"\0")

    def check(self):
        sent, flash = b"".join(self.pieces), self.chip.flash
        config = flash[CONFIG:CONFIG + 58] + flash[ADDRESS:ADDRESS + 6][::-1]
        if sent != flash[PATCH:PATCH + PATCH_LENGTH] + config: self.chip.wrong("the patch arrived damaged")
        self.is_patched = True


def make_chip(saved=b"", installed=False, flash=None, **options):
    flash = bytearray(flash or make_flash())
    ours = image.ours(HAS_CALLS)
    for address, block in ours.items() if installed else (): flash[address:address + len(block)] = block
    chip = Chip(PROGRAM.read_bytes(), ENTRY, ENTRY, flash, **options)
    chip.mu.mem_write(speaker_log.SAVED, saved.ljust(0x100, b"\0"))
    if installed:  # as the loader leaves the box, on battery
        chip.regs[IN_A] = 0
        chip.mu.mem_write(ORIGIN, FROM_FLASH + ours[image.START][image.LOAD:image.LOAD + 316])
    return chip


def read_log(chip):
    log = speaker_log.place(chip.mu.mem_read(speaker_log.LOG_PLACE, 4))
    if not log or chip.mu.mem_read(log, 4) != b"LOG2": return []  # not started yet
    return speaker_log.read_log(bytes(chip.mu.mem_read(log, speaker_log.LOG_SIZE)))


class World:
    """The box, a phone that trusts it, and the air between them."""

    def __init__(self, **options):
        self.chip = make_chip(**options)
        self.realtek = Realtek(self.chip, lambda packet: self.radio.on_packet(packet))
        self.link = LocalLink()
        self.radio = Radio("box", link=self.link, public_address=BOX)
        self.radio.host = self
        self.phone_radio = Radio("phone", link=self.link, public_address=PHONE)
        self.phone = Device(address=hci.Address(PHONE), host=Host(self.phone_radio, AsyncPipeSink(self.phone_radio)))
        self.phone.classic_enabled, self.phone.le_enabled = True, False
        self.phone.pairing_config_factory = lambda _: PairingConfig(delegate=Trust(PairingDelegate.DISPLAY_OUTPUT_AND_YES_NO_INPUT))
        self.running = asyncio.create_task(self.run())

    def on_packet(self, packet):
        """What the simulated radio says to the box."""
        self.chip.receive(bytes(packet))

    async def run(self):
        while not self.chip.finished and len(self.chip.errors) < 10:
            self.chip.run(1_000)
            self.realtek.tick()
            await asyncio.sleep(0)

    async def wait(self, ms):
        """In the time of the box."""
        end = self.chip.now + ms * 1000
        while self.chip.now < end:
            if self.running.done(): await self.running; raise AssertionError("the program stopped")
            await asyncio.sleep(0)

    def log(self):
        return read_log(self.chip)

    async def sees(self, name, value=None, ms=5_000, times=1):
        for _ in range(ms // 20):
            if sum(n == name and value in (None, v) for _, n, v in self.log()) >= times: return
            await self.wait(20)
        raise AssertionError(f"never saw {name} {value}:\n{speaker_log.show(self.log())}")

    async def press(self, gpio, ms=80):
        self.chip.held.add(gpio)
        await self.wait(ms)
        self.chip.held.discard(gpio)
        await self.wait(80)

    async def end(self):
        """Both volume buttons for a while. Returns the last value of each note."""
        self.chip.held |= {0, 15}
        await asyncio.wait([self.running])
        log = self.log()
        assert self.chip.finished and log[-1][1] == "Ended", speaker_log.show(log)
        assert self.chip.regs[PROCESSOR] == START[PROCESSOR], "the boot ROM needs its own clock"
        return {name: value for _, name, value in log}

    async def start(self):
        await self.phone.power_on()
        await self.phone.set_connectable(True)
        await self.sees("HostReady")

    async def connect(self):
        connection = await self.phone.connect(hci.Address(BOX), transport=core.PhysicalTransport.BR_EDR)
        await connection.authenticate()
        await connection.encrypt()
        await self.sees("Secured")
        return connection

    async def play(self, connection, frames, rate=44100, lost=()):
        """Streams SBC frames, or AAC ones, at the pace of the box's clock."""
        is_aac = isinstance(frames[0], AacPacket)
        protocol = await avdtp.Protocol.connect(connection, (1, 3))
        await protocol.discover_remote_endpoints()
        sbc = a2dp.SbcMediaCodecInformation
        frequency = {44100: sbc.SamplingFrequency.SF_44100, 48000: sbc.SamplingFrequency.SF_48000}[rate]
        information = sbc(
            sampling_frequency=frequency, channel_mode=sbc.ChannelMode.JOINT_STEREO, block_length=sbc.BlockLength.BL_16,
            subbands=sbc.Subbands.S_8, allocation_method=sbc.AllocationMethod.LOUDNESS,
            minimum_bitpool_value=2, maximum_bitpool_value=53)
        kind, group_size, samples = a2dp.CodecType.SBC, 5, 640
        if is_aac:
            aac = a2dp.AacMediaCodecInformation
            information = aac(
                object_type=aac.ObjectType.MPEG_2_AAC_LC, channels=aac.Channels.STEREO, vbr=1, bitrate=256_000,
                sampling_frequency={44100: aac.SamplingFrequency.SF_44100, 48000: aac.SamplingFrequency.SF_48000}[rate])
            kind, group_size, samples = a2dp.CodecType.MPEG_2_4_AAC, 1, 1024
        sink = protocol.find_remote_sink_by_codec(avdtp.AVDTP_AUDIO_MEDIA_TYPE, kind)
        chosen = avdtp.MediaCodecCapabilities(
            media_type=avdtp.AVDTP_AUDIO_MEDIA_TYPE, media_codec_type=kind, media_codec_information=information)
        world, sent = self, 0

        class Pump:
            """Bumble's own pump follows the clock of the computer."""
            task = None

            async def start(self, channel):
                self.task = asyncio.create_task(self.send(channel))

            async def stop(self):
                self.task.cancel()

            async def send(self, channel):
                nonlocal sent
                begin, first = world.chip.now, sent
                while sent * group_size < len(frames):
                    group = frames[sent * group_size:(sent + 1) * group_size]
                    payload = b"".join(group) if is_aac else bytes([len(group)]) + b"".join(group)
                    packet = avdtp.MediaPacket(2, 0, 0, 1, sent & 0xFFFF, sent * samples, 0, [], 96, payload)
                    if sent not in lost: channel.write(bytes(packet))
                    sent += 1
                    while world.chip.now < begin + (sent - first) * samples * 1e6 / rate: await asyncio.sleep(0)

        stream = await protocol.create_stream(protocol.add_source(chosen, Pump()), sink)
        await stream.start()
        return stream

    def sound(self, since=0.0):
        """What came out of the speaker: blocks played with the amplifier on."""
        return [sample for t, rate, path, amplifier, block in self.chip.heard if t >= since and amplifier and path for sample in block]


def encode(rate, seconds, *notes):
    """SBC frames of pure notes."""
    source = "+".join(f"0.25*sin(2*PI*{note}*t)" for note in notes)
    stream = subprocess.run(
        ["ffmpeg", "-v", "error", "-f", "lavfi", "-i", f"aevalsrc={source}|{source}:s={rate}:d={seconds}",
         "-c:a", "sbc", "-b:a", "328k", "-f", "sbc", "-"], stdout=subprocess.PIPE, check=True).stdout
    length = next(i for i in range(16, len(stream)) if stream[i:i + 3] == stream[:3])
    return [stream[i:i + length] for i in range(0, len(stream) - length + 1, length)]


class AacPacket(bytes):
    """One frame with its configuration."""


def encode_aac(rate, seconds, note, bitrate="256k"):
    source = f"0.25*sin(2*PI*{note}*t)"
    stream = subprocess.run(
        ["ffmpeg", "-v", "error", "-f", "lavfi", "-i", f"aevalsrc={source}|{source}:s={rate}:d={seconds}",
         "-c:a", "aac", "-b:a", bitrate, "-f", "latm", "-smc-interval", "1", "-"], stdout=subprocess.PIPE, check=True).stdout
    packets = []
    while stream:
        length = int.from_bytes(stream[1:3], "big") & 0x1FFF
        packets.append(AacPacket(stream[3:3 + length]))
        stream = stream[3 + length:]
    return packets


def purity(samples, note, rate):
    """How far everything but this note is below it, in dB."""
    angle = 2 * math.pi * note / rate
    c, s = [math.cos(angle * i) for i in range(len(samples))], [math.sin(angle * i) for i in range(len(samples))]
    cc, ss, cs = sum(x * x for x in c), sum(x * x for x in s), sum(x * y for x, y in zip(c, s))
    yc, ys = sum(x * y for x, y in zip(c, samples)), sum(x * y for x, y in zip(s, samples))
    d = cc * ss - cs * cs
    a, b = (yc * ss - ys * cs) / d, (ys * cc - yc * cs) / d
    signal = sum((a * x + b * y) ** 2 for x, y in zip(c, s))
    noise = sum((v - a * x - b * y) ** 2 for v, x, y in zip(samples, c, s))
    return 10 * math.log10(signal / max(noise, 1e-9))


def best_purity(samples, note, rate):
    """The box follows the clock of the phone: the note is a little off its converter's."""
    best, step = 1.0, 2.5e-4
    while step > 1e-6:
        best = max((best + k * step for k in range(-8, 9)), key=lambda off: purity(samples, note * off, rate))
        step /= 6
    return purity(samples, note * best, rate)


def check_quiet_switching(chip):
    """The amplifier only works on a settled output: nobody hears a click or a ramp."""
    before = None
    for t, rate, path, amplifier, block in chip.heard:
        if amplifier:
            assert path and rate > 40_000, f"the amplifier is on during a ramp at {t / 1e6:.2f} s"
            if before is not None:
                step = max(abs(a - b) for a, b in zip([before, *block], block))
                assert step < 2_500, f"a jump of {step} at {t / 1e6:.2f} s"
            elif abs(block[0]) > 200: raise AssertionError(f"switched on at {block[0]}")
        before = block[-1] if amplifier else None


def load(world, since, idle):
    return 100 - 100 * (world.chip.idle - idle) / (world.chip.now - since)


async def test_music_from_a_new_phone(world, rate=44100, encoder=encode):
    assert not [n for _, n, _ in world.log() if "Fault" in str(n)]
    chime = world.sound()
    assert 1_000 < max(map(abs, chime)) < 3_000, "two soft notes at the start"
    connection = await world.connect()
    await world.sees("Paired")
    stream = await world.play(connection, encoder(rate, 4, 1000), rate)
    await world.sees("StreamStarted")
    await world.wait(1_500)
    begin, idle, dry = world.chip.now, world.chip.idle, world.chip.dry
    await world.wait(1_000)
    heard = world.sound(begin)
    print(f"    {len(heard)} samples, peak {max(map(abs, heard))}, processor {load(world, begin, idle):.0f} %")
    best = best_purity(heard[:4096], 1000, world.chip.rate())
    print(f"    everything but the note is {best:.0f} dB below it")
    assert best > 50, f"{best:.0f} dB"
    assert world.chip.dry == dry, "the converter ran dry"
    await stream.stop()
    await world.sees("StreamStopped")
    await world.wait(700)
    assert not world.chip.pin(34), "the amplifier rests after the music"


async def test_music_at_48_khz(world):
    await test_music_from_a_new_phone(world, 48000)


async def test_music_with_the_slower_clock(world):
    await test_music_from_a_new_phone(world, 48000)


async def test_music_in_aac(world):
    await test_music_from_a_new_phone(world, 44100, encode_aac)


async def test_music_in_aac_at_48_khz(world):
    await test_music_from_a_new_phone(world, 48000, encode_aac)


async def test_lost_packets_do_not_click(world):
    connection = await world.connect()
    await world.play(connection, encode_aac(44100, 8, 440), lost={60, 90, 91})
    await world.wait(3_000)
    last = 0
    for t, _, _, amplifier, block in world.chip.heard:
        if amplifier and t > 2.8e6:
            step = max(abs(a - b) for a, b in zip([last, *block], block))
            assert step < 130, f"a jump of {step} at {t / 1e6:.3f} s"
        last = block[-1]
    values = await world.end()
    assert (values["Missing"], values.get("Damaged", 0), values.get("Gaps", 0)) == (3, 0, 0) and values.get("BlocksMissing", 0) < 5, values


async def test_standby_and_music_wakes_it(world):
    connection = await world.connect()
    stream = await world.play(connection, encode(44100, 9, 1000))
    await world.wait(800)
    await world.press(20, 1_200)
    await world.sees("Power", 0)
    await world.sees("SoundClosed", 1)
    await world.sees("Disconnected")
    assert not world.chip.is_lit() and not world.chip.pin(34), "dark and silent"
    assert world.chip.pin(7) and world.chip.pin(41), "the radio listens"
    begin, idle = world.chip.now, world.chip.idle
    await world.wait(500)
    print(f"    processor in standby {load(world, begin, idle):.1f} %")
    connection = await world.connect()
    assert not world.chip.is_lit(), "a phone that comes back does not light the room"
    await world.play(connection, encode(44100, 3, 1000))
    await world.sees("Power", 1)
    await world.wait(900)
    assert world.chip.is_lit() and world.sound(world.chip.now - 100_000), "music wakes the box"


async def home(world, connection):
    """What the home uses: sends a command, returns the answer."""
    channel = await connection.create_l2cap_channel(l2cap.ClassicChannelSpec(psm=0x1001, mtu=1000))
    answers = asyncio.Queue()
    channel.sink = answers.put_nowait

    async def ask(*command):
        channel.write(bytes(command))
        for _ in range(100):
            if not answers.empty(): return answers.get_nowait()
            await world.wait(10)
        raise AssertionError(f"no answer to {command}")
    return ask


async def test_the_home_switches_it_off_and_on(world):
    ask = await home(world, await world.connect())
    assert await ask(0xE0, 0) == bytes([4, 0xE0, 0x55])
    await world.sees("SoundClosed", 1)
    state = await ask(0xE1)
    assert state[:5] == bytes([4, 0xE1, 0x55, 1, 0]), state
    assert not world.chip.is_lit()
    assert await ask(0xE0, 1) == bytes([4, 0xE0, 0x55])
    # The third sound, and one of its filters.
    assert await ask(0xE6, 2) == bytes([4, 0xE6, 0x55])
    assert await ask(0xE7, 3, *struct.pack("<5i", 1 << 28, 0, 0, 0, 0)) == bytes([4, 0xE7, 0x55])
    assert await ask(0xE7, 5, *bytes(20)) == bytes([4, 0xE7, 0xAA]), "there is no such place"
    await world.sees("SoundOpened", times=2)
    state = await ask(0xE1)
    assert state[4] == 1 and state[10] == 25, f"on, 25 degrees: {list(state)}"
    assert await ask(0x32, 27 * 3) == bytes([4, 0x32, 0x55]) and await ask(0x47, 6) == bytes([4, 0x47, 0x55])
    assert await ask(0xE8) == bytes([4, 0xE8, 0x55, 1, 1, 0, HAS_CALLS]), "its version"
    assert (await ask(0xE1))[13:] == bytes([3, 6, 2]), "brightness, lamp and sound"
    assert world.chip.is_lit()


class Player(avrcp.Protocol):
    """The application of the phone that plays: what Bumble does not answer."""
    title, artist, length, position, status = "Été 91", "愛 Noir", 200_000, 61_000, avrcp.PlayStatus.PLAYING

    def __init__(self):
        delegate = avrcp.Delegate([avrcp.EventId.PLAYBACK_STATUS_CHANGED, avrcp.EventId.TRACK_CHANGED])
        delegate.playback_status = self.status
        super().__init__(delegate)

    def _on_command_pdu(self, pdu_id, pdu):
        if pdu_id != avrcp.PduId.GET_ELEMENT_ATTRIBUTES: return super()._on_command_pdu(pdu_id, pdu)
        assert pdu == bytes(8) + bytes([2, 0, 0, 0, 1, 0, 0, 0, 2]), pdu.hex()
        utf8 = avrcp.CharacterSetId.UTF_8
        names = [avrcp.MediaAttribute(avrcp.MediaAttributeId.TITLE, utf8, self.title), avrcp.MediaAttribute(avrcp.MediaAttributeId.ARTIST_NAME, utf8, self.artist)]
        self.stable(self.receive_command_state.transaction_label, avrcp.GetElementAttributesResponse(names))
        self.receive_command_state = None

    def _on_get_play_status_command(self, label, command):
        self.stable(label, avrcp.GetPlayStatusResponse(self.length, self.position, self.status))

    def stable(self, label, response):
        self.send_avrcp_response(label, avrcp.avc.ResponseFrame.ResponseCode.IMPLEMENTED_OR_STABLE, response)


async def test_the_song_and_its_time(world):
    connection = await world.connect()
    ask = await home(world, connection)
    player = Player()
    await player.connect(connection)
    await ask(0x45, 11)
    await world.play(connection, encode_aac(44100, 12, 1000))
    seen = []
    for _ in range(110):
        await world.wait(100)
        seen.append(world.chip.picture())
    moving = [picture for picture in seen if "W" in picture]
    if not HAS_CALLS:  # white, the title; cyan, the artist
        assert len(set(moving)) > 15, "the title goes by"
        assert any("C" in picture for picture in seen), "and the artist"
    # Asked again and again, the phone always says 1:01: the time of the box starts from there.
    rows = seen[-1].split("\n")
    assert [row[6:9] for row in rows[:5]] == [".Y.", "YY.", ".Y.", ".Y.", "YYY"], seen[-1]
    assert sum(row[4:6].count("G") for row in rows) == 6, seen[-1]
    assert "BlocksMissing" not in await world.end()


async def test_every_filter_at_48_khz(world):
    """The most work there is."""
    connection = await world.connect()
    ask = await home(world, connection)
    await ask(0xE6, 2)
    for place in range(4): await ask(0xE7, place, *struct.pack("<5i", 1 << 29, 0, 0, 0, 0))
    await world.play(connection, encode_aac(48000, 4, 1000), 48000)
    await world.wait(1_500)
    begin, idle = world.chip.now, world.chip.idle
    await world.wait(2_000)
    print(f"    processor {load(world, begin, idle):.0f} %")
    assert load(world, begin, idle) < 90 and "BlocksMissing" not in await world.end()


async def test_the_original_application(world):
    connection = await world.connect()
    port = await (await rfcomm.Client(connection).start()).open_dlc(1)
    received = bytearray()
    port.sink = received.extend

    def frame(*body):
        length = len(body) + 2
        content = bytes([length & 0xFF, length >> 8, *body])
        content += (sum(content) & 0xFFFF).to_bytes(2, "little")
        for special in (3, 1, 2): content = content.replace(bytes([special]), bytes([3, special + 3]))
        return b"\x01" + content + b"\x02"
    # A red dot in the corner, as the original application sends pictures.
    port.write(frame(0x44, 0, 0x0A, 0x0A, 4, 1, *[0] * 49))
    port.write(frame(0x08, 16))
    await world.wait(2_500)
    assert received.count(1) == received.count(2) == 2, received.hex()
    assert world.chip.scenes[-1][1].startswith("R.........\n.........."), "\n" + world.chip.scenes[-1][1]


async def test_it_ends_and_knows_its_phone_next_time(world):
    await (await world.connect()).disconnect()
    values, chip = await world.end(), world.chip
    assert values["AnswersWithMainPower"] == values["AnswersWithoutMainPower"] == 1, values
    assert not chip.is_lit() and not chip.pin(41) and not chip.pin(34) and not chip.pin(7), "everything is off"
    for address in (0x410000, 0x410020, 0x436000, 0x400034, 0x400038): assert chip.regs[address] == START.get(address, 0), hex(address)
    again = World(saved=bytes(chip.mu.mem_read(speaker_log.SAVED, speaker_log.SAVED_SIZE)))
    try:
        again.phone.keystore = world.phone.keystore
        await again.start()
        await again.sees("Connected")
    finally: again.running.cancel()
    assert not again.chip.errors, again.chip.errors


async def test_without_an_answer_from_the_radio(world):
    world.realtek.speed = 9600  # as good as dead
    await world.sees("RadioFault", 0, 9_000, times=2)
    picture = world.chip.scenes[-1][1]
    assert "R" in picture, picture
    await world.wait(3_000)
    await world.press(2)
    await world.press(20)
    assert world.chip.is_lit() and world.sound(), "the rest works"


async def test_without_an_answer_from_the_flash(world):
    await world.sees("RadioFault", 1, 9_000, times=2)
    assert "R" in world.chip.scenes[-1][1], "a red digit"
    await world.wait(3_000)
    values = await world.end()
    assert values["FlashTries"] == 6 and values.get("BlocksMissing", 0) < 5, values


async def crash(world, instructions, cause):
    """The program meets these instructions in the middle of its work."""
    chip = world.chip
    await world.wait(300)
    while chip.pc & 1 or chip.mu.reg_read(UC_ARM_REG_CPSR) & 0x1F != 0x13: await world.wait(1)
    chip.pc = place = SPARE
    chip.mu.mem_write(place, struct.pack(f"<{len(instructions)}I", *instructions))
    chip.mu.ctl_remove_cache(place, place + 4 * len(instructions))
    # Only the interrupts keep it going from there, which is quick to emulate.
    await asyncio.wait([world.running])
    values = {name: value for _, name, value in world.log()}
    assert chip.finished and "Ended" in values, (chip.finished, chip.errors, values)
    assert values["Crash"] == cause and 0 <= values["CrashPlace"] - place <= 12, (values, hex(place))
    assert values.get("CrashTrail"), values
    assert not chip.is_lit() and not chip.pin(41) and not chip.pin(34) and not chip.pin(7), "everything is off"
    assert any("R" in picture for _, picture in chip.scenes[-2:]), "a red digit"


async def test_a_bad_instruction_gives_the_box_back(world):
    await crash(world, [0xE7F000F0], 1)


async def test_a_bad_address_gives_the_box_back(world):
    await crash(world, [0xE3A00603, 0xE5900000], 3)  # mov r0, #0x300000; ldr r0, [r0]


async def test_a_program_that_hangs_gives_the_box_back(world):
    await crash(world, [0xEE070F90, 0xEAFFFFFD], 4)  # sleep; back to sleep


def kept(flash):
    """The settings pages that are whole, by number: {number: place}."""
    pages = {}
    for place in range(image.SETTINGS, image.END, 256):
        page = flash[place:place + 256]
        if page[:4] == b"AUR2": pages[int.from_bytes(page[4:8], "little")] = place
    return pages


async def test_installed_it_remembers_its_phone_and_its_settings(world):
    connection = await world.connect()
    await world.sees("Kept", 1)
    ask = await home(world, connection)
    await ask(0x08, 6)  # the volume, out of 16
    await ask(0x45, 3)
    await ask(0xE6, 1)
    await world.sees("Kept", 2, 9_000)
    volume = (await ask(0xE1))[5]
    world.running.cancel()  # the plug is pulled
    # The block is full, and the other one holds old pages.
    flash, page = world.chip.flash, None
    assert kept(flash) == {1: image.SETTINGS, 2: image.SETTINGS + 256}, kept(flash)
    page = bytes(flash[image.SETTINGS + 256:image.SETTINGS + 512])
    flash[image.SETTINGS:image.SETTINGS + 0x1000] = b"\0" * 15 * 256 + page
    flash[image.SETTINGS + 0x1000:image.END] = b"\0" * 0x1000
    again = World(installed=True, flash=flash)
    try:
        again.phone.keystore = world.phone.keystore
        await again.start()
        await again.sees("Connected")
        await again.press(15)
        await again.sees("Kept", 3, 9_000)
        found = kept(again.chip.flash)
        assert found == {2: image.SETTINGS + 15 * 256, 3: image.SETTINGS + 0x1000}, found
        page = again.chip.flash[found[3]:found[3] + 256]
        assert list(page[8:12]) == [volume + 8, 1, 3, 7], list(page[8:13])
        assert [c for _, c, _ in again.chip.flash_changes] == [0x20, 2]
    finally: again.running.cancel()
    assert not again.chip.errors, again.chip.errors


async def test_installed_a_long_hold_of_power_starts_it_once(world):
    await world.start()
    await world.wait(2_000)
    world.chip.held.discard(20)
    await world.wait(500)
    assert world.chip.is_lit(), "still on"
    await world.press(20, 1_300)
    await world.wait(500)
    assert not world.chip.is_lit(), "standby"


async def test_installed_switched_off_it_leaves_its_alarm_to_the_clock(world):
    ask = await home(world, await world.connect())
    await ask(0x18, 26, 20, 11, 31, 0, 0, 30, 5)  # the last day of the year, just after midnight
    await ask(0x43, 0, 0, 0, 0xFF)  # so the next midnight, and a minute before
    world.chip.is_plugged, world.chip.battery_mv = False, 3400
    await asyncio.wait([world.running])
    low, middle, high = [value & 0x1FFF for value in world.chip.clock[3:6]]
    assert world.chip.ended == "off" and all(value & 0x2000 for value in world.chip.clock[3:6])
    assert (middle & 31, low >> 6, middle >> 5 & 31, high) == (23, 59, 31, 26 << 4 | 12), world.chip.clock


async def test_the_alarm_rings_in_standby(world):
    ask = await home(world, await world.connect())
    await ask(0x18, 26, 20, 11, 26, 6, 59, 57, 7)
    await ask(0x43, 7, 0, 0, 0xFF)
    await ask(0xE0, 0)
    await world.sees("SoundClosed", 1)
    await world.wait(3_500)
    begin = world.chip.now
    assert world.chip.is_lit(), "the sun rises"
    await world.wait(1_500)
    heard = max(map(abs, world.sound(begin)))
    assert 1_000 < heard < 3_000, heard
    await world.press(20)
    await world.wait(900)
    assert world.chip.is_lit() and not world.chip.pin(34), "silent again"


async def test_the_cable(world):
    connection = await world.connect()
    chip, tone = world.chip, lambda hertz, us: 4000 * math.sin(2 * math.pi * hertz * us / 1e6)
    chip.plays = lambda us: (tone(1000, us), tone(1000, us))
    await world.wait(500)
    chip.has_cable = True
    await world.sees("Input", 1)
    await world.wait(1_200)
    begin, idle, dry = chip.now, chip.idle, chip.dry
    await world.wait(500)
    heard = world.sound(begin)
    pure = best_purity(heard[:4096], 1000, chip.rate())
    print(f"    the cable: peak {max(map(abs, heard))}, everything else {pure:.0f} dB below, processor {load(world, begin, idle):.0f} %")
    assert pure > 50 and chip.dry == dry and chip.voice_lost == 0, (pure, chip.voice_lost)

    # Music from the phone at another rate, and the cable again after it.
    stream = await world.play(connection, encode(48000, 4, 1000), 48000)
    await world.sees("Input", 0)
    assert chip.is_microphone_off(), "the recorder rests"
    await world.wait(1_000)
    assert chip.rate() > 47_000 and max(map(abs, world.sound(chip.now - 100_000))) > 500
    await stream.stop()
    await world.sees("Input", 1, times=2)
    await world.wait(800)
    assert chip.rate() < 45_000 and max(map(abs, world.sound(chip.now - 100_000))) > 400

    # The play button, then the end of the cable.
    await world.press(PLAY)
    await world.sees("Input", 0, times=2)
    await world.press(PLAY)
    await world.sees("Input", 1, times=3)
    chip.has_cable = False
    await world.sees("Input", 0, times=3)
    await world.wait(700)
    assert chip.is_microphone_off() and not chip.pin(34)


async def ring(world, connection):
    """The phone finds the hands-free port, and says that someone calls."""
    port, _, features = await hfp.find_hf_sdp_record(connection)
    assert features == hfp.HfSdpFeature.REMOTE_VOLUME_CONTROL, features
    states = [hfp.AgIndicatorState.service(), hfp.AgIndicatorState.call(), hfp.AgIndicatorState.callsetup()]
    protocol = hfp.AgProtocol(await (await rfcomm.Client(connection).start()).open_dlc(port), hfp.AgConfiguration(
        supported_ag_features=[], supported_ag_indicators=states, supported_hf_indicators=[],
        supported_ag_call_hold_operations=[], supported_audio_codecs=[hfp.AudioCodec.CVSD]))
    protocol.asked = []
    protocol.on(protocol.EVENT_ANSWER, lambda: protocol.asked.append("answer"))
    protocol.on(protocol.EVENT_HANG_UP, lambda: protocol.asked.append("hang up"))
    for _ in range(100):
        if protocol.indicator_report_enabled: break
        await world.wait(20)
    protocol.update_ag_indicator(hfp.AgIndicator.CALL_SETUP, 1)
    await world.sees("Call", 1)
    return protocol


def end_call(protocol):
    protocol.update_ag_indicator(hfp.AgIndicator.CALL, 0)
    protocol.update_ag_indicator(hfp.AgIndicator.CALL_SETUP, 0)


async def open_voice(world, connection):
    world.chip.may_record = True
    ask_for_voice(world, connection)
    await world.sees("Voice", 1)
    return next(iter(world.radio.sco_links.values())).handle


def ask_for_voice(world, connection):
    world.phone_radio.on_hci_enhanced_setup_synchronous_connection_command(
        hci.HCI_Enhanced_Setup_Synchronous_Connection_Command(**{
            name: getattr(connection, "handle", 0) if name == "connection_handle" else 0
            for name in VOICE_TERMS} | {"transmit_coding_format": hci.CodingFormat(hci.CodecID.CVSD),
            "receive_coding_format": hci.CodingFormat(hci.CodecID.CVSD),
            "input_coding_format": hci.CodingFormat(hci.CodecID.LINEAR_PCM),
            "output_coding_format": hci.CodingFormat(hci.CodecID.LINEAR_PCM)}))


VOICE_TERMS = [field.name for field in dataclasses.fields(hci.HCI_Enhanced_Setup_Synchronous_Connection_Command)
               if field.init and field.name != "parameters"]


async def talk(world, handle, ms, says):
    """The other side of the call: 60 bytes each 3.75 ms."""
    begin = world.chip.now
    for n in range(int(ms / 3.75)):
        samples = [int(says((30 * n + i) / 8000)) for i in range(30)]
        world.chip.receive(struct.pack("<BHB30h", 3, handle, 60, *samples))
        while world.chip.now < begin + (n + 1) * 3750: await world.wait(1)


def loudness(samples, hertz, rate):
    """The amplitude of one tone."""
    turn = [cmath.exp(-2j * math.pi * hertz * i / rate) for i in range(len(samples))]
    return 2 * abs(sum(a * b for a, b in zip(samples, turn))) / len(samples)


def microphone(world, since):
    packets = [packet for t, packet in world.realtek.voice if t >= since]
    assert all(len(packet) == 64 and packet[3] == 60 for packet in packets)
    return [sample for packet in packets for sample in struct.unpack("<30h", packet[4:])]


async def test_no_microphone_whatever_the_phone_asks(world):
    """The version without phone calls: no such service, no voice link, no code for one."""
    connection = await world.connect()
    found = await hfp.find_hf_sdp_record(connection)
    assert found is None, found
    ask_for_voice(world, connection)
    await world.wait(500)
    assert world.radio.refused_voice and all(link.handle == 0 for link in world.radio.sco_links.values())
    assert world.chip.is_microphone_off(), "microphone"
    program = PROGRAM.read_bytes()
    assert b"AT+" not in program, "nothing that could answer"


async def test_a_call_both_ways(world):
    connection = await world.connect()
    protocol = await ring(world, connection)
    await world.wait(700)
    assert max(map(abs, world.sound())) > 500, "it rings by itself"
    assert world.chip.is_microphone_off(), "ringing needs no microphone"
    await world.press(PLAY)
    assert protocol.asked == ["answer"], protocol.asked
    world.chip.says = lambda us: 6000 * math.sin(2 * math.pi * 1000 * us / 1e6)
    handle = await open_voice(world, connection)
    protocol.update_ag_indicator(hfp.AgIndicator.CALL, 1)
    protocol.update_ag_indicator(hfp.AgIndicator.CALL_SETUP, 0)
    await world.sees("Call", 3)
    terms = world.radio.voice_terms
    assert (terms.transmit_bandwidth, terms.receive_bandwidth, terms.voice_setting) == (8000, 8000, 0x60)

    # We speak, the other side is silent.
    await talk(world, handle, 400, lambda t: 0)
    begin = world.chip.now
    await talk(world, handle, 500, lambda t: 0)
    own = microphone(world, begin)
    assert abs(len(own) - 4000) <= 90, f"as many samples as came: {len(own)}"
    level = loudness(own, 1000, 8000)
    print(f"    our tone {level:.0f} of 6000")
    assert 5000 < level < 6400, level
    noise = math.sqrt(max(0, sum(a * a for a in own) / len(own) * 2 - level * level))
    assert noise < 900, f"noise {noise:.0f} beside the tone"
    assert world.chip.voice_lost == 0

    # The other side speaks: heard, and our microphone lowered.
    await talk(world, handle, 400, lambda t: 8000 * math.sin(2 * math.pi * 500 * t))
    begin, dry = world.chip.now, world.chip.dry
    await talk(world, handle, 500, lambda t: 8000 * math.sin(2 * math.pi * 500 * t))
    rate = [r for t, r, *_ in world.chip.heard if t >= begin][0]
    heard = world.sound(begin)
    pure = best_purity(heard[8000:12096], 500, rate)
    print(f"    the other side: peak {max(map(abs, heard))}, everything else {pure:.0f} dB below")
    assert pure > 30 and world.chip.dry == dry, (pure, world.chip.dry - dry)
    assert loudness(microphone(world, begin), 1000, 8000) < 1200, "no echo for the other side"

    # The light button closes our ear, not the call.
    await talk(world, handle, 400, lambda t: 0)
    world.chip.held.add(LIGHT)
    await talk(world, handle, 100, lambda t: 0)
    world.chip.held.discard(LIGHT)
    await talk(world, handle, 400, lambda t: 0)
    begin = world.chip.now
    await talk(world, handle, 200, lambda t: 0)
    assert max(map(abs, microphone(world, begin))) == 0, "muted"

    # The phone ends it.
    world.phone_radio.on_hci_disconnect_command(hci.HCI_Disconnect_Command(
        connection_handle=next(iter(world.phone_radio.sco_links.values())).handle, reason=0x13))
    end_call(protocol)
    await world.sees("Voice", 0)
    await world.wait(100)
    assert world.chip.is_microphone_off(), {hex(a): hex(world.chip.regs[a]) for a in NO_MICROPHONE}
    world.chip.may_record = False
    await world.wait(500)


async def test_a_call_refused_in_standby(world):
    ask = await home(world, connection := await world.connect())
    await ask(0xE0, 0)
    await world.sees("SoundClosed", 1)
    protocol = await ring(world, connection)
    await world.wait(300)
    assert world.chip.is_lit(), "it wakes to ring"
    await world.press(PLAY, ms=1_200)
    assert protocol.asked == ["hang up"], protocol.asked
    end_call(protocol)
    await world.sees("Call", 0)
    await world.wait(900)
    assert not world.chip.is_lit() and world.chip.is_microphone_off()


async def test_a_call_after_music(world):
    """The music comes back, as if nothing had happened."""
    connection = await world.connect()
    stream = await world.play(connection, encode(48000, 8, 1000), 48000)
    await world.sees("StreamStarted")
    await world.wait(600)
    protocol = await ring(world, connection)
    await stream.stop()
    handle = await open_voice(world, connection)
    await talk(world, handle, 500, lambda t: 0)
    assert world.chip.rate() < 45_000, "calls have their own rate"
    world.phone_radio.on_hci_disconnect_command(hci.HCI_Disconnect_Command(
        connection_handle=next(iter(world.phone_radio.sco_links.values())).handle, reason=0x13))
    end_call(protocol)
    await world.sees("Voice", 0)
    await world.wait(100)
    world.chip.may_record = False
    await stream.start()
    begin = world.chip.now
    await world.wait(1_500)
    assert max(map(abs, world.sound(begin))) > 1_000


async def test_installed_its_end_is_a_restart(world):
    world.chip.held |= {0, 15}
    await asyncio.wait([world.running])
    assert world.chip.ended == "restart", world.chip.ended


async def test_installed_an_empty_battery_switches_it_off(world):
    world.chip.is_plugged, world.chip.battery_mv = False, 3400
    await asyncio.wait([world.running])
    assert world.chip.ended == "off" and world.chip.now > 8e6, (world.chip.ended, world.chip.now)
    assert not world.chip.is_lit() and not world.chip.pin(41) and not world.chip.pin(34) and not world.chip.pin(7)


async def test_installed_a_crash_starts_it_again(world):
    chip = world.chip
    for start in range(1, 5):
        if start > 1: await world.sees("HostReady", ms=9_000)
        await world.wait(200)
        # As a bad instruction in the code, which the next start replaces.
        while chip.pc & 1 or chip.mu.reg_read(UC_ARM_REG_CPSR) & 0x1F != 0x13: await world.wait(1)
        place = chip.pc
        chip.mu.mem_write(place, struct.pack("<I", 0xE7F000F0))
        chip.mu.ctl_remove_cache(place, place + 4)
        while not chip.finished and any(n == "HostReady" for _, n, _ in world.log()): await asyncio.sleep(0)
        assert chip.finished == (start == 4), start
    assert chip.ended == "restart", "three new starts, no more"


for name in [name for name in globals() if name.startswith("test_installed_")]: globals()[name].options = {"installed": True}
test_installed_a_long_hold_of_power_starts_it_once.before = lambda world: world.chip.held.add(20)
test_without_an_answer_from_the_radio.before = lambda world: setattr(world.realtek, "speed", 9600)
test_without_an_answer_from_the_flash.before = lambda world: None
test_without_an_answer_from_the_flash.options = {"flash_is_silent": True}
test_music_with_the_slower_clock.options = {"converter_mhz": 120}
test_music_at_48_khz.options = {"empty_word": True}
test_standby_and_music_wakes_it.options = {"microphone_on": True}


async def attempt(name, test):
    world, begin = World(**getattr(test, "options", {})), time.time()
    try:
        if hasattr(test, "before"): test.before(world)
        else: await world.start()
        await test(world)
        assert not world.chip.errors, "\n".join(world.chip.errors)
        check_quiet_switching(world.chip)
        # The program paints what lies between its memory and its stack.
        if world.chip.ended: print(f"ok   {name} ({world.chip.ended}, {world.chip.now / 1e6:.1f} s in {time.time() - begin:.1f} s)"); return 0
        memory = bytes(world.chip.mu.mem_read(ENTRY, STACK - ENTRY))
        free = next(re.finditer(rb"(?:\x3C\xA5\xC3\x5A){8,}", memory))
        spare = min(free.end(), world.chip.deepest - ENTRY) - free.start()
        assert spare > 600, f"only {spare} bytes of the stack are left"
        print(f"ok   {name} ({world.chip.now / 1e6:.1f} s in {time.time() - begin:.1f} s, {spare} bytes of stack left)")
        return 0
    except Exception as error:
        print(f"FAIL {name}: {error!r}\n{speaker_log.show(world.log())}\n" + "\n".join(world.chip.errors))
        return 1


def run_alone(name):
    logging.disable(logging.CRITICAL)
    try: code = asyncio.run(asyncio.wait_for(attempt(name, globals()["test_" + name]), LIMIT))
    except TimeoutError: code = print(f"FAIL {name}: not finished after {LIMIT} s") or 1
    sys.stdout.flush()
    os._exit(code)


def run_all(part):
    """Each in its own process: an emulated box fills a core."""
    def run(name):
        done = subprocess.run([sys.executable, __file__, "--alone", name], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        print(done.stdout, end="", flush=True)
        return done.returncode
    names = [name[5:] for name in globals() if name.startswith("test_") and part in name and (HAS_CALLS or "a_call" not in name) and not (HAS_CALLS and "no_microphone" in name)]
    with ThreadPoolExecutor(4) as pool: sys.exit(any(list(pool.map(run, names))))


if __name__ == "__main__":
    if sys.argv[1:2] == ["--alone"]: run_alone(sys.argv[2])
    run_all(sys.argv[1] if len(sys.argv) > 1 else "")
