# Minigames

Miniland minigame automation plugin for NosVibeBOT.

## Supported minigames

- **Stone Quarry**
- **Saw Mill**
- **Shooting Range**
- **Fish Pond**

With **Auto-detect** enabled, the plugin identifies whichever supported minigame is open and switches automatically.

## Features

- **Memory-driven gameplay:** track analysis for timing games (`Stone Quarry`, `Saw Mill`, `Shooting Range`) and slot/combo reads for `Fish Pond` run through the injected DLL (`minigame.state`).
- **Resolution-independent UI control:** background keyboard input (`minigame.key`) and center-relative mouse clicks (`minigame.mouse`) handle `GAMESTART`, `Start Game`, reward collection (`Level 1`–`5`), and `Try again`.
- **Round limits & Max mode:** run a fixed number of rounds or play until production points run out (`Max`).
- **Coupons:**
  - **Use Production Coupon:** when production points drop below `100`, exits to Miniland, uses Production Coupons (matching standard and limited/event variants) until `2,000` points are restored or coupons run out, and re-enters via the visible building arrow (`kArrowWidget`).
  - **Use Reward Coupon:** optionally confirms the 2x reward coupon prompt when claiming rewards.
- **Human timing:** slows down key presses and combo thresholds in supported minigames.

## UI

- **Character tab (`Minigames`):** per-character settings, live score/HP/round progress, and a running badge (`Mark`) on the tab.
- **Plugins → Minigames:** overview table of all connected characters with live state, per-character Start/Stop, and `Stop all`.