"""Install our firmware on the Aurabox, or put the original back, over USB.

    install.py check     read the whole flash and say what is in it; writes nothing
    install.py rehearse  write a free block, then the original over itself: the way back works
    install.py install   our firmware, then the hook that starts it
    install.py install --with-calls
                         the same with phone calls. This one can open the microphone,
                         during a call only; the other does not contain the code to do so
    install.py restore   the original, exactly as it was

Needs the verified backup in dumps/. Only the blocks named in image.py are ever written:
the boot code and the original's button test stay, so USB boot stays (plugged in, off,
hold play and press power), whatever happens here. Each block is read back, and a command
that was cut can be run again: it does what is left.
"""
import hashlib, struct, sys, time

import usb.core
import usb.util

import image
from backup_flash import BLOCK as READ, BUFFER, CODE, OK, PROGRAM as READER, Loader, prepare, read_block
from pathlib import Path
from read_boot import OUT, connect

WRITER = Path(__file__).with_name("flash_writer.bin")
DATA = 0x80C820
ENOUGH = 0x819000  # the end of the RAM the writer uses
WORDS = {2: "the flash does not answer", 3: "this block is not ours to write", 4: "the flash refused to be written",
         5: "the block does not hold what was written", 6: "the flash is protected against writing"}
WAIT = 0.6  # a block takes about 0.2 s; a command sent too early is lost
SCRATCH = image.END - 2 * image.BLOCK
WAY_BACK = "USB boot still works: run this command again, or `install.py restore`."


# The boot code and the application of the only version known: ours starts from inside of it, and
# takes from it the patch of the radio.
KNOWN = "17057c00f473cc5cee829486c1521e78be28ab5f0cc2685f525476d6eede1162"


class Writer(Loader):
    room = CODE, ENOUGH


def backup():
    """The original, only if both reads of the backup agree."""
    found = sorted(OUT.glob("flash-*-a.bin"))
    if not found:
        raise RuntimeError("no backup in dumps/: run backup_flash.py first")
    first, second = found[0], found[0].with_name(found[0].name.replace("-a.bin", "-b.bin"))
    data = first.read_bytes()
    if len(data) != image.SIZE or data != second.read_bytes() or data[0x20:0x28] != b"SUPERNNC":
        raise RuntimeError(f"{first.name} is not a verified backup")
    return data


def check_version(original):
    parts = original[:0x871C] + original[0x10200:0x10200 + 0xC679C]
    if (found := hashlib.sha256(parts).hexdigest()) != KNOWN:
        raise RuntimeError(f"this box has another version of the original firmware than the one studied ({found[:16]}). "
                           "Our firmware could not start on it")


def write_block(box, address, data):
    """Returns whether something had to be written."""
    box.load(BUFFER, data)
    box.load(DATA, struct.pack("<8I", address, BUFFER, 0, 0, 0, 0, 0, 0))
    if box.memory(BUFFER, len(data)) != data:
        raise RuntimeError(f"the data did not arrive intact in RAM; {address:#x} was not touched")
    box.run()
    for wait in (WAIT, 2 * WAIT, 4 * WAIT):
        time.sleep(wait)
        try:
            status, erased, written = struct.unpack("<3I", box.memory(DATA, 64)[8:20])
            break
        except usb.core.USBTimeoutError:
            pass
    else:
        raise RuntimeError(f"no answer after {address:#x}")
    if status != OK:
        raise RuntimeError(f"{WORDS.get(status, f'status {status:#x}')}, at {address:#x}")
    return bool(erased or written)


def write_blocks(box, blocks):
    prepare(box, WRITER.read_bytes())
    begin, changed = time.time(), 0
    for i, (address, data) in enumerate(blocks.items(), 1):
        changed += write_block(box, address, data)
        print(f"\r  block {i} of {len(blocks)}", end="", flush=True)
    print(f"\r  {len(blocks)} blocks right, {changed} of them written, in {time.time() - begin:.0f} s")


def read_all(box, start=0, end=image.SIZE):
    prepare(box, READER.read_bytes())
    parts = []
    for address in range(start, end, READ):
        parts.append(read_block(box, address)[0])
        print(f"\r  reading {100 * (address + READ - start) // (end - start)} %", end="", flush=True)
    print()
    return b"".join(parts)


def blocks_of(flash, addresses):
    return {address: flash[address:address + image.BLOCK] for address in addresses}


def differences(flash, other):
    return [a for a in range(0, image.SIZE, image.BLOCK) if flash[a:a + image.BLOCK] != other[a:a + image.BLOCK]]


def is_ours(address):
    return address == image.PATCHED or image.START <= address < image.END


def is_original_settings(address):
    return 0x1C0000 <= address < 0x1D0000


def check_before(box, original):
    """Nothing is written to a flash that is not the one that was saved."""
    prepare(box, READER.read_bytes())
    for start in (0, 0x10000, 0x80000):
        now = read_block(box, start)[0]
        for at in range(0, READ, image.BLOCK):
            address = start + at
            if not is_ours(address) and now[at:at + image.BLOCK] != original[address:address + image.BLOCK]:
                raise RuntimeError(f"this box is not the one of the backup, at {address:#x}: nothing was written")


def check(box, original):
    """Returns whether the flash holds the original, but for its own settings."""
    flash = read_all(box)
    changed = [a for a in differences(flash, original) if not is_original_settings(a)]
    ours = [has_calls for has_calls in (False, True)
            if all(is_original_settings(a) or a >= image.SETTINGS for a in differences(flash, image.installed(original, has_calls)))]
    if not changed:
        print("the original firmware, exactly as in the backup")
    elif ours:
        print("our firmware, whole, in this version,", "with phone calls" if ours[0] else "without microphone")
    else:
        print("neither the original nor this version of ours. Blocks changed from the original:",
              ", ".join(hex(a) for a in changed))
    unknown = [a for a in changed if not is_ours(a)]
    if unknown:
        print("Changed, but never written by this tool:", ", ".join(map(hex, unknown)))
    return not changed


def has_to_be_original(box, original):
    if not check(box, original):
        raise RuntimeError("the flash is not the backup")


def rehearse(box, original):
    check_before(box, original)
    print("1. a free block, written then erased")
    pattern = hashlib.shake_256(b"aurabox").digest(image.BLOCK)
    blocks = blocks_of(original, [SCRATCH])
    write_blocks(box, {SCRATCH: pattern})
    write_blocks(box, blocks)
    print("2. the block of the original that installing changes: changed, then put back")
    write_blocks(box, {image.PATCHED: image.patched(original)})
    write_blocks(box, blocks_of(original, [image.PATCHED]))
    print("3. the whole flash, compared with the backup")
    has_to_be_original(box, original)
    print("THE WAY BACK WORKS. Now switch the box off and on: it has to start as it always did.")


def install(box, original, has_calls=False):
    check_before(box, original)
    print("1. the program, in the free part of the flash")
    ours = image.ours(has_calls)
    if read_all(box, image.PATCHED & -READ, (image.PATCHED & -READ) + READ)[image.PATCHED % READ:][:image.BLOCK] != original[image.PATCHED:][:image.BLOCK]:
        # An update that is cut has to leave a box that starts: the original, meanwhile.
        write_blocks(box, blocks_of(original, [image.PATCHED]))
    write_blocks(box, ours)
    print("2. the hook, last: from now on the box starts our program")
    write_blocks(box, {image.PATCHED: image.patched(original)})
    print("INSTALLED. Switch the box off, unplug it, then press power for one second.")


def restore(box, original):
    print("1. the block of the original")
    write_blocks(box, blocks_of(original, [image.PATCHED]))
    print("2. our part of the flash, erased")
    write_blocks(box, blocks_of(original, range(image.START, image.END, image.BLOCK)))
    print("3. the whole flash, compared with the backup")
    has_to_be_original(box, original)
    print("THE ORIGINAL IS BACK.")


COMMANDS = {"check": check, "rehearse": rehearse, "install": install, "restore": restore}


def main():
    name, options = (sys.argv + [""])[1], sys.argv[2:]
    if name not in COMMANDS or options not in ([], ["--with-calls"] if name == "install" else []):
        sys.exit(__doc__)
    try:
        original = backup()
        if name != "check":
            check_version(original)
        image.installed(original, bool(options))
    except (RuntimeError, OSError) as e:
        sys.exit(f"stopped, nothing was written: {e}")
    dev = connect()
    try:
        COMMANDS[name](Writer(dev, 0x03, 0x82), original, *map(bool, options))
    except (RuntimeError, usb.core.USBError) as e:
        sys.exit(f"\nstopped: {e}\n{WAY_BACK}")
    finally:
        usb.util.release_interface(dev, 0)


if __name__ == "__main__":
    main()
