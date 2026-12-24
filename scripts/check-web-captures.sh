#!/usr/bin/env bash
# Fail-closed assertions on canvas screenshots from the headless public-input audit.
set -euo pipefail
# Reuse native logical-pixel regions. Playwright takes these with scale: 'css'.
source "$(dirname "$0")/check-native-captures.sh"
setup "$@"

match unfocused pause '^paused:focuslost$'
match unfocused refocus '^clicktheboardtorefocus[.]$'
participant_power unfocused white 6
participant_power unfocused black 6
opening
check_board selected
match selected inspector '^whitepawn\(ready\)$'
match selected inspector-power '^power1$'
match selected white-cost '^cost1$'
participant_power selected white 6
timing_dependent_power selected black '[2-6]'
preview

# This click is on a legal destination with a White pawn already selected.
# It must restore focus without firing; a second click must fire exactly once.
match refocus-click inspector '^whitepawn\(ready\)$'
match refocus-click inspector-power '^power1$'
participant_power refocus-click white 6
timing_dependent_power refocus-click black '[2-6]'
match paused-before inspector '^whitepawn\(committed\)$'
participant_power paused-before white 5
timing_dependent_power paused-before black '[2-6]'
match paused-before pause '^paused$'
cmp "$out/paused-before.png" "$out/paused-after.png"

promotion_preset
# An actual White order is still in flight under the paused sheet. Compare
# the whole frame across returns, including its position and remaining time.
participant_power match-menu white 5
match menu-rules guide '^kingslayerfieldguide$'
match menu-confirm confirmation '^startanewgame\?$'
match menu-confirm-again confirmation '^startanewgame\?$'
for frame in match-menu-held menu-rules-back menu-confirm-cancel menu-confirm-escape; do
  cmp "$out/match-menu.png" "$out/$frame.png"
done
# On returning to the board, an arrival can legitimately replace the brief
# promotion notice. The sheet itself must show the change and then close.
check_board promotion-applied
# Resume must let the frozen order finish without any additional pause key.
participant_power bot-playing white 6
# Black can be in flight or have already landed when the asynchronous CPU
# screenshot arrives. With all power free, still require a Black arrival.
bot_power="$(timing_dependent_power bot-playing black '[2-6]' report)"
if [[ "$bot_power" = 6 ]]; then
  match bot-playing feedback 'black(pawn|knight|bishop|rook|queen|king)arrivedat'
fi
assert cpu-normal cpu 'cpu:normal'
assert cpu-hard cpu 'cpu:hard'
assert cpu-easy cpu 'cpu:easy'
match rules guide '^kingslayerfieldguide$'
match rules guide-power '^sixpowerperside$'

local_players local-orders
match local-orders pause '^paused$'
participant_power local-orders white 5
participant_power local-orders black 5
cmp "$out/blur-before.png" "$out/blur-after.png"
match blur-before pause '^paused$'
match focus-before pause '^paused:focuslost$'
participant_power focus-before white 5
participant_power focus-before black 5
cmp "$out/focus-before.png" "$out/focus-after.png"

local_players minimum
check_board minimum
match minimum clock '^[0-9]{2}:[0-9]{2}$'
match too-small small-title '^moreroomneeded$'
small_text="$(text too-small small-detail)"
[[ "$small_text" = *'yourgameispaused'* && "$small_text" = *'1000x640'* ]] ||
  fail "too-small resize and pause guidance; OCR: $small_text"
match q-paused pause '^paused$'
local_players fullscreen
match fullscreen clock '^[0-9]{2}:[0-9]{2}$'
local_players density-changed-selected
match density-changed-selected inspector '^whitepawn\(ready\)$'
match density-changed-selected inspector-power '^power1$'
participant_power density-changed-selected white 6
participant_power density-changed-selected black 6
participant_power density-changed-move white 5
participant_power density-changed-move black 6
echo 'Web canvas assertions passed: on-board countdown and route ETA, available power and idle selection cost, focus-only click, movement and landing timers, frozen menu returns and resume, promotion, CPU levels/reply, rules, both sides, pause and focus, resize, Q, fullscreen, and fractional DPR.'
