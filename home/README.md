# A player for Music Assistant

Optional, and separate from the firmware. The box has no Wi-Fi: a small computer with Bluetooth, near it, makes it a player of [Music Assistant](https://www.music-assistant.io) through [Sendspin](https://www.sendspin-audio.com), and draws the music on its screen.

```
Music Assistant --Sendspin, network--> Raspberry Pi --Bluetooth--> Aurabox
                                          sound: A2DP, through bluealsa
                                          pictures, volume, state: the box's own channel
```

**State: tested against a real Sendspin server and a simulated box. Never run with a real box.** The two delays are estimates.

## Who does what

| | |
|---|---|
| Moments | each piece of sound and each picture carries the time it is meant for, on the server's clock. The bridge sends it early by the time the way to the box takes |
| Drift | the bridge adds or cuts sound when it is more than 5 ms off; the box follows the bridge's clock |
| Volume | both ways: buttons of the box, Music Assistant |
| Pictures | 25 a second: bars, with a colour that turns with the measures. Or let the box draw: `LIGHTS=box` |
| Box out of reach | the player shows as unavailable, and comes back by itself |

Playing with other speakers in step depends on the measured delay and on the Bluetooth link: not promised before it is measured.

## Install

A Raspberry Pi or any Linux with BlueZ, near the box. A USB dongle is better than the Pi's own Bluetooth, which shares its antenna with the Wi-Fi.

```bash
sudo apt install bluez bluez-alsa-utils python3-venv
```

Pair once: hold **play** one second on the box, then

```bash
bluetoothctl --timeout 20 scan on
```

```bash
bluetoothctl pair AA:BB:CC:DD:EE:FF && bluetoothctl trust AA:BB:CC:DD:EE:FF
```

Put this folder in `/opt/aurabox`, then:

```bash
sudo python3 -m venv /opt/aurabox/.venv && sudo /opt/aurabox/.venv/bin/pip install -r /opt/aurabox/requirements.txt
```

`/etc/systemd/system/aurabox.service`:

```ini
[Unit]
After=bluetooth.service bluealsa.service network-online.target
Wants=network-online.target

[Service]
DynamicUser=yes
SupplementaryGroups=audio bluetooth
StateDirectory=aurabox
WorkingDirectory=/opt/aurabox
Environment=AURABOX=AA:BB:CC:DD:EE:FF
Environment=SENDSPIN_URL=ws://music-assistant.local:8927/sendspin
ExecStart=/opt/aurabox/.venv/bin/python -m nqnt_aurabox
Restart=always

[Install]
WantedBy=multi-user.target
```

```bash
sudo systemctl enable --now aurabox
```

Then once, in Music Assistant, settings of the player "Aurabox": paste the pairing token, which `sudo cat /var/lib/private/aurabox/pairing-token` shows. It is a secret.

## Settings

| Variable | Default | |
|---|---|---|
| `AURABOX` | | Bluetooth address of the box |
| `SENDSPIN_URL` | | Music Assistant's Sendspin server |
| `SOUND_DELAY_MS` | 280 | from the bridge to the ear: 100 of ALSA, 150 in the box, the air |
| `LIGHT_DELAY_MS` | 30 | from the bridge to the screen |
| `LIGHTS` | `server` | anything else leaves the screen to the box |
| `STATE_DIRECTORY` | set by systemd | where the keys are kept |

## Measure the sound delay

1. Group the box with a wired player whose delay is right, quiet, and play short, irregular sounds (speech is good; a steady beat can fool you by a whole beat).
2. Record both with one microphone at the same distance.
3. The gap between the two is the error: the box late by 40 ms means `SOUND_DELAY_MS` 40 higher.

## For other programs

`nqnt_aurabox/protocol.py` (bytes) and `link.py` (Bluetooth) work without the rest, for example for a script of Home Assistant. All commands: [protocol](../docs/protocol.md). Test: `.venv/bin/python tests/test_home.py`, from the root of the repository.
