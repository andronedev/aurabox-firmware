"""Measures the box with the Mac's microphone, and tunes its third sound while it plays.

    /opt/homebrew/bin/python3 tools/measure/measure.py start       connects the Mac to the box
    ... measure.py state | send <hex>                              talks to the box
    ... measure.py sound normal|boost|bare|tuned [filters.json]    what the box does to the music
    ... measure.py sweep <name> [--volume 8] [--level 0.25] [--times 2]
    ... measure.py show <name> [<name> ...]                        levels side by side
    ... measure.py listen <filters.json>                            Enter goes from one sound to the other
    ... measure.py stop

Needs numpy and sox. The recordings are deleted at once: only the answers of the box to
the sweeps are kept, in dumps/measure. The microphone of the box is never used."""
import argparse, json, pathlib, socket, struct, subprocess, sys, tempfile, time

import numpy as np

import acoustics as ac

HERE = pathlib.Path(__file__).parent
KEPT = HERE.parent.parent / "dumps/measure"
SOCKET = pathlib.Path(tempfile.gettempdir()) / "aurabox-link.sock"
APPLICATION = HERE / "target/AuraboxLink.app"
MICROPHONE = "Micro MacBook Pro"
FREQUENCIES = np.geomspace(35, 16_000, 213)
SHOWN = [40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500, 630, 800, 1000, 1250, 1600, 2000, 2500, 3150, 4000, 5000, 6300, 8000, 10000, 12500]
SOUND, TUNE, VOLUME, STATE = 0xE6, 0xE7, 0x08, 0xE1
TONE = 4
OPEN = [1 << 29, 0, 0, 0, 0]


def ask(line, patience=45):
    with socket.socket(socket.AF_UNIX) as link:
        link.settimeout(patience)
        link.connect(str(SOCKET))
        link.sendall(line.encode() + b"\n")
        answer = link.makefile().readline().strip()
    if answer.startswith("error"):
        raise SystemExit(f"{line}: {answer}")
    return answer


def send(*command):
    answer = bytes.fromhex(ask("send " + bytes(command).hex()).split()[1])
    if len(answer) < 3 or answer[1] != command[0] or answer[2] != 0x55:
        raise SystemExit(f"the box refuses {bytes(command).hex()}: {answer.hex()}")
    return answer[3:]


def state():
    names = ("format", "on", "volume", "playing", "view", "battery", "plugged", "degrees", "links", "pairing")
    return dict(zip(names, send(STATE)))


def tune(filters, bass=2_200, treble=390):
    values = [[round(v * (1 << 29)) for v in ac.design(**f)] for f in filters]
    for place, five in enumerate((values + [OPEN] * TONE)[:TONE]):
        send(TUNE, place, *struct.pack("<5i", *five))
    send(TUNE, TONE, *struct.pack("<5i", bass, treble, 0, 0, 0))
    send(SOUND, 2)


def device():
    """The name of the box among the Mac's outputs."""
    listed = subprocess.run(["system_profiler", "SPAudioDataType"], capture_output=True, text=True).stdout
    names = [line.strip(" :") for line in listed.splitlines() if "aura" in line.lower() and line.rstrip().endswith(":")]
    if not names:
        raise SystemExit("the Mac has no sound output to the box")
    return names[0]


def play_and_record(signal, output):
    with tempfile.TemporaryDirectory() as folder:
        played, heard = pathlib.Path(folder) / "played.wav", pathlib.Path(folder) / "heard.wav"
        raw = ["-t", "f64", "-r", str(ac.RATE), "-c", "1", "-"]
        subprocess.run(["sox", "-q", *raw, "-b", "24", "-c", "2", played], input=signal.tobytes(), check=True)
        seconds = len(signal) / ac.RATE + 1.5
        microphone = ["sox", "-q", "-t", "coreaudio", MICROPHONE, "-r", str(ac.RATE), "-c", "1", "-b", "24", heard]
        recording = subprocess.Popen([*microphone, "trim", "0", str(seconds)], stderr=subprocess.DEVNULL)
        time.sleep(0.3)
        if output:
            subprocess.run(["sox", "-q", played, "-t", "coreaudio", output], check=True, stderr=subprocess.DEVNULL)
        recording.wait(seconds + 10)
        return np.frombuffer(subprocess.run(["sox", "-q", heard, *raw], capture_output=True, check=True).stdout)


def sweep(name, level, times, output):
    played = ac.sweep(level)
    noise = ac.impulse(play_and_record(np.zeros_like(played), None), played)
    answers, loudest = [], 0.0
    for _ in range(times):
        heard = play_and_record(played, output)
        # The microphone clicks when it opens.
        loudest = max(loudest, float(np.abs(heard[ac.RATE :]).max()))
        answers.append(ac.impulse(heard, played))
    levels = np.array([ac.response(h, FREQUENCIES) for h in answers])
    KEPT.mkdir(parents=True, exist_ok=True)
    middle = len(noise) // 2
    kept = slice(middle - 2 * ac.RATE, middle + 2 * ac.RATE)
    np.savez_compressed(KEPT / f"{name}.npz", frequencies=FREQUENCIES, levels=levels, level=level,
        noise=ac.spread(noise, FREQUENCIES), loudest=loudest, answers=np.array([h[kept] for h in answers], np.float32))
    print(f"{name}: microphone at most {20 * np.log10(loudest + 1e-9):.0f} dB of its full scale,",
          f"between two sweeps {np.abs(np.diff(levels, axis=0)).mean() if times > 1 else 0:.2f} dB")


def load(name):
    kept = np.load(KEPT / f"{name}.npz")
    return kept, kept["levels"].mean(0)


def show(names):
    print("Hz".rjust(14), *(f"{f:5}" for f in SHOWN))
    for name in names:
        kept, levels = load(name)
        middle = np.mean(levels[(FREQUENCIES > 200) & (FREQUENCIES < 5_000)])
        at = lambda values: " ".join(f"{np.interp(np.log(f), np.log(FREQUENCIES), values):5.1f}" for f in SHOWN)
        print(name[:14].rjust(14), at(levels - middle))
        print("over the noise".rjust(14), at(kept["levels"].mean(0) - kept["noise"]))
        h = kept["answers"][0]
        for harmonic in (2, 3):
            print(f"harmonic {harmonic}".rjust(14), at(ac.distortion(h, FREQUENCIES, harmonic)))
        print("after 4 turns".rjust(14), at(ac.ringing(h, FREQUENCIES)))


def listen(filters):
    """Compares by ear, on music played by the Mac."""
    tune(**filters)
    is_new = True
    while True:
        answer = input(f"  you hear {'the NEW sound' if is_new else 'sound 3'}. Enter: the other one. q then Enter: stop ")
        if answer.strip() == "q":
            return
        is_new = not is_new
        send(SOUND, 2 if is_new else 0)


def start():
    if not APPLICATION.exists():
        subprocess.run([HERE / "build.sh"], check=True)
    if not SOCKET.exists():
        subprocess.run(["open", "-n", APPLICATION, "--args", SOCKET, "AuraBox"], check=True)
        while not SOCKET.exists():
            time.sleep(0.2)
    print(ask("status"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("what", choices=["start", "stop", "pair", "connect", "disconnect", "status", "state", "send", "sound", "sweep", "show", "listen"])
    parser.add_argument("values", nargs="*")
    parser.add_argument("--volume", type=int, help="from 0 to 16")
    parser.add_argument("--level", type=float, default=0.25)
    parser.add_argument("--times", type=int, default=2)
    parser.add_argument("--output", help="another output than the box, to check the chain")
    given = parser.parse_args()
    if given.volume is not None:
        send(VOLUME, given.volume)
    match given.what:
        case "start": start()
        case "stop": ask("quit")
        case "pair" | "connect" | "disconnect" | "status": print(ask(given.what))
        case "state": print(state())
        case "send": print(send(*bytes.fromhex(given.values[0])).hex())
        case "sound":
            match given.values[0]:
                case "normal": send(SOUND, 0)
                case "boost": send(SOUND, 1)
                case "bare": tune([], 0, 0)
                case "tuned": tune(**json.loads(pathlib.Path(given.values[1]).read_text()))
        case "sweep": sweep(given.values[0], given.level, given.times, given.output or device())
        case "show": show(given.values)
        case "listen": listen(json.loads(pathlib.Path(given.values[0]).read_text()))
