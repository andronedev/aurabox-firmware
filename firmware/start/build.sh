#!/bin/sh
# Build what starts our program from the flash: hook.bin, stub.bin, check.bin, load.bin.
set -e
cd "$(dirname "$0")"
out=../target/start
mkdir -p "$out"
llvm="$(brew --prefix llvm@14 2>/dev/null)/bin"
[ -x "$llvm/clang" ] || llvm="$(brew --prefix llvm)/bin"
arm="--target=armv5te-none-eabi -mcpu=arm926ej-s"
"$llvm/clang" $arm -c hook.s -o "$out/hook.o"
"$llvm/clang" $arm -c load.s -o "$out/load.o"
"$llvm/clang" $arm -mthumb -Oz -ffreestanding -fropi -Wall -Werror -c check.c -o "$out/check.o"
for part in hook stub; do "$llvm/llvm-objcopy" -O binary -j .$part "$out/hook.o" "$out/$part.bin"; done
"$llvm/llvm-objcopy" -O binary -j .load "$out/load.o" "$out/load.bin"
"$llvm/llvm-objcopy" -O binary -j .head "$out/check.o" "$out/head.bin"
"$llvm/llvm-objcopy" -O binary -j .entry "$out/check.o" "$out/entry.bin"
cat "$out/head.bin" "$out/entry.bin" > "$out/check.bin"
# Nothing links these parts: an address left to fill in would be a bug.
if "$llvm/llvm-objdump" -r -j .entry -j .load -j .stub -j .hook "$out/check.o" "$out/load.o" "$out/hook.o" | grep R_ARM; then
    echo "start: an address was left empty" >&2
    exit 1
fi
wc -c "$out"/*.bin
