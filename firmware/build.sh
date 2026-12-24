#!/bin/sh
# Test the host-side crates, then build the RAM programs for the box's ARM926.
# RUSTC_BOOTSTRAP: the target ships no prebuilt core, and building it needs an unstable flag.
set -e
cd "$(dirname "$0")"
cargo test --quiet
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Clink-arg=-T$PWD/ram-demo/link.ld -Dwarnings" \
    cargo build --quiet --release -Zbuild-std=core -Zbuild-std-features=compiler-builtins-mem \
    --target armv5te-none-eabi -p ram-demo
llvm="$(brew --prefix llvm@14 2>/dev/null)/bin"
[ -x "$llvm/llvm-objcopy" ] || llvm="$(brew --prefix llvm)/bin"
"$llvm/llvm-objcopy" -O binary target/armv5te-none-eabi/release/ram-demo target/ram-demo.bin
ls -l target/ram-demo.bin
