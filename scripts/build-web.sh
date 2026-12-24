#!/usr/bin/env bash
# Build the shared rules/renderer once and stage the same bytes for Pages.
set -euo pipefail
cd "$(dirname "$0")/.."
bash scripts/build-engine.sh
out=target/web
mkdir -p "$out"
cp web/index.html web/host.js web/online.js web/_headers web/404.html "$out/"
cp assets/fonts/LICENSE "$out/font-license.txt"
{
  printf '\n\nLiberation Serif\n================\n\n'
  cat assets/fonts/Liberation-LICENSE
  for family in Bodoni Plex; do
    printf '\n\n%s\n\n' "$family"
    cat "assets/fonts/$family-LICENSE"
  done
} >> "$out/font-license.txt"
cp target/chess3.wasm web/chess3.js web/codec.js assets/kingslayer/{pieces.png,buttons.png,scenery.png,title.webp} \
  assets/fonts/{AdwaitaSans-Regular,LiberationSerif-Bold,BodoniModa,IBMPlexMono-Medium}.ttf "$out/"
printf '\nWeb build: %s\nServe with: npx --yes http-server@14.1.1 target/web -a 127.0.0.1 -p 8080 -c-1\n' "$out"
