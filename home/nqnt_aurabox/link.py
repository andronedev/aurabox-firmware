"""The box's own channel, through the Bluetooth of Linux. The box has to be paired already."""

from __future__ import annotations

import asyncio
import socket
import struct
from typing import Protocol

from . import protocol

# From Linux's bluetooth.h: Python does not name them all.
AF_BLUETOOTH, BTPROTO_L2CAP, SOL_BLUETOOTH, BT_SECURITY, ENCRYPTED = 31, 0, 274, 4, 2
ANSWER_TIME = 2.0


class Channel(Protocol):
    """Whole packets, both ways."""

    async def send(self, packet: bytes) -> None: ...
    async def receive(self) -> bytes: ...
    def close(self) -> None: ...


class L2cap:
    def __init__(self, opened: socket.socket) -> None:
        self._socket = opened

    @classmethod
    async def open(cls, address: str) -> L2cap:
        opened = socket.socket(AF_BLUETOOTH, socket.SOCK_SEQPACKET, BTPROTO_L2CAP)
        try:
            opened.setblocking(False)
            opened.setsockopt(SOL_BLUETOOTH, BT_SECURITY, struct.pack("BB", ENCRYPTED, 0))
            await asyncio.get_running_loop().sock_connect(opened, (address, protocol.PSM))
        except BaseException:
            opened.close()
            raise
        return cls(opened)

    async def send(self, packet: bytes) -> None:
        await asyncio.get_running_loop().sock_sendall(self._socket, packet)

    async def receive(self) -> bytes:
        packet = await asyncio.get_running_loop().sock_recv(self._socket, 1024)
        if not packet:
            raise ConnectionError("the box closed its channel")
        return packet

    def close(self) -> None:
        self._socket.close()


class Box:
    """Commands and their answers, which come back in order."""

    def __init__(self, channel: Channel) -> None:
        self._channel = channel
        self._waiting: list[tuple[int, asyncio.Future[bytes] | None]] = []
        self._reader = asyncio.create_task(self._read())

    @property
    def is_open(self) -> bool:
        return not self._reader.done()

    async def ask(self, command: bytes) -> bytes:
        """The values of the answer. Raises `Refused`, or an OSError when the box is gone."""
        answer: asyncio.Future[bytes] = asyncio.get_running_loop().create_future()
        await self._send(command, answer)
        async with asyncio.timeout(ANSWER_TIME):
            return await answer

    async def tell(self, command: bytes) -> None:
        """Without waiting for the answer: for pictures, whose moment counts."""
        await self._send(command, None)

    async def state(self) -> protocol.State:
        return protocol.read_state(await self.ask(protocol.GET_STATE))

    def close(self) -> None:
        self._reader.cancel()
        self._channel.close()

    async def _send(self, command: bytes, answer: asyncio.Future[bytes] | None) -> None:
        if not self.is_open:
            raise ConnectionError("the box is gone")
        self._waiting.append((command[0], answer))
        await self._channel.send(command)

    async def _read(self) -> None:
        error: Exception = ConnectionError("the box is gone")
        try:
            while True:
                packet = await self._channel.receive()
                try:
                    code, values, refusal = *protocol.read_answer(packet), None
                except protocol.Refused as refused:
                    code, values, refusal = packet[1], b"", refused
                except ValueError:
                    continue
                # An answer that was lost must not shift the next ones.
                place = next((i for i, (asked, _) in enumerate(self._waiting) if asked == code), None)
                if place is None:
                    continue
                answer = self._waiting[place][1]
                del self._waiting[:place + 1]
                if answer and not answer.done():
                    answer.set_exception(refusal) if refusal else answer.set_result(values)
        except OSError as failure:
            error = failure
        finally:
            for _, answer in self._waiting:
                if answer and not answer.done():
                    answer.set_exception(error)
            self._waiting.clear()
