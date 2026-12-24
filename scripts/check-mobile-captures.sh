#!/usr/bin/env bash
# Fail closed against visible canvas output, with no private game-state inspection.
set -euo pipefail
[[ $# = 1 ]] || { echo "Usage: $0 CAPTURE_DIRECTORY" >&2; exit 2; }
for tool in awk magick tesseract; do command -v "$tool" >/dev/null || { echo "$tool is required." >&2; exit 2; }; done
out="$1"
mkdir -p "$out/ocr"
export LC_ALL=C OMP_THREAD_LIMIT=1
failures=0
declare -A layouts=() scanned=() missing=()

fail() { printf 'Mobile assertion failed: %s\n' "$*" >&2; failures=$((failures+1)); }

layout() {
  local name="$1" dimensions width height wide=0 board_bottom=0
  if [[ -n "${layouts[$name]:-}" ]]; then return; fi
  if [[ -n "${missing[$name]:-}" ]]; then return 1; fi
  if [[ ! -s "$out/$name.png" ]]; then
    fail "missing capture $name.png"
    missing[$name]=1
    return 1
  fi
  if ! dimensions=$(magick identify -format '%w %h\n' "$out/$name.png") ||
     [[ ! "$dimensions" =~ ^[1-9][0-9]*\ [1-9][0-9]*$ ]]; then
    fail "unreadable capture $name.png"
    missing[$name]=1
    return 1
  fi
  read -r width height <<< "$dimensions"
  if (( width >= 500 && width > height )); then
    wide=1
  else
    # Match the portrait board extent in Layout::for_touch and board_bottom.
    if ! board_bottom=$(awk -v w="$width" -v h="$height" 'BEGIN {
      e = (w-16)*5.5*sqrt(3)/17; if (e > (h-176)/2) e = (h-176)/2;
      bottom = h/2-24+e;
      print int(bottom)+(bottom>int(bottom));
    }'); then
      fail "cannot locate the board in $name.png"
      missing[$name]=1
      return 1
    fi
  fi
  layouts[$name]="$width $height $wide $board_bottom"
}

scan() {
  local name="$1" region="$2" variant="$3" key="$1-$2-$3"
  local w h wide board_bottom x y cw ch psm=7 scale=300%
  local left header px pw side=0
  local -a polarity=(-negate) contrast=(-level '15%,59%')
  layout "$name" || return 1
  if [[ -n "${scanned[$key]:-}" ]]; then return; fi
  read -r w h wide board_bottom <<< "${layouts[$name]}"
  # Follow the HUD and result geometry. Never search the board or use
  # different UI locations as an OCR fallback.
  header=$((w-24)) px=8 pw=$((w-16))
  if (( header > 560 )); then header=560; fi
  left=$(((w-header)/2))
  if (( wide )); then px=$((w-248)) pw=232 header=224 left=$((w-240)); fi
  case "$region" in
    status)
      x=$((left-2)) y=3 cw=$((header-60)) ch=23
      if (( wide )); then y=12 ch=27; fi ;;
    identity)
      x=$((left+header-64)) y=6 cw=66 ch=19
      if (( wide )); then y=15; fi ;;
    objective|cost)
      x=$((left-2)) y=24 cw=$((header+4)) ch=17
      if [[ "$region" = cost ]]; then x=$((left+header-93)) cw=95; fi
      if (( wide )); then y=39; fi ;;
    white|black)
      if [[ "$region" = black ]]; then side=1; fi
      local col=$(((header-6)/2))
      x=$((left+side*(col+6)+20)) y=42 cw=$((col-18)) ch=19
      if (( wide )); then x=$((left+20)) y=$((60+side*19)) cw=$((header-18)); fi ;;
    action|detail)
      local inset=0
      if [[ "$region" = action ]]; then
        case "$name" in
          blocked|selected|selected-help|drag-ignored|multitouch-ignored|cancel-ignored|refocus-tap|touch-start) inset=20 ;;
        esac
      fi
      x=$((left-2+inset)) cw=$((header+4-inset)) psm=11
      if (( wide )); then
        y=$((h-179))
        if (( y < 103 )); then y=103; fi
      else
        y=$((h-150))
        if (( y < board_bottom+4 )); then y=$((board_bottom+4)); fi
      fi
      ch=$((h-58-y))
      # On landscape phones isolate the heading from the two smaller
      # instruction lines; the compact layout has only a 16 px baseline gap.
      if (( wide && inset )); then
        y=$((h-104))
        if (( h >= 365 )); then y=$((h-137)); fi
        ch=21 psm=7
      fi ;;
    outcome|cause)
      # ResultBanner uses the screen midpoint in both orientations, not the
      # offset board center. Keep the two lines isolated inside the panel.
      cw=$((w-32))
      if (( cw > 320 )); then cw=320; fi
      cw=$((cw-24)) x=$((w/2-cw/2))
      if [[ "$region" = outcome ]]; then
        y=$((h/2-35)) ch=44
      else
        y=$((h/2+13)) ch=17
      fi ;;
    quick|replay)
      local index=1
      if [[ "$region" = replay ]]; then index=0; fi
      x=$((px+index*((pw-12)/3+6)+2)) y=$((h-44)) cw=$(((pw-12)/3-2)) ch=24 ;;
    heading)
      x=22 y=21 cw=$((w-108)) ch=31
      # The wider Game over badge sits beside the terminal Controls heading.
      if [[ "$name" = terminal-new-cancelled ]]; then cw=$((w-124)); fi ;;
    movement-name) x=22 y=21 cw=92 ch=31 ;;
    movement-page) x=$((w-150)) y=29 cw=128 ch=19 ;;
    promotion) x=22 y=234 cw=$((w-44)) ch=21 ;;
    history|events)
      local end=$((h-20))
      if (( h-281 >= 114 )); then end=$((h-55)); fi
      x=22 y=256 cw=$((w-44)) psm=6
      if (( end-257 >= 44 )); then
        if [[ "$region" = events ]]; then
          x=36 y=281 cw=$((w-60)) # Omit the heading and event bullets.
        else
          end=281
        fi
      fi # The shortest ledger renders its heading and latest event together.
      ch=$((end-y)) ;;
    rules)
      cw=$((w-72))
      if (( cw > 568 )); then cw=568; fi
      x=$(((w-cw)/2-2)) y=73 cw=$((cw+4)) ch=120 psm=6
      case "$name" in
        rules-markers) ch=56 ;;
        rules-power|rules-collisions) ch=$((h-170)) ;;
      esac ;;
    diagrams)
      local panel=$((w-48))
      if (( panel > 672 )); then panel=672; fi
      x=$(((w-panel)/2+5)) y=97 cw=$((panel-10)) ch=38 psm=11 ;;
    sizing)
      cw=$((w-24))
      if (( cw > 390 )); then cw=390; fi
      x=$(((w-cw)/2-2)) y=$((h/2-44)) cw=$((cw+4)) ch=32 ;;
    *) fail "unknown OCR region $region"; return 1 ;;
  esac
  (( x >= 0 && y >= 0 && cw > 0 && ch > 0 && x+cw <= w && y+ch <= h )) || return 1
  # A binary raster separates soft/warning text from the scenery. Small
  # ledger coordinates OCR best at 300%; most other text uses this on retry.
  if [[ "$region" = events || "$variant" = retry ]]; then
    contrast=(-threshold 63%)
    if [[ "$variant" = retry ]]; then scale=400%; fi
    if [[ "$region" = replay ]]; then contrast=(-threshold 55%); fi
  fi
  local crop="$out/ocr/$name-$region-crop.png"
  if [[ "$variant" = standard ]]; then
    magick "$out/$name.png" -crop "${cw}x${ch}+${x}+${y}" +repage "$crop" || return 1
  elif [[ -z "${scanned[$name-$region-standard]:-}" ]]; then
    return 1 # A failed crop or OCR command must not fall back to stale output.
  fi
  magick "$crop" -alpha off -colorspace Gray -resize "$scale" "${polarity[@]}" \
    "${contrast[@]}" -bordercolor White -border 20 "$out/ocr/$key.png" || return 1
  tesseract "$out/ocr/$key.png" stdout --psm "$psm" > "$out/ocr/$key.txt" 2> "$out/ocr/$key.log" || return 1
  scanned[$key]=1
}

matches() {
  local name="$1" region="$2" expected="$3" variant actual
  for variant in standard retry; do
    if scan "$name" "$region" "$variant"; then
      local ocr="$out/ocr/$name-$region-$variant.txt"
      if [[ "$region" = action ]]; then
        # A complete title on one line, possibly beside the portrait timing.
        if tr -d '[:blank:]\r' < "$ocr" | grep -Eiq -- "$expected"; then return 0; fi
      else
        actual=$(tr -d '[:space:]' < "$ocr" | tr '[:upper:]' '[:lower:]')
        if [[ "$name/$region" = power-events/events ]]; then
          # First validate the entire ledger, then compare its six destinations
          # as a multiset: taps can land in different browser frames.
          [[ "$actual" =~ ^(whitepawnarrivedat[a-k](1[01]|[1-9])){6}$ ]] || continue
          actual=$(grep -oE 'whitepawnarrivedat[a-k](1[01]|[1-9])' <<< "$actual" | sort | tr -d '\n')
        fi
        if [[ "$actual" =~ $expected ]]; then return 0; fi
      fi
    fi
  done
  return 1
}

assert() {
  local name="$1" region="$2" expected="$3"
  layout "$name" || return 0  # layout has already recorded a missing frame.
  if ! matches "$name" "$region" "$expected"; then
    local key="$name-$region-standard" actual='OCR failed'
    if [[ -n "${scanned[$key]:-}" ]]; then
      actual=$(tr '\n' ' ' < "$out/ocr/$key.txt")
    fi
    fail "$name/$region expected /$expected/; read: $actual (see $out/ocr/$name-$region-*.txt)"
  fi
}

assert_frozen() {
  local name="$1"
  layout "$name-before" && layout "$name-after" || return 0
  cmp -s "$out/$name-before.png" "$out/$name-after.png" || fail "$name did not freeze the canvas"
}
assert_countdown() {
  local name="$1"
  assert "$name" status '^getready$'
  assert "$name" white '^white:6/6freepower$'
  assert "$name" black '^black:6/6freepower$'
  assert "$name" action '^tapawhitepiece$'
  assert "$name" detail 'previewmovesuntilthestart\.'
}
assert unfocused status '^paused:focuslost$'
assert unfocused white '^white:6/6freepower$'
assert unfocused black '^black:6/6freepower$'
assert_countdown opening
assert opening objective '^capturetheenemyking$'
live='^live/[0-9]{2}:[0-9]{2}$'
assert ready status "$live"
assert ready quick '^cpu:easy$'
assert ready identity '^you:white$'
assert ready white '^white:6/6freepower$'
assert blocked action '^whiteking:nolegalmoves$'
assert blocked detail 'tapanotherpiece\.'
assert blocked cost '^cost:2power$'
choose_tile='^whitepawn:chooseatile(1\.2sperstep)?$'
assert selected action "$choose_tile"
assert selected cost '^cost:1power$'
for frame in drag-ignored multitouch-ignored cancel-ignored refocus-tap; do
  assert "$frame" white '^white:6/6freepower$'
  assert "$frame" action "$choose_tile"
done
assert refocus-tap status "$live"
assert paused-before white '^white:5/6freepower$'
assert paused-before status '^paused$'
assert_frozen paused
# A sub-12px gesture across Resume and the CPU control must do neither.
assert cross-control-ignored status '^paused$'
assert cross-control-ignored white '^white:5/6freepower$'
assert cross-control-ignored quick '^cpu:easy$'
assert cpu-normal quick '^cpu:normal$'
assert cpu-hard quick '^cpu:hard$'
assert cpu-easy quick '^cpu:easy$'
assert bot-playing status "$live"
# Easy runs one mover, whose cost must be between 1 and 4 power.
black_active='[2-5]/6freepower'
assert bot-playing black "^black:(6/6freepower|$black_active)$"
arrival='(pawn|knight|bishop|rook|queen|king)arrivedat[a-k](1[01]|[1-9])([^0-9]|$)'
assert menu heading '^gamecontrols$'
assert menu history '^recentevents'
assert menu events "(white|black)$arrival"
if layout bot-playing && ! matches bot-playing black "^black:$black_active$" &&
   ! matches bot-playing detail "black$arrival" && ! matches menu events "black$arrival"; then
  fail 'no rendered Black CPU order or arrival'
fi
assert rules-first heading '^rules/1of6$'
assert rules-first rules '^winbycapturingthekingpreviewonlyforthefirst3seconds\.'
assert rules-markers heading '^rules/2of6$'
assert rules-markers rules '^readtheboardmarkers'
assert rules-markers rules 'whitetargetsareivory'
assert rules-markers rules 'blacktargetsareblue'
assert rules-power heading '^rules/3of6$'
assert rules-power rules '^powerandfollow-upseachsidehas6power\.movingcosts:pawn1;knight,bishop,king2;rook3;queen4\.'
assert rules-power rules 'theyreservenopower\.'
assert rules-collisions heading '^rules/4of6$'
assert rules-collisions rules '^captureandinterceptionwhenenemymoverscollide,higherpowerwinsandkeepsitsrouteandqueue\.equalpower:botharelost\.'
assert rules-last heading '^rules/6of6$'
assert rules-last rules '^touch,localplayandpause'
assert movement-king movement-name '^king$'
assert movement-king movement-page '^movement/1of6$'
assert movement-pawn movement-name '^pawn$'
assert movement-pawn movement-page '^movement/6of6$'
assert movement-pawn diagrams 'white:up'
assert movement-pawn diagrams 'black:down'
assert movement-pawn-flipped movement-name '^pawn$'
assert movement-pawn-flipped movement-page '^movement/6of6$'
assert movement-pawn-flipped diagrams 'white:down'
assert movement-pawn-flipped diagrams 'black:up'
assert promotion promotion '^whitenextpromotion:rook$'
assert flipped quick '^cpu:easy$'
assert mode-confirm heading '^switchmode\?$'
for frame in local-orders new-cancelled rotated; do
  assert "$frame" white '^white:5/6freepower$'
  assert "$frame" black '^black:5/6freepower$'
  assert "$frame" quick '^touch:black$'
  assert "$frame" status '^paused$'
done
assert new-confirm heading '^startanewgame\?$'
if layout opening && [[ "${layouts[opening]%% *}" = 320 ]]; then
  assert rotation-too-small sizing '^moreroomneeded$'
fi
assert rotated-menu history '^recentevents'
assert resign-confirm heading '^resignblack\?$'
assert terminal-new-confirm heading '^startanewgame\?$'
assert terminal-new-cancelled heading '^gamecontrols$'
for frame in replay-confirm replay-repeat-ignored; do
  assert "$frame" heading '^startanewgame\?$'
done
for frame in resigned replay-cancelled; do
  assert "$frame" objective '^duration:[0-9]{2}:[0-9]{2}$'
  assert "$frame" quick '^flip$'
  assert "$frame" outcome '^whitewins$'
  assert "$frame" cause '^blackresigned[.]$'
  assert "$frame" replay 'replay$'
done
if layout resigned && layout replay-cancelled; then
  cmp -s "$out/resigned.png" "$out/replay-cancelled.png" || fail 'Replay cancellation did not restore the same result canvas'
fi
assert_countdown replay
assert replay quick '^touch:white$'
assert focus-before status '^paused:focuslost$'
assert focus-before white '^white:5/6freepower$'
assert_frozen focus
assert fullscreen status "$live"
assert fullscreen quick '^cpu:easy$'
assert too-small sizing '^moreroomneeded$'
assert restored quick '^cpu:easy$'
assert selected-help action "$choose_tile"
assert selected-help quick '^touch:white$'
assert selected-help cost '^cost:1power$'
assert selected-help detail 'tapadottomoveoraringtocapture\.'
assert selected-help detail 'steptooneofthreeforwardtiles\.'
assert power-full status '^paused$'
assert power-full action '^whiteordersonhold$'
assert power-full quick '^touch:white$'
assert power-full black '^black:6/6freepower$'
assert power-full white '^white:0/6freepower$'
assert power-full detail 'white:notenoughpower\.nothingqueued\.'
assert power-full detail 'nextlanding:white(0\.[1-9]|1\.[0-2])s'
assert power-cleared status "$live"
assert power-cleared white '^white:6/6freepower$'
assert power-cleared black '^black:6/6freepower$'
assert power-events heading '^gamecontrols$'
assert power-events history '^recentevents'
# Exactly the six submitted White pawn arrivals; never the rejected i6.
assert power-events events '^whitepawnarrivedatc6whitepawnarrivedatd7whitepawnarrivedate8whitepawnarrivedatf9whitepawnarrivedatg8whitepawnarrivedath7$'
assert refocus-before status '^paused:focuslost$'
assert refocus-before white '^white:6/6freepower$'
assert touch-start status "$live"
assert touch-start white '^white:6/6freepower$'
assert touch-start action "$choose_tile"
(( failures == 0 )) || { echo "$failures mobile rendered assertion(s) failed." >&2; exit 1; }
echo 'Mobile rendered assertions passed: countdown locks and preview guidance, movement hints, gestures including cross-control drift, available power and selected cost, landing ETA, six pawn orders and seventh rejection without a queued arrival, blocked and ready pieces, CPU levels, pause, event history, guides, orientation, promotion, resignation, terminal New cancellation to Controls, repeated Replay tap rejection, Replay cancellation to result and deliberate confirmation, focus and focus-only tap, fullscreen, sizing.'
