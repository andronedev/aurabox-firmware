#!/bin/sh
# Rebuild flash_reader.bin (Homebrew LLVM).
set -e
cd "$(dirname "$0")"
llvm="$(brew --prefix llvm@14 2>/dev/null)/bin"
[ -x "$llvm/clang" ] || llvm="$(brew --prefix llvm)/bin"
obj="$(mktemp)"
trap 'rm -f "$obj"' EXIT
"$llvm/clang" --target=armv5te-none-eabi -mcpu=arm926ej-s -marm -Oz -ffreestanding -Wall -Werror -c flash_reader.c -o "$obj"
"$llvm/llvm-objcopy" -O binary -j .text "$obj" flash_reader.bin
