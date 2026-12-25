#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PATH:$HOME/.blood/bin"
command -v blood >/dev/null || { echo 'Install Anomaly Blood 0.0.22 (blood-lang.org)' >&2; exit 2; }
# Blood uses LLVM ThinLTO. The linker must understand the installed Clang's
# bitcode. Rustup also bundles a usable wasm-ld on some Linux systems.
if [[ -z ${BLOOD_WASM_LD:-} ]] && ! command -v wasm-ld >/dev/null; then
  if command -v wasm-ld-23 >/dev/null; then
    export BLOOD_WASM_LD="$(command -v wasm-ld-23)"
  elif command -v rustc >/dev/null; then
    export BLOOD_WASM_LD="$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin/gcc-ld/wasm-ld"
  else
    echo 'Install wasm-ld matching Clang, or set BLOOD_WASM_LD' >&2
    exit 2
  fi
fi
mkdir -p target
case "${1:-engine}" in
  engine) cd engine; package=chess; out=chess3 ;;
  interface)
    cd interface
    blood pkg fetch --frozen
    package=interface
    out=interface
    ;;
  *) exit 2 ;;
esac
blood build "$package" --release --emit cdylib --target wasm32-unknown-unknown -o "../target/$out.wasm"
