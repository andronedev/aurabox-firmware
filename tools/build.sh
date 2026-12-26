#!/bin/sh
# Rebuild flash_reader.bin and flash_writer.bin (Homebrew LLVM).
set -e
cd "$(dirname "$0")"
llvm="$(brew --prefix llvm@14 2>/dev/null)/bin"
[ -x "$llvm/clang" ] || llvm="$(brew --prefix llvm)/bin"
obj="$(mktemp)"
elf="$(mktemp)"
trap 'rm -f "$obj" "$elf"' EXIT
build() {
    "$llvm/clang" --target=armv5te-none-eabi -mcpu=arm926ej-s -marm -Oz -ffreestanding -Wall -Werror -c "$1.c" -o "$obj"
}
build flash_reader
"$llvm/llvm-objcopy" -O binary -j .text "$obj" flash_reader.bin
# This one calls its own functions, which has to be linked.
build flash_writer
rust="$(rustc --print sysroot)/lib"
DYLD_FALLBACK_LIBRARY_PATH="$rust" "$rust"/rustlib/*/bin/rust-lld -flavor gnu --section-start=.text=0x80C000 -e flash_writer "$obj" -o "$elf"
"$llvm/llvm-objcopy" -O binary -j .text "$elf" flash_writer.bin
