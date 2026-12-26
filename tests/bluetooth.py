"""Make a simulated phone (Bumble) use the Bluetooth stack of the box.

Needs bumble. Usage: bluetooth.py [part of a test name]
The simulated radio lacks the encryption of classic links and the answer to a call
nobody takes: they are added here, as is the request for a known key, which every
real radio makes before pairing.
"""
import asyncio, logging, os, subprocess, sys
from pathlib import Path

from bumble import a2dp, avdtp, avrcp, core, hci, l2cap, rfcomm, sdp
from bumble.controller import Controller
from bumble.device import Device
from bumble.host import Host
from bumble.link import LocalLink
from bumble.pairing import PairingConfig, PairingDelegate
from bumble.transport.common import AsyncPipeSink

FIRMWARE = Path(__file__).parent.parent / "firmware"
BOX, PHONE = "F0:F1:F2:F3:F4:F5/P", "A0:A1:A2:A3:A4:A5/P"
HOME = 0x1001


class Radio(Controller):
    def on_hci_create_connection_command(self, command):
        if self.link.find_classic_controller(command.bd_addr):
            return super().on_hci_create_connection_command(command)
        self._send_hci_command_status(hci.HCI_COMMAND_STATUS_PENDING, command.op_code)
        self.send_hci_packet(hci.HCI_Connection_Complete_Event(
            status=hci.HCI_ErrorCode.PAGE_TIMEOUT_ERROR, connection_handle=0,
            bd_addr=command.bd_addr, link_type=1, encryption_enabled=0))

    def on_hci_authentication_requested_command(self, command):
        connection = self.find_classic_connection_by_handle(command.connection_handle)
        self._send_hci_command_status(hci.HCI_COMMAND_STATUS_PENDING, command.op_code)
        connection.ssp_state.is_initiator = True
        self.send_hci_packet(hci.HCI_Link_Key_Request_Event(bd_addr=connection.peer_address))

    def on_hci_set_connection_encryption_command(self, command):
        connection = self.find_classic_connection_by_handle(command.connection_handle)
        self._send_hci_command_status(hci.HCI_COMMAND_STATUS_PENDING, command.op_code)
        peer = self.link.find_classic_controller(connection.peer_address)
        for radio, address in ((self, connection.peer_address), (peer, self.public_address)):
            handle = radio.classic_connections[address].handle
            radio.send_hci_packet(hci.HCI_Encryption_Change_Event(
                status=0, connection_handle=handle, encryption_enabled=1))

    def on_hci_accept_synchronous_connection_request_command(self, command):
        self.voice_terms = command
        self.on_hci_enhanced_accept_synchronous_connection_request_command(command)

    def on_hci_reject_synchronous_connection_request_command(self, command):
        self.refused_voice = True
        self._send_hci_command_status(hci.HCI_ErrorCode.SUCCESS, command.op_code)

    def on_hci_read_encryption_key_size_command(self, command):
        return hci.HCI_Read_Encryption_Key_Size_ReturnParameters(
            status=0, connection_handle=command.connection_handle, key_size=16)


class Box:
    """The Rust program and what it prints."""

    def __init__(self, process):
        self.process, self.lines, self.news = process, [], asyncio.Event()
        self.reading = asyncio.create_task(self.read())

    async def read(self):
        while line := await self.process.stdout.readline():
            self.lines.append(line.decode().strip())
            self.news.set()

    async def sees(self, text, seconds=5):
        async def look():
            while True:
                for i, line in enumerate(self.lines):
                    if text in line:
                        del self.lines[: i + 1]
                        return line
                self.news.clear()
                await self.news.wait()
        try:
            return await asyncio.wait_for(look(), seconds)
        except TimeoutError:
            raise AssertionError(f"never saw {text!r}, only {self.lines}") from None

    def say(self, words):
        self.process.stdin.write(words.encode() + b"\n")


class Trust(PairingDelegate):
    async def confirm(self, auto=False):
        return True

    async def compare_numbers(self, number, digits):
        return True


class World:
    box = pump = None

    async def start(self):
        self.link = LocalLink()
        ready = asyncio.get_running_loop().create_future()
        self.server = await asyncio.start_server(lambda r, w: ready.set_result((r, w)), "127.0.0.1", 0)
        port = self.server.sockets[0].getsockname()[1]
        process = await asyncio.create_subprocess_exec(
            FIRMWARE / "target/debug/examples/speaker", f"127.0.0.1:{port}",
            stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.box = Box(process)
        reader, writer = await ready
        self.radio = Radio("box", link=self.link, public_address=BOX)
        self.radio.host = Wire(writer)
        self.pump = asyncio.create_task(self.feed(reader))
        self.phone_radio = Radio("phone", link=self.link, public_address=PHONE)
        self.phone = Device(address=hci.Address(PHONE), host=Host(self.phone_radio, AsyncPipeSink(self.phone_radio)))
        self.phone.classic_enabled = True
        self.phone.le_enabled = False
        self.phone.pairing_config_factory = lambda _: PairingConfig(delegate=Trust(PairingDelegate.DISPLAY_OUTPUT_AND_YES_NO_INPUT))
        await self.box.sees("Ready")
        await self.phone.power_on()
        await self.phone.set_connectable(True)

    async def feed(self, reader):
        while True:
            kind = await reader.readexactly(1)
            header = await reader.readexactly(3 if kind[0] == 1 else 4)
            length = header[2] if kind[0] == 1 else int.from_bytes(header[2:], "little")
            self.radio.on_packet(kind + header + await reader.readexactly(length))

    async def stop(self):
        if self.box:
            self.box.process.kill()
            await self.box.process.wait()
            self.box.reading.cancel()
        if self.pump:
            self.pump.cancel()
        self.server.close()

    async def pair(self):
        self.box.say("open 1 1")
        await asyncio.sleep(0.1)
        connection = await self.connect()
        await connection.authenticate()
        await connection.encrypt()
        await self.box.sees("paired")
        await self.box.sees("Secured")
        return connection

    async def connect(self):
        return await asyncio.wait_for(self.phone.connect(hci.Address(BOX), transport=core.PhysicalTransport.BR_EDR), 3)


class Wire:
    """Where the simulated radio writes, towards the Rust program."""

    def __init__(self, writer):
        self.writer = writer

    def on_packet(self, packet):
        self.writer.write(bytes(packet))


async def test_services_are_published(world):
    connection = await world.pair()
    client = sdp.Client(connection)
    await client.connect()
    found = await client.search_attributes([core.BT_L2CAP_PROTOCOL_ID], [(0, 0xFFFF)])
    names = [a.value.value for service in found for a in service if a.id == 0x100]
    assert names == [b"Music", b"Volume", b"Buttons", b"Control"], names
    handles = await client.search_services([core.BT_AUDIO_SINK_SERVICE])
    assert handles == [0x10001], handles
    assert not await client.search_services([core.BT_HANDSFREE_SERVICE]), "no microphone profile"
    await client.disconnect()
    assert await avdtp.find_avdtp_service_with_connection(connection) == (1, 3)


async def test_music_plays_pauses_and_stops(world):
    connection = await world.pair()
    protocol = await avdtp.Protocol.connect(connection, (1, 3))
    endpoints = await protocol.discover_remote_endpoints()
    assert len(endpoints) == 2
    sink = protocol.find_remote_sink_by_codec(avdtp.AVDTP_AUDIO_MEDIA_TYPE, a2dp.CodecType.SBC)
    sbc = a2dp.SbcMediaCodecInformation
    chosen = avdtp.MediaCodecCapabilities(
        media_type=avdtp.AVDTP_AUDIO_MEDIA_TYPE, media_codec_type=a2dp.CodecType.SBC,
        media_codec_information=sbc(
            sampling_frequency=sbc.SamplingFrequency.SF_44100, channel_mode=sbc.ChannelMode.JOINT_STEREO,
            block_length=sbc.BlockLength.BL_16, subbands=sbc.Subbands.S_8,
            allocation_method=sbc.AllocationMethod.LOUDNESS, minimum_bitpool_value=2, maximum_bitpool_value=53))

    async def packets():
        i = 0
        while True:
            packet = avdtp.MediaPacket(2, 0, 0, 0, i & 0xFFFF, i * 640, 0, [], 96, bytes([5]) + bytes(595))
            packet.timestamp_seconds = i * 640 / 44100
            yield packet
            i += 1
    pump = avdtp.MediaPacketPump(packets())
    source = protocol.add_source(chosen, pump)
    stream = await protocol.create_stream(source, sink)
    line = await world.box.sees("StreamConfigured")
    assert "codec: Sbc, sample_rate: 44100, channels: 2" in line, line
    await stream.start()
    await world.box.sees("StreamStarted")
    await world.box.sees("media 0 ")
    await world.box.sees("media 200 119796")
    await stream.stop()
    await world.box.sees("StreamSuspended")
    await stream.start()
    await world.box.sees("StreamStarted")
    await stream.close()
    await world.box.sees("StreamClosed")


async def test_a_bad_format_is_refused_and_the_next_one_works(world):
    connection = await world.pair()
    protocol = await avdtp.Protocol.connect(connection, (1, 3))
    codec = lambda bits: avdtp.ServiceCapabilities.create(7, bytes([0, 0]) + bits)
    transport = avdtp.ServiceCapabilities(1)
    for wrong in (bytes([0x31, 0x15, 2, 53]), bytes([0x21, 0x15, 2, 95])):
        try:
            await protocol.set_configuration(2, 1, [transport, codec(wrong)])
        except core.ProtocolError as error:
            assert error.error_code == 0x29, error
        except Exception as error:
            raise AssertionError(f"{wrong.hex()}: {error!r}")
        else:
            raise AssertionError(f"{wrong.hex()} was accepted")
    await protocol.set_configuration(2, 1, [transport, codec(bytes([0x21, 0x15, 2, 53]))])
    await world.box.sees("StreamConfigured")
    await protocol.abort(2)
    await world.box.sees("StreamClosed")


async def test_volume_and_buttons(world):
    connection = await world.pair()
    pressed = asyncio.Queue()

    class Player(avrcp.Delegate):
        async def on_key_event(self, key, is_pressed, data):
            pressed.put_nowait((key, is_pressed))

    player = avrcp.Protocol(Player([avrcp.EventId.PLAYBACK_STATUS_CHANGED, avrcp.EventId.TRACK_CHANGED]))
    await player.connect(connection)
    await asyncio.sleep(0.3)
    volumes = player.monitor_volume()
    first = await asyncio.wait_for(anext(volumes), 3)
    world.box.say("volume 77")
    second = await asyncio.wait_for(anext(volumes), 3)
    assert (first, second) == (0, 77), (first, second)
    await player.send_avrcp_command(avrcp.avc.CommandFrame.CommandType.CONTROL, avrcp.SetAbsoluteVolumeCommand(volume=33))
    await world.box.sees("Volume(33)")
    world.box.say("pause")
    keys = [await asyncio.wait_for(pressed.get(), 3) for _ in range(2)]
    assert [state for _, state in keys] == [True, False], keys


async def test_serial_port_carries_the_control_protocol(world):
    connection = await world.pair()
    channel = await rfcomm.find_rfcomm_channel_with_uuid(connection, "1101")
    assert channel == 1, channel
    session = await rfcomm.Client(connection).start()
    port = await session.open_dlc(channel)
    received = bytearray()
    port.sink = received.extend
    sent = b""
    for i in range(200):
        message = bytes([i]) * (i % 90 + 1)
        port.write(message)
        sent += message
        await asyncio.sleep(0.002)
    for _ in range(100):
        if len(received) == len(sent):
            break
        await asyncio.sleep(0.02)
    assert received == sent, (len(received), len(sent))
    await port.disconnect()
    await world.box.sees("SerialClosed")


async def test_home_channel_waits_for_encryption(world):
    world.box.say("open 1 1")
    await asyncio.sleep(0.1)
    connection = await world.connect()
    opening = asyncio.create_task(connection.create_l2cap_channel(l2cap.ClassicChannelSpec(psm=HOME, mtu=1000)))
    channel = await asyncio.wait_for(opening, 5)
    lines = "\n".join(world.box.lines)
    assert lines.index("Secured") < lines.index("HomeOpened"), lines
    received = asyncio.Queue()
    channel.sink = received.put_nowait
    message = bytes(range(250)) * 4
    channel.write(message)
    assert await asyncio.wait_for(received.get(), 3) == message


async def test_strangers_are_refused_outside_of_pairing(world):
    world.box.say("open 1 0")
    await asyncio.sleep(0.1)
    try:
        await world.connect()
    except Exception:
        return
    raise AssertionError("a stranger got in")


async def test_a_known_phone_comes_back_and_a_forgotten_one_does_not(world):
    connection = await world.pair()
    await connection.disconnect()
    await world.box.sees("Disconnected")
    world.box.say("open 1 0")
    await asyncio.sleep(0.1)
    connection = await world.connect()
    await connection.authenticate()
    await connection.encrypt()
    await world.box.sees("Secured")
    await connection.disconnect()
    await world.box.sees("Disconnected")
    world.box.say("forget")
    await asyncio.sleep(0.1)
    try:
        await world.connect()
    except Exception:
        return
    raise AssertionError("a forgotten phone got in")


async def test_the_box_calls_its_phone(world):
    connection = await world.pair()
    await connection.disconnect()
    await world.box.sees("Disconnected")
    called = asyncio.get_running_loop().create_future()
    avdtp.Listener.for_device(world.phone).on("connection", called.set_result)
    remote = asyncio.get_running_loop().create_future()
    world.phone.create_l2cap_server(l2cap.ClassicChannelSpec(psm=0x17), handler=remote.set_result)
    world.box.say("connect " + PHONE[:-2])
    await world.box.sees("Connected")
    await world.box.sees("Secured")
    await asyncio.wait_for(called, 3)
    await asyncio.wait_for(remote, 3)


async def test_a_missing_phone_is_reported(world):
    world.box.say("connect 11:22:33:44:55:66")
    await world.box.sees("Unreachable")


async def attempt(name, test):
    world = World()
    try:
        await asyncio.wait_for(world.start(), 10)
        await asyncio.wait_for(test(world), 20)
        return f"ok   {name}"
    except Exception as error:
        return f"FAIL {name}: {type(error).__name__} {str(error)[:900]}"
    finally:
        await world.stop()


async def main():
    # The simulated radio complains of each command it does not know, scan settings above all.
    logging.basicConfig(level=logging.CRITICAL)
    wanted = sys.argv[1] if len(sys.argv) > 1 else ""
    tests = [(n[5:], t) for n, t in globals().items() if n.startswith("test_") and wanted in n]
    results = await asyncio.gather(*(attempt(name, test) for name, test in tests))
    print(*results, sep="\n")
    sys.stdout.flush()
    os._exit(any(result.startswith("FAIL") for result in results))


if __name__ == "__main__":
    asyncio.run(main())
