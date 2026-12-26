"""The box as a player of Music Assistant: Sendspin on one side, Bluetooth on the other.

Every piece of sound and every picture comes with the moment it is meant for, on the clock
of the server. Both leave here early by the time their own way to the box takes.
"""

from __future__ import annotations

import asyncio
import contextlib
import heapq
import itertools
import logging
from collections.abc import Awaitable, Callable
from datetime import datetime
from typing import Any, Protocol

from aiosendspin.client.client import SendspinClient
from aiosendspin.models.core import DeviceInfo
from aiosendspin.models.player import ClientHelloPlayerSupport, SupportedAudioFormat
from aiosendspin.models.types import AudioCodec, PlayerCommand, Roles
from aiosendspin.models.visualizer import (
    ClientHelloVisualizerSpectrum, ClientHelloVisualizerSupport, VisualizerStatePayload,
)
from aiosendspin.noise.keys import Identity
from aiosendspin.noise.trust_store import ClientPairingStore

from . import protocol
from .lights import BARS, Lights
from .link import Box

log = logging.getLogger("nqnt_aurabox")

NAME = "Aurabox"
RATE = 44_100
BYTES_PER_SECOND = RATE * 4
FORMAT = SupportedAudioFormat(codec=AudioCodec.PCM, channels=2, sample_rate=RATE, bit_depth=16)
PICTURES = 25
"""A second. The original firmware took 40, and more would only fill the air."""
SOUND_DELAY_MS = 280
"""From here to the ear: 100 ms of ALSA, 150 ms in the box, the air. An estimate, to be measured."""
LIGHT_DELAY_MS = 30
"""From here to the dots. An estimate too."""
OFF_US = 5_000
"""Sound further than this from its moment is put back in place: silence added, or a piece cut."""
LATE_US = 60_000
"""A picture later than this is no longer worth showing."""
AFTER_OPENING = 3.0
"""Seconds during which Linux may put its own volume back on the box, and is not listened to."""


class Output(Protocol):
    """Where the sound goes, at its own pace."""

    def write(self, pcm: bytes) -> None: ...
    async def close(self) -> None: ...


class Aplay:
    """The box as a sound card, through bluealsa. It starts once its 100 ms are full, which is the reserve."""

    def __init__(self, process: asyncio.subprocess.Process) -> None:
        self._process = process

    @classmethod
    async def open(cls, address: str) -> Aplay:
        return cls(await asyncio.create_subprocess_exec(
            "aplay", "-q", "-D", f"bluealsa:DEV={address},PROFILE=a2dp", "-f", "S16_LE", "-c", "2", "-r", str(RATE),
            "-t", "raw", "--buffer-time=100000", "--period-time=20000",
            stdin=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.DEVNULL))

    def write(self, pcm: bytes) -> None:
        pipe = self._process.stdin
        assert pipe is not None
        # More than half a second that did not leave: the box is not listening.
        if self._process.returncode is not None or pipe.transport.get_write_buffer_size() > BYTES_PER_SECOND // 2:
            raise ConnectionError("the sound does not leave")
        pipe.write(pcm)

    async def close(self) -> None:
        with contextlib.suppress(ProcessLookupError):
            self._process.kill()
        await self._process.wait()


class Agenda:
    """Does things at their moment, in order."""

    def __init__(self, now_us: Callable[[], int]) -> None:
        self._now_us, self._things, self._order = now_us, [], itertools.count()
        self._changed = asyncio.Event()

    def add(self, when_us: int, what: Any) -> None:
        heapq.heappush(self._things, (when_us, next(self._order), what))
        self._changed.set()

    def clear(self) -> None:
        self._things.clear()

    async def next(self) -> tuple[int, Any]:
        """The next thing, once its moment has come, and that moment."""
        while True:
            self._changed.clear()
            wait = (self._things[0][0] - self._now_us()) / 1e6 if self._things else None
            if wait is not None and wait <= 0:
                when_us, _, what = heapq.heappop(self._things)
                return when_us, what
            with contextlib.suppress(TimeoutError):
                await asyncio.wait_for(self._changed.wait(), wait)


class Bridge:
    def __init__(
        self,
        identity: Identity,
        store: ClientPairingStore,
        connect: Callable[[], Awaitable[Box]],
        open_output: Callable[[], Awaitable[Output]],
        *,
        sound_delay_ms: float = SOUND_DELAY_MS,
        light_delay_ms: float = LIGHT_DELAY_MS,
        draws: bool = True,
    ) -> None:
        self._connect, self._open_output = connect, open_output
        self._light_delay_us, self._draws = int(light_delay_ms * 1000), draws
        self._box: Box | None = None
        self._output: Output | None = None
        self._volume, self._opened_at = 0, 0.0
        self._is_muted = False
        self._sound_us = 0
        self._lights = Lights()
        self.client = SendspinClient(
            identity, NAME, [Roles.PLAYER, Roles.VISUALIZER], pairing_store=store,
            device_info=DeviceInfo(product_name=NAME, manufacturer="Divoom"),
            player_support=ClientHelloPlayerSupport([FORMAT], buffer_capacity=3 * BYTES_PER_SECOND),
            visualizer_support=ClientHelloVisualizerSupport(buffer_capacity=65_536),
            visualizer_state=VisualizerStatePayload(
                ["spectrum", "beat"], PICTURES, ClientHelloVisualizerSpectrum(BARS, "mel", 40, 12_000)),
            output_delay_ms=sound_delay_ms, required_lead_time_ms=sound_delay_ms + 300, min_buffer_ms=500,
            state_supported_commands=[PlayerCommand.VOLUME, PlayerCommand.MUTE, PlayerCommand.SET_OUTPUT_DELAY],
        )
        self._sound, self._pictures = Agenda(self.client.now_us), Agenda(self.client.now_us)
        self._orders: asyncio.Queue[bytes] = asyncio.Queue()
        client = self.client
        client.add_audio_chunk_listener(lambda at, pcm, *_: self._sound.add(client.compute_play_time(at), pcm))
        client.add_visualizer_listener(self._on_visualizer)
        client.add_stream_end_listener(self._on_stop)
        client.add_stream_clear_listener(self._on_stop)
        client.add_disconnect_listener(lambda: self._on_stop(None))
        client.add_server_command_listener(self._on_command)

    async def run(self, url: str) -> None:
        async with asyncio.TaskGroup() as tasks:
            for work in (self._keep_server(url), self._keep_box(), self._play(), self._draw(), self._obey()):
                tasks.create_task(work)

    # From the server.

    def _on_visualizer(self, frames: list[Any]) -> None:
        for frame in frames:
            # Its moment without the advance of the sound, then with its own.
            at = self.client.compute_play_time(frame.timestamp_us) + self.client.output_delay_us
            self._pictures.add(at - self._light_delay_us, frame)

    def _on_stop(self, roles: list[str] | None) -> None:
        if roles is None or any(role.startswith("player") for role in roles):
            self._sound.clear()
            self._sound.add(self.client.now_us(), None)
        if roles is None or any(role.startswith("visualizer") for role in roles):
            self._pictures.clear()
            self._pictures.add(self.client.now_us(), None)

    def _on_command(self, payload: Any) -> None:
        player = payload.player
        if player is None:
            return
        if player.command is PlayerCommand.VOLUME:
            self._volume, self._is_muted = player.volume, False
        elif player.command is PlayerCommand.MUTE:
            self._is_muted = player.mute
        else:
            return
        self._orders.put_nowait(self._volume_order())

    def _volume_order(self) -> bytes:
        return protocol.volume(0 if self._is_muted else protocol.step_of(self._volume))

    # To the server.

    async def _tell_server(self) -> None:
        if self.client.connected:
            await self.client.send_player_state(
                available=self._box is not None, volume=self._volume, muted=self._is_muted)

    async def _keep_server(self, url: str) -> None:
        while True:
            try:
                await self.client.connect(url)
                log.info("connected to the music server")
                await self._tell_server()
                while self.client.connected:
                    await asyncio.sleep(1)
            except Exception as error:  # whatever it is, the next try is the answer
                log.warning("music server: %r", error)
            await asyncio.sleep(5)

    # The box.

    async def _keep_box(self) -> None:
        while True:
            box = None
            try:
                box = await self._connect()
                await box.ask(protocol.clock(datetime.now()))
                self._volume = protocol.percent_of((await box.state()).volume)
                self._box = box
                log.info("connected to the box")
                await self._tell_server()
                while True:
                    await self._follow(box)
                    await asyncio.sleep(1)
            except (OSError, ValueError, protocol.Refused) as error:
                log.warning("box: %r", error)
            finally:
                self._box = None
                if box:
                    box.close()
            with contextlib.suppress(Exception):
                await self._tell_server()
            await asyncio.sleep(5)

    async def _follow(self, box: Box) -> None:
        """Its buttons change the volume too."""
        volume = (await box.state()).volume
        if self._is_muted or protocol.step_of(protocol.percent_of(volume)) == protocol.step_of(self._volume):
            return
        if asyncio.get_running_loop().time() - self._opened_at < AFTER_OPENING:
            await box.ask(self._volume_order())
            return
        self._volume = protocol.percent_of(volume)
        await self._tell_server()

    async def _obey(self) -> None:
        while True:
            order = await self._orders.get()
            if self._box:
                with contextlib.suppress(OSError, protocol.Refused):
                    await self._box.ask(order)
            with contextlib.suppress(Exception):
                await self._tell_server()

    async def _play(self) -> None:
        while True:
            when_us, pcm = await self._sound.next()
            try:
                if pcm is None:
                    await self._close_output()
                elif self._box:
                    if self._output is None:
                        self._opened_at = asyncio.get_running_loop().time()
                        self._output = await self._open_output()
                        # What comes next is heard from now on: opening took time.
                        self._sound_us = self.client.now_us()
                    self._output.write(self._in_place(when_us, pcm))
            except OSError as error:
                log.warning("sound: %r", error)
                await self._close_output()

    def _in_place(self, when_us: int, pcm: bytes) -> bytes:
        """The output plays without a gap: a piece that comes late would delay all the next ones."""
        off_us = when_us - self._sound_us
        if off_us > OFF_US:
            pcm = bytes(off_us * RATE // 1_000_000 * 4) + pcm
        elif off_us < -OFF_US:
            pcm = pcm[-off_us * RATE // 1_000_000 * 4:]
        self._sound_us += len(pcm) * 1_000_000 // BYTES_PER_SECOND
        return pcm

    async def _close_output(self) -> None:
        output, self._output = self._output, None
        if output:
            await output.close()

    async def _draw(self) -> None:
        shown = None
        while True:
            when_us, frame = await self._pictures.next()
            if frame is None:
                command, self._lights = protocol.view(protocol.View.CLOCK), Lights()
            elif frame.spectrum is None:
                self._lights.beat(frame.is_downbeat)
                continue
            else:
                command = protocol.picture(self._lights.spectrum(frame.spectrum))
                if self.client.now_us() - when_us > LATE_US:
                    continue
            if self._box is None or not self._draws or command == shown:
                continue
            with contextlib.suppress(OSError):
                await self._box.tell(command)
                shown = command
