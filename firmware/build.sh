#!/bin/sh
# Test the host-side crates, then build the programs for the box's ARM926.
# RUSTC_BOOTSTRAP: the target ships no prebuilt core, and building it needs an unstable flag.
set -e
cd "$(dirname "$0")"
[ "$1" = --no-tests ] || cargo test --quiet
# A panic becomes an unknown instruction, which the safety net of `board` catches: no messages.
# What needs no speed is built in Thumb, a third smaller: it all has to fit in the RAM.
thumb='rustflags=["-Ctarget-feature=+thumb-mode"]'
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Dwarnings -Zunstable-options -Cpanic=immediate-abort" \
    cargo build --quiet --release -Zbuild-std=core -Zbuild-std-features=compiler-builtins-mem \
    -Zprofile-rustflags --config "profile.release.package.bluetooth.$thumb" \
    --config "profile.release.package.product.$thumb" --config "profile.release.package.ram.$thumb" \
    --config "profile.release.package.display.$thumb" --config "profile.release.package.sensors.$thumb" \
    --config "profile.release.package.board.$thumb" \
    --target armv5te-none-eabi -p ram
llvm="$(brew --prefix llvm@14 2>/dev/null)/bin"
[ -x "$llvm/llvm-objcopy" ] || llvm="$(brew --prefix llvm)/bin"
for program in screen inputs speaker; do
    "$llvm/llvm-objcopy" -O binary target/armv5te-none-eabi/release/$program target/$program.bin
    ls -l target/$program.bin
done
"$llvm/llvm-size" -A target/armv5te-none-eabi/release/speaker | grep -E '^\.(text|rodata|data|bss|log)'
start/build.sh
