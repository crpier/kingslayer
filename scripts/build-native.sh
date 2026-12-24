#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PATH:$HOME/.blood/bin"
mkdir -p target/native
(
  cd engine
  blood build chess --release --emit staticlib --emit-header ../target/native/chess.h -o ../target/native/libchess.a
)
pkg-config --exists cairo-xlib cairo-ft freetype2 x11
${CC:-cc} -O2 -Wall -Wextra -std=c11 -Itarget/native native/window.c target/native/libchess.a \
  $(pkg-config --cflags --libs cairo-xlib cairo-ft freetype2 x11) -lm -pthread -ldl -o target/native/chess3
