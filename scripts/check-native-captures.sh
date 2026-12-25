#!/usr/bin/env bash
# Assertions at the approved native-input -> F10 screenshot seam, not game test hooks.
set -euo pipefail
setup() {
  [[ $# = 1 ]] || { echo "Usage: $0 CAPTURE_DIRECTORY" >&2; exit 2; }
  for tool in magick tesseract; do
    command -v "$tool" >/dev/null || { echo "$tool is required for screenshot assertions." >&2; exit 2; }
  done
  out="$1"
  mkdir -p "$out/ocr"
  : > "$out/ocr/tesseract.log"
  export OMP_THREAD_LIMIT=1
}

board_geometry() {
  # Layout::new in logical pixels (web screenshots use CSS scale at every DPR).
  awk -v w="$1" -v h="$2" 'BEGIN {
    v = (w-320)/17; z = (h-64)/(11*sqrt(3)); r = v<z ? v : z; if (r<8) r=8
    ring=r*2.55; if (ring<44) ring=44; if (ring>180) ring=180
    title=r*.56; if (title<17) title=17; if (title>25) title=25
    printf "%d %d %d %d %d %d\n", int(r+.5), int(ring+.5), int(title), int(ring*.80),
      int(h/2+3*sqrt(3)*r+.5), int(h/2+3.5*sqrt(3)*r+.5)
  }'
}

normalize() { tr -d '[:space:]' | tr '[:upper:]' '[:lower:]'; }
text() {
  local name="$1" region="$2" orient="${3:-normal}" variant="${4:-}" png="$out/$1.png"
  local width height dimensions x y cx cy crop psm=7 scale=400% level='33%,76%'
  local r ring title half eta_y route_y glyph_min box box_w box_h dx dy
  local ocr="$out/ocr/$name-$region"
  local -a config=() ocr_filter=() polarity=(-negate)
  [[ -f "$png" ]] || { echo "Missing capture: $png" >&2; return 1; }
  dimensions="$(magick identify -format '%w %h' "$png")" || return 1
  read -r width height <<< "$dimensions"
  cx=$((width / 2)); cy=$((height / 2))
  # Logical-pixel anchors from desktop() in engine/hud.blood. Crop the power text before the
  # six pips, and isolate the landing row from Lost/King threatened.
  case "$region" in
    clock) crop="53x24+$((width - 80))+68" ;;
    pause)
      if [[ "$name" = unfocused || "$name" = focus-before ]]; then
        crop="174x20+$((width - 199))+91"
      else
        crop="86x26+$((width - 121))+100"; polarity=()
      fi ;;
    white-cost) crop="70x20+$((width - 286))+$((height - 82))"; level='15%,75%' ;;
    cpu) crop="105x27+112+29"; level='15%,75%' ;;
    top-name) crop="64x29+55+27" ;;
    bottom-name) crop="64x29+$((width - 119))+$((height - 57))" ;;
    top-role) crop="101x20+130+32"; level='15%,75%' ;;
    bottom-role) crop="101x20+$((width - 231))+$((height - 52))"; level='15%,75%' ;;
    white-power|white-landing|black-power|black-landing)
      if [[ "$region:$orient" = black-*:normal || "$region:$orient" = white-*:flipped ]]; then
        x=58; y=63
      else
        x=$((width - 202)); y=$((height - 82))
      fi
      case "$region" in
        *-power) crop="92x20+$((x - 2))+$y"; level='15%,75%' ;;
        *-landing)
          if [[ "$region:$orient" = black-*:normal || "$region:$orient" = white-*:flipped ]]; then
            crop='170x20+56+107'
          else
            crop="170x20+$((width - 226))+$((height - 126))"
          fi
          if [[ "$variant" = maxima ]]; then
            magick "$png" -crop "$crop" +repage -alpha off -colorspace Gray -format '%[fx:maxima]' info:
            return
          fi
          level='15%,75%'
          ;;
      esac
      scale="${variant:-550%}"
      if [[ -n "$variant" ]]; then ocr+="-retry-${variant%\%}"; fi
      ;;
    inspector) crop="226x22+26+$((height - 110))"; level='15%,75%' ;;
    inspector-power) crop="109x18+26+$((height - 86))"; level='15%,75%'; scale=550% ;;
    # The committed mover shows one travel line, then two rejection lines.
    mover-status) crop="226x20+26+$((height - 85))"; level='15%,75%' ;;
    mover-rejection) crop="226x40+26+$((height - 65))"; psm=6 ;;
    idle-rejection) crop="226x40+26+$((height - 68))"; psm=6; level='10%,75%' ;;
    # The dim focus-lost prompt is a single line, unlike general feedback.
    refocus) crop="226x23+26+$((height - 110))"; level='15%,75%'; scale=550% ;;
    feedback) crop="226x108+26+$((height - 110))"; psm=6 ;;
    # Read the two lines strictly inside the screen-centered result panel.
    outcome) crop="380x36+$((cx - 190))+$((cy - 32))" ;;
    cause) crop="380x20+$((cx - 190))+$((cy + 18))"; level='15%,75%' ;;
    guide) crop="580x49+$((cx - 371))+$((cy - 255))" ;;
    guide-power) crop="340x28+$((cx - 371))+$((cy + 4))" ;;
    guide-mouse) crop="229x31+$((cx - 366))+$((cy - 126))" ;;
    guide-black) crop="358x31+$((cx + 7))+$((cy - 126))" ;;
    guide-q) crop="159x22+$((cx + 187))+$((cy + 197))" ;;
    confirmation) crop="484x46+$((cx - 242))+$(((height - 299) / 2 + 88))" ;;
    menu) crop="300x43+$((cx - 254))+$((cy - 226))" ;;
    menu-mode)
      crop="380x21+$((cx - 254))+$((cy - 180))"; scale="${variant:-550%}"; level='15%,75%'
      if [[ -n "$variant" ]]; then ocr+="-retry-${variant%\%}"; fi ;;
    # The promotion row is on an opaque panel. Keep its separator antialiased.
    promotion) crop="225x23+$((cx - 254))+$((cy - 43))"; level='0%,100%' ;;
    small-title|small-detail)
      local small_width=$((width - 24)) small_y=$(((height - 216) / 2))
      if (( small_width > 442 )); then small_width=442; fi
      if (( small_y < 12 )); then small_y=12; fi
      x=$(((width - small_width) / 2 + 20))
      if [[ "$region" = small-title ]]; then
        crop="$((small_width - 40))x48+${x}+$((small_y + 60))"
      else
        crop="$((small_width - 40))x72+${x}+$((small_y + 125))"; psm=6
      fi
      ;;
    opening-title|opening-lock|opening-digit|eta)
      read -r r ring title half eta_y route_y < <(board_geometry "$width" "$height")
      case "$region" in
        opening-title)
          crop="155x$((title + 4))+$((cx - 77))+$((cy - ring - title - 9))"
          level='25%,80%'; scale=550%
          ;;
        opening-lock)
          crop="236x23+$((cx - 118))+$((cy + ring + 6))"; level='15%,75%'; scale=550%
          ;;
        opening-digit)
          # Exclude the moving hand and ticks on the outer dial.
          x=$((ring * 39 / 100))
          half=$((ring * 65 / 100))
          crop="$((2 * x))x$((2 * half))+$((cx - x))+$((cy - half))"
          scale=150%; level='70%,94%'; psm=10; config=(-c tessedit_char_whitelist=123)
          ;;
        eta)
          # The pawn's clear forward vertex pocket has one ivory label on a
          # dark board, north of the f9 sprite. Isolate that background first
          # so OCR never mixes the ETA with a dash or sprite.
          x=$((cx - r - 16)); y=$((eta_y - 3 * r / 2 - 10))
          crop="$((2 * r + 32))x$((r + 10))+$x+$y"
          box="$(magick "$png" -crop "$crop" +repage -alpha off -colorspace Gray -threshold 65% -format '%@' info:)" || return 1
          if [[ ! "$box" =~ ^([0-9]+)x([0-9]+)\+([0-9]+)\+([0-9]+)$ ]]; then
            echo "$name: no ETA pill near f9 ($box)" >&2; return 1
          fi
          box_w="${BASH_REMATCH[1]}"; box_h="${BASH_REMATCH[2]}"
          dx="${BASH_REMATCH[3]}"; dy="${BASH_REMATCH[4]}"
          if (( box_w < 20 || box_w > 50 || box_h < 13 || box_h > 24 )); then
            echo "$name: expected a single ETA pill near f9, got $box" >&2; return 1
          fi
          crop="$((box_w - 4))x$((box_h - 4))+$((x + dx + 2))+$((y + dy + 2))"
          scale=500%; level='0%,100%'; psm=11
          # Keep the small decimal point distinct after resizing.
          polarity=()
          ocr_filter=(-threshold 60%)
          ;;
      esac
      ;;
    *) echo "Unknown capture region: $region" >&2; return 2 ;;
  esac
  magick "$png" -crop "$crop" +repage -alpha off -colorspace Gray -level "$level" \
    -resize "$scale" "${polarity[@]}" -bordercolor White -border 18 "${ocr_filter[@]}" "$ocr.png" || return 1
  if [[ "$region" = opening-digit ]]; then
    # In the scaled crop, the glyph must be at least one ring radius tall.
    glyph_min="$(magick "$ocr.png" -threshold 42% -format '%@' info:)" || return 1
    glyph_min="${glyph_min#*x}"; glyph_min="${glyph_min%%+*}"
    (( glyph_min >= ring )) || { echo "$name: countdown glyph is not large and centered on the board" >&2; return 1; }
  fi
  tesseract "$ocr.png" stdout --psm "$psm" "${config[@]}" \
    2>> "$out/ocr/tesseract.log" > "$ocr.txt" || return 1
  normalize < "$ocr.txt"
}

fail() { echo "Screenshot assertion failed: $*" >&2; exit 1; }
assert() {
  local actual
  actual="$(text "$1" "$2")"
  [[ "$actual" = *"$3"* ]] || fail "$1/$2 expected $3; OCR: $actual"
}
match() {
  local actual retry orient="${4:-normal}"
  actual="$(text "$1" "$2" "$orient")" || fail "$1/$2 could not read OCR"
  if [[ "$actual" =~ $3 ]]; then return 0; fi
  if [[ "$2" = *-landing || "$2" = *-power || "$2" = menu-mode ]]; then
    # Retry the same crop at a different scale, with the same assertion.
    # At 550% Tesseract occasionally reads the menu separator as "[/".
    retry="$(text "$1" "$2" "$orient" 400%)" || fail "$1/$2 could not retry OCR"
    if [[ "$retry" =~ $3 ]]; then return 0; fi
    fail "$1/$2 expected $3; OCR: $actual; retry: $retry"
  fi
  fail "$1/$2 expected $3; OCR: $actual"
}

# Read each corner independently. Six free means no movers; every spent
# point requires a positive Next landing ETA, regardless of pause or focus.
timer='([1-9][0-9]*\.[0-9]|0\.[1-9])s'
participant_landing() {
  local name="$1" side="$2" free="$3" orient="${4:-normal}" peak
  if [[ "$free" = 6 ]]; then
    # OCR enhancement brings out dim scenery. Check raw pixels for foreground
    # instead: idle art stays below .28, while landing text reaches .77.
    peak="$(text "$name" "$side-landing" "$orient" maxima)" || fail "$name/$side-landing could not measure luminance"
    awk -v peak="$peak" 'BEGIN { exit !(peak ~ /^[0-9]+([.][0-9]+)?$/ && peak < .38) }' ||
      fail "$name/$side-landing expected no foreground; peak luminance: $peak"
  else
    match "$name" "$side-landing" "^nextlanding$timer$" "$orient"
  fi
}
participant_power() {
  local name="$1" side="$2" free="$3" orient="${4:-normal}"
  match "$name" "$side-power" "^power$free/6$" "$orient"
  participant_landing "$name" "$side" "$free" "$orient"
}
timing_dependent_power() {
  # Easy can commit one piece (cost 1–4). Other allowed values are specified
  # by the input fixture. Do not waive the landing assertion for either case.
  local name="$1" side="$2" allowed="$3" power free expected="^power($3)/6$"
  power="$(text "$name" "$side-power")" || fail "$name/$side could not read power"
  if [[ ! "$power" =~ $expected ]]; then
    power="$(text "$name" "$side-power" normal 400%)" || fail "$name/$side could not retry power"
  fi
  [[ "$power" =~ $expected ]] || fail "$name/$side expected available power $allowed/6; OCR: $power"
  free="${BASH_REMATCH[1]}"
  participant_landing "$name" "$side" "$free"
  if [[ "${4:-}" = report ]]; then printf '%s\n' "$free"; fi
}
local_players() {
  if [[ "${2:-normal}" = flipped ]]; then
    match "$1" top-name '^white$'; match "$1" bottom-name '^black$'
    match "$1" top-role '^mouse$'; match "$1" bottom-role '^keyboard$'
  else
    match "$1" top-name '^black$'; match "$1" bottom-name '^white$'
    match "$1" top-role '^keyboard$'; match "$1" bottom-role '^mouse$'
  fi
}
check_board() {
  local name="$1" png="$out/$1.png" width height dimensions r ring title half eta_y route_y x rgb smoke bright
  dimensions="$(magick identify -format '%w %h' "$png")"
  read -r width height <<< "$dimensions"
  read -r r ring title half eta_y route_y < <(board_geometry "$width" "$height")
  # The center and extreme files must be exposed, and the strips outside
  # the corner HUD must show dark, non-flat scenery, not a bright side rail.
  for x in $((width / 2 - 15 * r / 2)) $((width / 2)) $((width / 2 + 15 * r / 2)); do
    rgb="$(magick "$png" -crop "5x5+$((x - 2))+$((height / 2 - 2))" +repage \
      -alpha off -format '%[fx:mean.r] %[fx:mean.g] %[fx:mean.b]' info:)"
    awk '{ exit !($1>.19 && $1<.32 && $1>$3+.05 && $3>$2) }' <<< "$rgb" ||
      fail "$name: expected unobstructed burgundy board at x=$x (RGB $rgb)"
  done
  for x in 12 $((width - 84)); do
    local crop="72x$((height - 272))+$x+136"
    smoke="$(magick "$png" -crop "$crop" +repage -alpha off \
      -format '%[fx:mean.r] %[fx:mean.b] %[fx:standard_deviation.r]' info:)"
    bright="$(magick "$png" -crop "$crop" +repage -alpha off -colorspace Gray \
      -threshold 52% -format '%[fx:mean]' info:)"
    awk -v bright="$bright" '{ exit !($1>.05 && $1<.17 && $1>2*$2 && $3>.04 && bright<.002) }' <<< "$smoke" ||
      fail "$name: expected crimson smoke without a side rail at x=$x (red, blue, red deviation: $smoke; bright fraction $bright)"
  done
}
opening() {
  match opening opening-title '^getready$'
  match opening opening-digit '^[123]$'
  match opening opening-lock '^moveslockeduntilstart$'
  match opening clock '^00:00$'
  match opening top-name '^black$'
  match opening bottom-name '^white$'
  match opening bottom-role '^you$'
  participant_power opening white 6
  participant_power opening black 6
}
preview() {
  local actual width height r ring title half eta_y route_y patch before after off_lane
  # Sample the two center columns of the f10→f9 dash; at minimum size a
  # wider patch mixes in its dark outline. Compare against both the same
  # spot before hover and nearby pixels on the same tile.
  read -r width height <<< "$(magick identify -format '%w %h' "$out/hover-preview.png")"
  read -r r ring title half eta_y route_y < <(board_geometry "$width" "$height")
  patch="2x5+$((width / 2 - 1))+$((route_y - 2))"
  before="$(magick "$out/selected.png" -crop "$patch" +repage -alpha off -colorspace Gray -format '%[fx:mean]' info:)"
  after="$(magick "$out/hover-preview.png" -crop "$patch" +repage -alpha off -colorspace Gray -format '%[fx:mean]' info:)"
  off_lane="$(magick "$out/hover-preview.png" -crop "2x5+$((width / 2 + 3))+$((route_y - 2))" +repage \
    -alpha off -colorspace Gray -format '%[fx:mean]' info:)"
  awk -v a="$after" -v b="$before" -v o="$off_lane" 'BEGIN { exit !(a>.63 && a-b>.12 && a-o>.12) }' ||
    fail "hover did not draw a bright dash in the selected pawn's lane ($before → $after; off lane $off_lane)"
  actual="$(text hover-preview eta)"
  [[ "$actual" = 1.2s ]] || fail "f9 planned ETA expected 1.2s; OCR: $actual"
  match hover-preview inspector '^whitepawn\(ready\)$'
  match hover-preview inspector-power '^power1$'
  participant_power hover-preview white 6
}
promotion_preset() {
  match match-menu menu '^matchmenu$'
  match match-menu menu-mode '^solo[·•.-]cpueasy/paused$'
  match match-menu promotion '^white[·•.-]queen$'
  match promotion-knight menu '^matchmenu$'
  match promotion-knight promotion '^white[·•.-]knight$'
}

native_checks() {
  setup "$@"
  assert opening cpu 'cpu:easy'
  assert cpu-normal cpu 'cpu:normal'
  assert cpu-hard cpu 'cpu:hard'
  assert cpu-easy cpu 'cpu:easy'
  opening
  assert opening feedback 'selectapiece,thenamark'

  check_board selected
  match selected inspector '^whitepawn\(ready\)$'
  match selected inspector-power '^power1$'
  match selected white-cost '^cost1$'
  participant_power selected white 6
  timing_dependent_power selected black '[2-6]'
  preview
  match hover-committed inspector '^whitepawn\(committed\)$'
  participant_power hover-committed white 5
  # All three orders were issued; the knight committed alongside two pawns.
  participant_power three-plays white 2
  timing_dependent_power three-plays black '[2-6]'
  match three-plays pause '^paused$'
  match three-plays inspector '^whiteknight\(committed\)$'
  participant_power released white 6
  timing_dependent_power released black '[2-6]'
  match released inspector '^whiteknight\(ready\)$'
  match released inspector-power '^power2$'
  participant_power committed white 4
  timing_dependent_power committed black '[2-6]'
  match committed inspector '^whiteknight\(committed\)$'
  match committed mover-rejection '^white:unmarkedhex[.]chooseamarkeddestination[.]$'
  match committed mover-status '[·•.-]0/2queued$'

  local_players four-plays
  participant_power four-plays white 3 # bishop + pawn
  participant_power four-plays black 0 # queen + bishop
  match paused-before pause '^paused$'
  participant_power paused-before white 3
  participant_power paused-before black 0
  cmp "$out/paused-before.png" "$out/paused-after.png"
  participant_power black-third-blocked black 0
  timing_dependent_power black-third-blocked white '[46]' # pawn has landed; bishop may not have
  match black-third-blocked inspector '^blackknight\(waiting\)$'
  match black-third-blocked inspector-power '^power2$'
  match black-third-blocked idle-rejection '^black:notenoughpower[.]nothingqueued[.]$'
  participant_power black-bishop-landed black 2
  participant_power black-bishop-landed white 6
  match black-bishop-landed inspector '^blackknight\(ready\)$'
  match black-bishop-landed inspector-power '^power2$'

  match rules guide '^kingslayerfieldguide$'
  match rules guide-power '^sixpowerperside$'
  match movement guide '^howthepiecesmove$'
  match rules-closed inspector '^blackknight\(ready\)$'
  local_players flipped flipped
  local_players flipped-orders flipped
  participant_power flipped-orders white 5 flipped
  participant_power flipped-orders black 5 flipped
  # The outcome and cause are centered and return when the guide closes.
  match black-resigned outcome '^whitewins$'
  match black-resigned cause '^blackresigned[.]$'
  match shortcuts guide '^gamecontrols$'
  match shortcuts guide-mouse '^white/mouse$'
  match shortcuts guide-black '^black/localkeyboard$'
  match shortcuts guide-q '^quitthegame$'
  match shortcuts-closed outcome '^whitewins$'
  match shortcuts-closed cause '^blackresigned[.]$'

  match local-match-menu menu '^matchmenu$'
  match local-match-menu menu-mode '^local[·•.-]twoplayers/finished$'
  match switch-to-solo confirmation '^switchtosoloplay\?$'
  match blocked inspector '^whiteking\(blocked\)$'
  match blocked inspector-power '^power2$'
  assert blocked feedback 'nolegalmoves.tryanotherpiece'
  promotion_preset
  assert promotion-applied feedback 'whitepromotionpreset:knight'
  echo 'Native screenshot assertions passed: on-board countdown and route ETA, three legal movers, weighted power and landing, insufficient power and unmarked follow-up rejection, pause, guides/shortcuts, flipped orders, outcome, blocked king, and menu promotion.'
}

# The desktop web audit uses the same logical crop contracts.
if [[ "${BASH_SOURCE[0]}" = "$0" ]]; then
  native_checks "$@"
fi
