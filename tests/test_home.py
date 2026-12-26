"""The bridge between a real Sendspin server and a box that only notes what it gets, and when.

Needs aiosendspin. No sound is played: the output is a list.
"""
import asyncio, math, struct, sys, time
from pathlib import Path

ROOT = Path(__file__).parent.parent
sys.path.insert(0, str(ROOT / "home"))
from aiosendspin.models.types import AudioCodec
from aiosendspin.noise.keys import Identity
from aiosendspin.noise.trust_store import InMemoryClientPairingStore, InMemoryServerPairingStore
from aiosendspin.server.audio import AudioFormat
from aiosendspin.server.server import SendspinServer

from aurabox import protocol
from aurabox.bridge import RATE, Bridge
from aurabox.lights import HUES, Lights
from aurabox.link import Box

PORT, SOUND_MS, LIGHT_MS = int(sys.argv[1]) if len(sys.argv) > 1 else 18927, 280, 30


class FakeChannel:
    """Answers as the firmware does."""

    def __init__(self):
        self.got, self.volume, self.answers = [], 63, asyncio.Queue()

    async def send(self, packet):
        self.got.append((time.monotonic(), packet))
        values = b""
        if packet[0] == 0x08: self.volume = packet[1] * 127 // 16
        if packet[0] == 0xE1: values = bytes([1, 1, self.volume, 0, 0, 5, 1, 25, 1, 0])
        self.answers.put_nowait(bytes([4, packet[0], 0x55]) + values)

    async def receive(self): return await self.answers.get()
    def close(self): pass


class FakeOutput:
    """As aplay: what is written is played without a gap, from the moment it is open."""
    def __init__(self): self.got, self.is_closed, self.opened = [], False, time.monotonic()
    def write(self, pcm): self.got.append((time.monotonic(), pcm))
    async def close(self): self.is_closed = True


async def until(what, seconds=10):
    async with asyncio.timeout(seconds):
        while not what(): await asyncio.sleep(0.02)


def check_protocol():
    rows = [[0] * 10 for _ in range(10)]
    rows[0][0], rows[0][1], rows[9][9] = 1, 2, 7
    body = protocol.picture(rows)
    assert len(body) == 55 and body[5] == 0x21 and body[54] == 0x70  # as in control.rs
    state = protocol.read_state(bytes([1, 1, 56, 1, 3, 6, 1, 0xFE, 2, 0]))
    assert state.volume == 56 and state.celsius == -2 and state.view is protocol.View.MUSIC and state.links == 2 and state.lamp is None
    state = protocol.read_state(bytes([1, 1, 56, 1, 3, 6, 1, 0xFE, 2, 0, 5, 6, 0b101]))
    assert (state.brightness, state.lamp, state.sound, state.has_12_hours) == (5, protocol.Color.CYAN, 1, True)
    for step in range(17): assert protocol.step_of(protocol.percent_of(step * 127 // 16)) == step
    lights = Lights()
    assert sum(map(bool, sum(lights.spectrum([65535] * 10), []))) == 100
    assert 80 <= sum(map(bool, sum(lights.spectrum([0] * 10), []))) < 100, "bars come down gently"
    for _ in range(4): lights.beat(None)
    assert lights.spectrum([65535] * 10)[9][0] == HUES[1]


async def check_bridge():
    loop = asyncio.get_running_loop()
    server = SendspinServer(loop, Identity.generate(), "test", pairing_store=InMemoryServerPairingStore())
    await server.start_server(port=PORT, host="127.0.0.1", discover_clients=False)
    channel, outputs = FakeChannel(), []

    async def connect(): return Box(channel)
    async def open_output():
        await asyncio.sleep(0.12)  # a slow start must not delay the music
        outputs.append(FakeOutput())
        return outputs[-1]
    bridge = Bridge(Identity.generate(), InMemoryClientPairingStore(), connect, open_output,
                    sound_delay_ms=SOUND_MS, light_delay_ms=LIGHT_MS)
    await bridge.client.set_unpaired_access(enabled=True)
    running = asyncio.create_task(bridge.run(f"ws://127.0.0.1:{PORT}/sendspin"))
    await until(lambda: server.connected_clients and bridge._box)
    player = server.connected_clients[0]
    await server.trust_unpaired(player.client_id)
    await until(lambda: bridge.client.is_time_synchronized())
    await asyncio.sleep(1)

    # Silence, then a note: both the sound and the picture tell when it comes.
    stream = player.group.start_stream()
    format = AudioFormat(RATE, 16, 2)
    seconds, note_at = 4, 2
    starts = None
    for i in range(seconds * 10):
        frames = range(i * RATE // 10, (i + 1) * RATE // 10)
        pcm = b"".join(struct.pack("<hh", *[int(12000 * math.sin(2 * math.pi * 440 * n / RATE)) if n >= note_at * RATE else 0] * 2) for n in frames)
        stream.prepare_audio(pcm, format)
        at = await stream.commit_audio()
        if starts is None: starts = at
        await stream.sleep_to_limit_buffer(2_000_000)
    offset = time.monotonic() - bridge.client.now_us() / 1e6
    # The server and this test share one clock.
    note = starts / 1e6 + note_at + offset
    await until(lambda: time.monotonic() > note + 1)

    output = outputs[0]
    samples = b"".join(pcm for _, pcm in output.got)
    inside = next(i for i, value in enumerate(samples) if value) / 4 / RATE
    sound = output.opened + inside - (note - SOUND_MS / 1000)
    drawn = [(at, body) for at, body in channel.got if body[0] == 0x44 and any(body[5:])]
    # The clock of the server, as the bridge knows it: here it is the same one.
    error = bridge.client.compute_play_time(starts) + SOUND_MS * 1000 - starts
    light = drawn[0][0] - (note - LIGHT_MS / 1000)
    print(f"     sound sent {sound * 1000:+.0f} ms from its moment, the first picture {light * 1000:+.0f} ms, {len(drawn)} pictures, clocks {error / 1000:+.1f} ms apart")
    assert abs(sound) < 0.01 and -0.07 < light < 0.08
    assert len(outputs) == 1 and len(samples) > 3 * RATE * 4

    # The volume, both ways.
    player.role("player@v1").set_player_volume(25)
    await until(lambda: channel.volume == 4 * 127 // 16)
    await asyncio.sleep(3.2)
    channel.volume = 10 * 127 // 16  # its buttons
    await until(lambda: player.role("player@v1").get_player_volume() == 62)
    await player.group.stop()
    await until(lambda: output.is_closed and channel.got[-1][1][:1] in (b"\x45", b"\xe1"))
    running.cancel()
    await asyncio.wait([running])
    await server.close()


check_protocol()
print("ok   protocol and lights")
asyncio.run(asyncio.wait_for(check_bridge(), 45))
print("ok   the bridge plays and draws at the right moment")
