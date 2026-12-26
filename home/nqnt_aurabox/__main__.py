"""Runs on the Pi, as a service. Settings come from the environment; see home/README.md."""

import asyncio
import logging
import os
from pathlib import Path

from aiosendspin.noise.keys import Identity, generate_psk, psk_id_for
from aiosendspin.noise.pairing_token import PSKPairingToken, encode_psk_token
from aiosendspin.noise.trust_store import FileClientPairingStore, PairingPsk

from .bridge import LIGHT_DELAY_MS, SOUND_DELAY_MS, Aplay, Bridge
from .link import Box, L2cap


def write_secret(path: Path, content: bytes) -> None:
    path.touch(mode=0o600)
    path.write_bytes(content)


async def main() -> None:
    logging.basicConfig(level=logging.INFO, format="%(name)s %(levelname)s %(message)s")
    state, address = Path(os.environ["STATE_DIRECTORY"]), os.environ["AURABOX"]
    key = state / "identity.key"
    if not key.exists():
        write_secret(key, Identity.generate().private_bytes)
    identity = Identity.from_private_bytes(key.read_bytes())
    store = await FileClientPairingStore.open(state / "pairing.json")
    token = state / "pairing-token"
    if not token.exists():
        # To be given once to Music Assistant, in the settings of this player.
        psk = generate_psk()
        await store.set_pairing_psk(PairingPsk(psk_id=psk_id_for(psk), psk=psk))
        write_secret(token, encode_psk_token(PSKPairingToken(client_id=identity.peer_id, pairing_psk=psk)).encode())

    async def connect() -> Box:
        return Box(await L2cap.open(address))

    await Bridge(
        identity, store, connect, lambda: Aplay.open(address),
        sound_delay_ms=float(os.environ.get("SOUND_DELAY_MS", SOUND_DELAY_MS)),
        light_delay_ms=float(os.environ.get("LIGHT_DELAY_MS", LIGHT_DELAY_MS)),
        draws=os.environ.get("LIGHTS", "server") == "server",
    ).run(os.environ["SENDSPIN_URL"])


asyncio.run(main())
