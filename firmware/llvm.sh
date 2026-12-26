# Sets `llvm`, the folder of clang and llvm-objcopy: $LLVM, else Homebrew's, else the system's.
llvm=${LLVM:-}
if [ -z "$llvm" ] && command -v brew > /dev/null; then
    for name in llvm@14 llvm; do
        [ -n "$llvm" ] || { [ -x "$(brew --prefix $name 2> /dev/null)/bin/llvm-objcopy" ] && llvm="$(brew --prefix $name)/bin"; } || true
    done
fi
[ -n "$llvm" ] || llvm="$(dirname "$(command -v llvm-objcopy || echo /usr/lib/llvm/bin/none)")"
[ -x "$llvm/llvm-objcopy" ] && [ -x "$llvm/clang" ] || { echo "LLVM is missing: set LLVM to the folder of clang and llvm-objcopy" >&2; exit 1; }
