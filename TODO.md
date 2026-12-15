# Lode Runner — Feature Parity & Polish TODO

Tracks remaining features from the original 1983 Apple II and 1984 Classic Mac versions. Not everything here necessarily needs to be built.

## Gameplay & Attract Mode
- [ ] **Attract / Demo mode:** Auto-play the 3 built-in demo levels + recorded input scripts from Mac `CODE 1` (`0x16ac–0x1bbc`) when idle on the title screen.
- [ ] **Extra Man cheat (`Ctrl-@` / `Cmd-E`):** Grant `+1` life while forfeiting high-score eligibility.
- [ ] **Spinning "GAME OVER" animation:** Optional Apple II tumbling/spinning Game Over banner (`SPINNING_GAME_OVER`) instead of a static dialog.
- [ ] **High Score improvements:**
  - [ ] Allow full player names (Classic Mac style) instead of only 3-letter Apple II initials.
  - [ ] Add **Clear High Scores** action with confirmation prompt.
- [ ] **Exact Mac audio mapping:** Audit `CODE 1` call sites to match all 8 extracted 4-voice `FTSoundRec` fanfares and 5 `SWSynthRec` SFX to their exact original Mac game events.

## Controls
- [ ] **Gamepad / Joystick support:** D-pad / stick for movement, two dedicated buttons for Dig Left / Dig Right (matching Apple II `BUTN1` / `BUTN0`).
- [ ] **Optional Apple II latched-key mode:** Toggleable classic sticky-direction keyboard mode (tap once to keep moving until another key or Space is pressed).

## Level Editor & Level Packs
- [ ] **Separate custom level pack files (`New / Open / Close`):** Support multiple 150-level `.bin` packs (each with its own high scores) while keeping the original 150 levels read-only.
- [ ] **Cut / Copy / Paste & Move Level:** Copy/paste regions or whole levels (`Cmd-X/C/V`) and relocate levels between slots (Apple II `M`).
- [ ] **Unsaved-changes prompt & Revert to Last Saved:** Confirm before discarding unsaved edits when switching levels/exiting, and allow reverting to the last saved custom version without wiping back to the 1983 original.

## Classic Mac UI
- [ ] **Interactive Classic Mac pull-down menu bar:** Clickable `Apple / File / Editor / Game / Options / Scores` menus instead of a static top status bar.
- [ ] **Classic Mac About dialog:** `"About Lode Runner..."` dialog with the `"Yowee!"` button (`DITL 320`).

## Explicitly Excluded (Won't Do)
- [x] ~~**Classic Mac Mouse Play mode (`Options -> Mouse`)**~~ — Lode Runner should never be controlled via mouse.
