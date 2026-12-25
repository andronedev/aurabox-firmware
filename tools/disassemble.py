"""Disassemble a part of a dump: disassemble.py FILE BASE START END [arm | thumb]"""
import struct, sys

import capstone


def main():
    path, (base, start, end) = sys.argv[1], (int(value, 0) for value in sys.argv[2:5])
    is_thumb = sys.argv[5:] == ["thumb"]
    data = open(path, "rb").read()
    decoder = capstone.Cs(capstone.CS_ARCH_ARM, capstone.CS_MODE_THUMB if is_thumb else capstone.CS_MODE_ARM)
    decoder.skipdata = True
    for line in decoder.disasm(data[start - base : end - base], start):
        literal = ""
        if line.mnemonic.startswith("ldr") and "[pc" in line.op_str:
            distance = int(line.op_str.split("#")[1].rstrip("]"), 0) if "#" in line.op_str else 0
            place = (line.address + (4 if is_thumb else 8) & ~3) + distance - base
            literal = f"  ; {struct.unpack_from('<I', data, place)[0]:#x}"
        print(f"{line.address:x}: {line.mnemonic} {line.op_str}{literal}")


if __name__ == "__main__":
    main()
