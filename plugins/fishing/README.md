# Fishing

A plugin page under **Plugins → Fishing** that automates Fishing Specialist Card loops for multiple characters without memory offsets or C++ changes.

## Features

- **Multi-character dashboard**: add connected characters, start/stop all or individually, and collapse per-character settings.
- **Live bait counter**: tracks Bait (`vnum 2614`) quantity in each character's bag without looking at the game window.
- **Automatic cast & reel loop**: casts your rod, waits for a bite, reels in after a configurable human-like reaction delay, and casts again.
- **Fishing SP buffs & skills**: optionally uses Fishing Line (`1008`), Fisherman's EXP (`1007`, can be turned off at max job level), Make Bait (`967`), and Professional Bait (`1009`) based on `character.skills()` availability and cooldowns.
- **Bait management**: crafts bait proactively off cooldown and/or automatically when running out of bait (`sayi ... 2497`).
- **Safety stops**: stops immediately on map change (`c_map`) or character teleport (`tp`), and stops capturing packets while idle.

## How it works

Packet handling follows the MIT-licensed [FishBot-v2](https://github.com/hatz02/FishBot) protocol mapping using `character.packets()`, `character.inventory()`, `character.skills()`, and `character.use_skill()`:

| Packet | Meaning |
|---|---|
| `guri 6 1 <selfId> 30` | normal fish bite → reel in (`cast_id = 2`) |
| `guri 6 1 <selfId> 31` | legendary fish bite → reel in (`cast_id = 2`) |
| `guri 6 1 <selfId> 0` | fishing cycle ended → start next cast sequence |
| `say 1 <selfId> 10 fish data …` | fish result message → start next cast sequence |
| `sayi 1 <selfId> <type> 2497 …` | out of bait → craft bait (`cast_id = 3`) or wait for `sr 3` |
| `sr <castId>` / `eff 1 <selfId> 8` | skill cooldown ready / reset |
| `c_map … 1` / `tp 1 <selfId> …` | map change or teleport → stop fishing |