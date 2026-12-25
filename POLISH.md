# Gameplay checks

## What to watch in a match

- **Landings:** A slide that meets a new blocker should stop on the occupied hex. Check whether the player can tell why a queued continuation failed.
- **Interceptions:** Equal-power movers should both disappear. A stronger survivor should finish its route and retain legal follow-ups. Check both board orientations and knight landings.
- **Capture feedback:** Watch a third piece during a collision. All pieces should hold together, then resume without a backward jump. With reduced motion enabled, each side’s loss indicator should still identify its casualty.
- **Readability:** At minimum window size, check that the board clears the HUD, a king warning survives a capture, and routine arrivals leave rejection notices readable.
- **Pause:** Compare two captures with pieces in flight while paused. The pixels should match. Check that opening and closing the guide preserves a manual pause.

See [recording instructions](README.md#browser-build), [browser verification](README.md#offline-headless-browser-verification) and [native verification](README.md#verification).

## Open playtesting questions

- How often do players notice an incoming king threat early enough to escape a long slide?
- Can players predict when power returns and when a promotion will make a queued move too expensive?
- Do touch selection, rotation and backgrounding work consistently on physical Android and iOS devices? Check desktop focus changes on a normal Linux session as well.

The [earlier iteration log](https://github.com/crpier/kingslayer/blob/26afcb32524220bdb292ea465540f1ca9002d308/POLISH.md) records the original experiments and their test results.
