#!/usr/bin/env bash
# Build serially. The Worker imports only chess3.wasm.
set -euo pipefail
cd "$(dirname "$0")/.."
bash scripts/build-engine.sh
bash scripts/build-engine.sh interface
out=target/web
mkdir -p "$out"
(cd pages && PATH="$PATH:$HOME/.blood/bin" blood build pages.main --release -o ../target/pages)
./target/pages
rm -f "$out/host.js" # The page now includes the loader.
cp web/online.js web/_headers "$out/"
cp assets/fonts/LICENSE "$out/font-license.txt"
{
  printf '\n\nLiberation Serif\n================\n\n'
  cat assets/fonts/Liberation-LICENSE
  for family in Bodoni Plex; do
    printf '\n\n%s\n\n' "$family"
    cat "assets/fonts/$family-LICENSE"
  done
} >> "$out/font-license.txt"
cp target/{chess3,interface}.wasm web/{chess3,interface,codec}.js assets/kingslayer/{pieces.png,buttons.png,scenery.png,title.webp} \
  assets/fonts/{AdwaitaSans-Regular,LiberationSerif-Bold,BodoniModa,IBMPlexMono-Medium}.ttf "$out/"
printf '\nWeb build: %s\nServe with: npx --yes http-server@14.1.1 target/web -a 127.0.0.1 -p 8080 -c-1\n' "$out"
