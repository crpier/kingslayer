#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PATH:$HOME/.blood/bin"
if [[ $(uname -s) != Linux || $(getconf LONG_BIT) != 64 ]]; then
  echo 'The X11 bindings require 64-bit Linux.' >&2
  exit 2
fi
mkdir -p target/native
cd native
blood build desktop.main --release -o ../target/native/chess3
