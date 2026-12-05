# Game data the DLL provides

What the injected DLL can tell the app about the game, and where the game keeps it.
The shapes are defined in `crates/game/src/world.rs`; the names of the offsets behind them
are in `src/game/layout/layout.def`, their values in the layouts NosVibeBOT keeps per game
version (Settings > Game layouts in the app; see [docs/LAYOUTS.md](../../docs/LAYOUTS.md)). Everything here was verified in Ghidra against the
Gameforge `NostaleClientX.exe` (2026-11) — the "Source" columns name the packet handler or
routine of the client that shows it.

## Methods

The app calls these over the pipe (`crates/link/src/api.rs`). Tools and plugins
talk to NosVibeBOT, never to the DLL.

| Method          | Params                                    | Result     | Notes |
| --------------- | ----------------------------------------- | ---------- | ----- |
| `client.ping`   | –                                         | `uptimeMs` | The DLL itself; works without a character. |
| `player.get`    | –                                         | `Player`   | The client's own character, with absolute HP/MP and its portrait. |
| `map.get`       | –                                         | `Map`      | The map the character is on, with its portals. |
| `entities.list` | `types?`: list of entity types            | `Entity[]` | Everything on the map, or only some kinds. `{"types": ["player"]}` is "all players on the map". The own character is among the players. |
| `entities.get`  | `type`, `id`                              | `Entity`   | One entity, e.g. a specific player. |
| `inventory.get` | –                                         | `Bag[]`    | What the character carries, bag by bag. See [Inventory](#inventory). |
| `skills.list`   | –                                         | `Skill[]`  | The skills the character has now, with running cooldowns. See [Skills](#skills). |
| `player.walk`   | `{x, y}`                                  | boolean    | Walks the character to a cell; `false` if the game finds no way. See [Actions](#actions). |
| `player.stop`   | –                                         | –          | Ends the walk where the character is and drops the attack it was about to make. |
| `skills.use`    | `{castId, target?: {type, id}, select?}`  | –          | Casts a skill, on `target` if given; `select` first makes it the game's target. |
| `inventory.use` | `{vnum, target?: {type, id}}`             | –          | Uses one such item from the main or etc bag; on `target` if given, which first becomes the game's target. |
| `player.pickUp` | `{id}`                                    | –          | Walks to an item lying on the map and picks it up. |
| `player.collect` | `{id}`                                   | –          | Walks to an NPC and asks for what it offers: the gathering of a collectable, a dialog otherwise. |
| `player.target` | `{type, id}`                              | –          | Makes the entity the game's target. |
| `player.rest`   | `{rest?}`                                 | –          | Sits down (`true`) or stands up (`false`); toggles without `rest`. |
| `companions.walk` | `{x, y}`                                | number     | Sends the pets and the partner to a cell; how many found a way. |
| `companions.attack` | `{type, id}`                          | number     | Orders the pets and the partner to attack an entity; how many were ordered. |
| `companions.list` | –                                       | `Companion[]` | The pets and the partner, with their skills. See [Companions](#companions). |
| `companions.useSkill` | `{companion, slot, target?: {type, id}, select?}` | – | Uses a skill of the pet (`"pet"`) or the partner (`"partner"`) by its key, 0–2. |
| `login.screen`  | –                                         | string     | Which screen the client shows: `loading`, `server_selection`, `character_selection`, `in_game`. Works without a character, like all of `login.*`. See [Login](#login). |
| `login.servers` | –                                         | `Server[]` | The servers and channels of the server selection, with how full each channel is. |
| `login.selectServer` | `{server, channel}`                  | –          | Clicks the server, then the channel: the game connects and logs in. |
| `login.characters` | –                                      | `CharacterSlot[]` | The created characters, on the character selection. |
| `login.selectCharacter` | `{slot}`                          | –          | Starts the game with the character in a slot, as a double click on it does. |
| `login.logout`  | –                                         | –          | Ends the connection; the game goes back to the server selection. |
| `friends.list`  | –                                         | `Friend[]` | The friend list. See [Friends](#friends). |
| `friends.joinMiniland` | `{id}`                             | –          | Visits a friend's miniland, as the friend list's button does. |
| `packets.configure` | `capture`, `blocked`: list of rules   | –          | What happens to the traffic from now on; replaces the previous settings. See [Packets](#packets). |
| `packets.inject` | `direction`, `text`                      | –          | Adds one packet to the traffic. |

Errors: `unavailable` (no character in the game, no such entity), `invalid_params`,
`unsupported_client` (the client build does not match its layout), `layout_missing` (no
layout was loaded yet, see `layout.load`), `unknown_method`,
`internal`.

Ids are unique per kind, not across kinds: a monster and an item can share an id, so an
entity is identified by `type` + `id`.

## Entities

Every entity carries `type` (`player`, `monster`, `npc` or `item`), `id` and `position`.
Players, monsters and NPCs also share the "body" fields below.

### Body (players, monsters, NPCs)

| Field              | Type    | Meaning | Source |
| ------------------ | ------- | ------- | ------ |
| `position`         | `{x,y}` | Cell on the map. | setters used by `in`, `mv`, `tp` |
| `direction`        | 0–7     | Where it faces, as the game sends it. | `dir`, `in` |
| `speed`            | number  | Movement speed in the game's unit. | `mv`, `cond` |
| `hp`, `mp`         | `Gauge` | `percent` always; `current`/`max` only for the own character. | `stat`, `st`, `in` |
| `level`            | number  | For monsters and NPCs: from the monster data until the game is told the real one. | `lev`, `in`, `st`; monster data |
| `heroLevel`        | number  | 0 if none. For monsters and NPCs: 0 until they have been targeted. | `lev`, `in`, `st` |

### Player

| Field          | Type            | Meaning | Source |
| -------------- | --------------- | ------- | ------ |
| `id`           | number          | Character id. | `c_info`, `in` |
| `name`         | string          | | `c_info`, `in` |
| `class`        | string          | `adventurer`, `swordsman`, `archer`, `magician`, `martial_artist`. | `c_info`, `in` |
| `title`        | `{vnum, name}`? | The title shown above the character. | `titinfo`, `in` |
| `family`       | `{id, name}`?   | The name is as shown above the character, so officers have their rank appended. | `in`, `gidx` |
| `isGm`         | boolean         | The bit the game tests before drawing the GM tag. | `in`; name-plate renderer |
| `portraitIcon` | number?         | Icon id of the portrait the game shows for the character, as itself, in its specialist or as the monster it looks like. For the own character, read from the status bar; for every other one, worked out as the routine that fills the target frame does (0x742748 in client 0.9.3.3263): from `player.kClass` (class, gender bit), `kMorph` and `kMorphIsMonster` (below). | status-bar widget; `in`, `c_mode` |
| `isResting`    | boolean         | Sits. The action-state byte of the body is 1, which the `rest` handler sets (and the game's walk refuses). | `rest` |
| `gold`         | number?         | Gold carried. Own character only, once the inventory window exists. | `gold`; inventory widget |
| `destination`  | `{x,y}`?        | The cell the walk ends on, while the character walks. Own character only. | the walking routines (below) |

The game walks in legs: `kWalk` keeps the cell the walk ends on and the end of the leg it
sent a `walk` packet for in the character's manager, and the steps left in the character's
path; the routine that runs when a leg is done starts the next one while the two cells
differ. `destination` is present while steps are left or the cells differ. `kStopWalking`
sets both cells to the one it stops on.

The map of a player is not a field of the player: every entity the DLL returns is on the
map that `map.get` describes.

### Monster

A monster an equipment option summons (such as the Dragon Demon Beast some gear calls when
defending) has -1 for its id: the server does not know it as a monster and nobody can attack
it. Such monsters are left out.

| Field   | Type   | Meaning | Source |
| ------- | ------ | ------- | ------ |
| `id`    | number | Unique among the monsters of the map. | `in` |
| `vnum`  | number | Which monster it is, in the game's monster data. | `in` |
| `name`  | string | The monster's own name if it was given one, else the name of its kind, in the game's language. | `in`; monster data |
| `race`  | number | The race number of the monster data, unchanged. | monster data |
| `icon`  | number | Its face in the icon archive, as the game picks it (see below); 0 if unknown. | `in`; monster data |
| `isBoss` | boolean | A boss: its kind has the boss bit in the monster data, or the game shows it in a boss bar. Monsters only. | monster data; `rboss` |

`isBoss` has two sources. The first number of the ETC line of the monster data is a bit mask;
bit `0x40000000` is set on exactly the bosses (Mother Cuby, Chicken King, Pirate Captain…).
The client tests it too: the `die` handler leaves a dead boss on the map instead of removing
it. The second is the boss bar of raids and time-spaces: `rboss <kind> <monster id> <hp> <max hp>`
fills one of two bars (the second when the first already shows another monster) and shows
it. The monster whose id a shown bar holds is a boss. `rboss -1 -1 0 0` does not touch the
bars, so a bar holds its id until a reset routine of the game hides it; which game events
reset it, and whether a boss bar ever names a monster from another map, was not checked on
a live client.

### NPC

A monster (all fields above) plus:

| Field       | Type    | Meaning | Source |
| ----------- | ------- | ------- | ------ |
| `ownerId`   | number? | Character id of the player a pet or partner belongs to. | `in` |
| `isPartner` | boolean | A player's partner. | `in` |
| `isPet`     | boolean | A player's pet. | `in` |

The two flags are separate bytes of the client. Which one stands for "partner" and which
for "pet" follows what the server emulator sends, and was not confirmed on a live client.
The game agrees: the routine behind the partner's skill keys only acts on companions with
`isPartner`, the one behind the pet's skill keys on companions with `isPet`.

### Item (lying on the map)

A picked up item stays in the game's list for a moment while it flies to the character, with
its id set to -1. Such items are left out: they are no longer there to pick up.

| Field         | Type    | Meaning | Source |
| ------------- | ------- | ------- | ------ |
| `id`          | number  | Unique among the items on the map. | `drop`, `in` |
| `vnum`        | number  | Which item it is, in the game's item data. | `drop`, `in` |
| `name`        | string  | In the game's language. | item data |
| `icon`        | number  | Id of its icon in the game's icon archive; the one the `inv` handler gives inventory slots. | item data |
| `quantity`    | number  | | `drop`, `in` |
| `ownerId`     | number? | Character id of the player it was dropped for. | `drop`, `in` |
| `isQuestItem` | boolean | | `drop`, `in` |

## Map

| Field             | Type   | Meaning | Source |
| ----------------- | ------ | ------- | ------ |
| `id`              | number | | `c_map` |
| `name`            | string | As the minimap shows it, in the game's language; empty if unknown. | minimap widget |
| `width`, `height` | number | Size in cells. | the scene's grid |
| `portals`         | list   | The ways out of the map, below. | `gp` |

### Portal

The game keeps the portals of the map in a global array of records, one per `gp` packet
(`gp <x> <y> <target map> <type> <id> <disabled>`), and empties it with the scene. A `gp`
whose last number is 1 does not add a portal: it removes the one with that cell and target
map. So a disabled portal is simply not in the list, and there is no "open" flag to read.

| Field       | Type          | Meaning | Source |
| ----------- | ------------- | ------- | ------ |
| `position`  | `{x,y}`       | The cell the game draws it on. | `gp` |
| `area`      | `{from, to}`  | The cells that lead through it, both corners included: `x-1..x+1` by `y-1..y+1`. For type 21 it is a band across the whole map instead (its id says along which axis). Cut off at 0. | `gp`; the routine that sends `preq` |
| `targetMap` | number?       | Id of the map behind it; absent if the server sent a negative number. | `gp` |
| `type`      | number        | The server's number for its kind, unchanged (-1 and up). The game only uses it to pick the effect it draws and whether the minimap shows it; what each number means was not verified. | `gp` |
| `id`        | number        | The server's number for the portal, unchanged. | `gp` |

**Going through a portal needs no method of its own**: `player.walk` to a cell of its
`area` is enough. The game sends `preq` by itself, from the routine that runs when the own
character's state changes (not from a click handler): when the character comes to rest
(state 0, or 10) on a cell inside the `area` of any portal, and it has moved at least one
cell since the last time it came to rest on a portal. The character has to *stop* there —
walking across the area sends nothing — and one that already stands on a portal (after
arriving through it, say) must first take a step. The game's own flag at offset 8 of
`Global::kGame` must be set as well; what it stands for was not looked into.

A second array of the same shape sits next to this one and makes the game send `wreq` the
same way; it is not exposed.

## Inventory

The game's inventory window keeps one list of slots per bag; `inventory.get` returns the
bags `equipment`, `main`, `etc`, `specialists` and `costumes` (the last two only once the
game has created their windows). Worn equipment is not a bag and is not included.

| Field   | Type     | Meaning | Source |
| ------- | -------- | ------- | ------ |
| `type`  | string   | Which bag. | the routine that picks a bag for an `inv` packet |
| `slots` | number?  | How many slots the character may use. Only `equipment`, `main` and `etc` have a limit. | `exts` |
| `items` | list     | The filled slots, in slot order. | `inv` |

Each item:

| Field      | Type   | Meaning | Source |
| ---------- | ------ | ------- | ------ |
| `slot`     | number | Position in the bag, from 0. | `inv` |
| `vnum`     | number | Which item it is, in the game's item data. | item data |
| `name`     | string | In the game's language. | item data |
| `icon`     | number | Id of its icon in the game's icon archive. | item data, via `inv` |
| `quantity` | number | 1 for equipment. | `inv` |

## Skills

`skills.list` returns the skills the game currently lists for the character (the list the
`sr` packet handler looks skills up in).

| Field      | Type        | Meaning | Source |
| ---------- | ----------- | ------- | ------ |
| `vnum`     | number      | Which skill it is, in the game's skill data. | skill data |
| `castId`   | number      | What the packets that use the skill (`u_s`, `sr`) call it. | skill data |
| `name`     | string      | In the game's language. | skill data |
| `icon`     | number      | Id of its icon in the game's icon archive. | skill bar |
| `cooldown` | `{totalMs, remainingMs}`? | Present while the skill cannot be used again yet; `remainingMs` is as of the moment of the call. | `sr`; the game's clock |

The game stores a cooldown only while it runs (its length and the time it began); a ready
skill has neither, so how long a skill *would* cool down is not known until it is used.

## Companions

`companions.list` returns the pets and the partner that follow the character, as the
game's companion manager (`TCtrlObjManagerList`) keeps them — the same ones
`companions.walk` and `companions.attack` order around.

| Field    | Type   | Meaning | Source |
| -------- | ------ | ------- | ------ |
| `id`     | number | Its id among the NPCs of the map (see [NPC](#npc)). | `in` |
| `kind`   | string | `pet` or `partner`: which of the NPC's two flags is set. | `in` |
| `skills` | list   | Its skills, below. | `petski`, `pski` |

The game keeps the skills apart from the companions: one widget with three skill keys for
the pet (`TNTPetSKillSlotWidget`, filled by `petski`) and one for the partner
(`TNTPartnerSlotWidget`, filled by `pski`). A companion lists the skills of the widget of
its kind; a character has one pet and one partner out at a time, so two companions of one
kind would list the same skills. Each skill is a [skill](#skills) with all the fields of
[Actions](#actions), plus:

| Field  | Type   | Meaning | Source |
| ------ | ------ | ------- | ------ |
| `slot` | number | The key it is on, 0–2: what `companions.useSkill` takes. | the widget's slot list |

`castable` is true for skills of category 5, the only ones the companions' keys cast;
`castId` is the skill data's own. The cooldown is stored and read the way the character's
is; the widget greys a key out the same way.

**No behaviour mode** (attack, defend, follow, stay or the like) was found for a companion.
Its manager keeps an action state byte that only the companion's own routines write (0, 1,
2 — what `kCompanionAttack` sets — and 6), and the companions' keys of the key handler are
their skill keys. The search was not exhaustive (the party frames' buttons and right-click
menu were not read), so no method sets a mode for now.

## Actions

The methods that make the character do something run the routines the game itself runs
for a click or a key (`Function::kWalk` and the ones after it in `layout.def`), on the
game's thread. The game finds the way, walks the character into range, shows what happens
and sends the packets (`walk`, `ncif`, `u_s`, `u_i`, `ptctl`, `get`, `npc_req`, `rest`); the DLL builds no packet and
writes nothing into the game's memory.

| Method | What the game does | Routine |
| ------ | ------------------ | ------- |
| `player.walk` | What a click on the ground does: drops the pending attack, finds a way, walks. Ending on a [portal](#portal) changes the map. | `kCancelAction`, `kWalk` |
| `player.stop` | Stops where the character is. | `kCancelAction`, `kStopWalking` |
| `skills.use` | What the skill's key does: reads range and target from the skill data and attacks. With `select`, first what a click on the target does (its frame appears, the server reports its HP). Without it, the attack the game prepared is pointed at `target`. | `kSelectTarget`, `kUseSkill`, `kAttack` |
| `inventory.use` | What the item's key does. The game uses it on its target if it has one, on the character otherwise; the routine takes no target of its own, so a `target` is first selected as a click does. The routine builds `u_i <entity type> <id> <bag> <slot> 0 0 ` (with a space at the end); for an item whose `item_data` byte 0x42 is set (the Amulets of Return, 2071 and 10011, among others) it does not send it but opens the game's "Use the item." box, whose Confirm sends it (client 0.9.3.3263, 0x73903c). So such an item is only used once the player confirms. | `kSelectTarget`, `kUseItem` |
| `player.pickUp` | What a click on an item does: walks within reach, then sends `get` (at once if already there, else from the routine that runs when the walk ends). The routine builds no frame of its own: it keeps its caller's return address (`[EBP+4]` of the caller's frame, at 0x9264f8) and goes on only if it lies in the game's code (0x4cd6b4); otherwise it returns false and counts the call (at 0x78f894). With EBP 0, as `call_game()` leaves it, the read faults before the check, so the DLL gives this call a caller frame whose return address is the game's (`GameCall::caller_frame`). Fails with `unavailable` when the routine returns false. | `kPickUp` |
| `player.collect` | What a click on an NPC the server gave a dialog does: walks within reach, then sends `npc_req`. For a collectable the server answers with the gathering. | `kTalkToNpc` |
| `player.target` | What a click on an entity does when it is not the target yet. | `kSelectTarget` |
| `player.rest` | What the rest key does: sends `rest` for the character and its pets and partner; the server sits them down or up and the game shows it when the `rest` packet comes back. | `kGameAction` (action 1) |
| `companions.walk` | Walks each pet and partner to the cell. | `kCompanionWalk` |
| `companions.attack` | Gives each pet and partner the entity as its target. | `kCompanionAttack` |
| `companions.useSkill` | What the skill's key (or button) of the pet's or partner's skill bar does: for every companion of that kind that the party frames show, takes its own target, else the game's, and orders it to cast the skill there (`kCompanionAttack` with the skill); a skill whose target is 2 is sent (`u_pet`) at once. With `target`, the companions of that kind first get it as their own target (`kCompanionAttack`), only for skills cast on an entity; with `select`, it becomes the game's target instead, as a click does. Fails with `unavailable` while the skill cools down: the key hands the routine a flag that is only set when no cooldown runs, and the routine does nothing without it. | `kSelectTarget`, `kCompanionAttack`, `kPetSkill` / `kPartnerSkill` |

**The game checks who calls these routines.** `kSelectTarget` compares its return address
with the bounds of the game's code; `kUseSkill`, `kUseItem` and the click handlers walk the
chain of stack frames and expect every return address on it to lie in the game or in a
system library. A call that fails does nothing and is counted by the game. All calls
therefore go through `call_game()` (`src/game/call.hpp`): the routine returns to a `ret`
instruction of the game, which returns to the DLL, and the frame chain ends before the
routine's own frame, which is how the game's check treats the bottom of a stack.

A skill carries more than the skills list above shows:

| Field      | Type    | Meaning | Source |
| ---------- | ------- | ------- | ------ |
| `range`    | number  | How far it reaches, in cells. | skill data, read by `kUseSkill` |
| `castable` | boolean | False for what the bar lists but the character cannot cast. | skill data (category 1) |
| `target`   | string? | `entity`, `self`, `self_or_entity` or `cell`. | skill data, the cases of `kUseSkill` |

A monster's `icon` is the face `kSelectTarget` gives the target frame: `8000 + look`, where
the look is what the monster is drawn with. The `in` packet can set the look; otherwise it
is the first number of the SETTING line of the monster data, which variants of a monster
share (Wooly and Happy Wooly both have look 9, so both show icon 8009). The icon archive
(`NSipData.NOS`) has no picture for about half the looks, mostly event monsters, objects
and NPCs; what the game shows for those was not checked on a live client.

An inventory item has a `kind` (`potion`, `food` or `snack`) when the item data files it
under those types: bag 1 type 5, bag 2 type 1 and bag 2 type 2. `kUseItem` reads both numbers.

Not verified on a live client: that `kCompanionAttack` alone makes a companion use its
basic attack (the game calls it from the handlers of the companions' skill keys, after
choosing the skill), and what `kCompanionWalk`'s third argument is (the game passes a
number that is 0 for a plain walk).

Not verified on a live client: `companions.list` and `companions.useSkill` as a whole. In
particular, that the slot indexes of the companions' skill widgets are the keys 0–2 (the
widgets' constructors create three slots numbered in order and `petski` renumbers them so),
that the routines act only on companions the party frames show (they compare each
companion's id with the frames' — taken to be the frames of the own pet and partner), and
what a companion's skill with target 1 (`self`) or 2 does (the routine orders the first
with the companion itself as the second target, and sends `u_pet` at once for the second,
unless a flag of the selection object at 0x38 is set, which was not looked into).

Not verified on a live client either:

- `player.collect`: that a collectable NPC has a dialog number (the click handler only talks
  to NPCs that have one and attacks the others), that the server answers its `npc_req` with
  the gathering, and that the game then sends the confirmation by itself. The DLL calls
  `kTalkToNpc` for any NPC without checking the dialog number.
- `player.rest`: the character is in the `rest` packet only while a flag of the input
  handler is set (the one the click handlers test before acting); it was taken to be set
  whenever the character is controlled normally. The game refuses to walk a sitting
  character, so `player.walk` answers `false` until it stands up.
- `destination` right after the server moves the character (`tp`): whether the stored cells
  are reset then was not looked into.
- `gold`: the setter also writes the window's label, so the number is what the window shows;
  read before the first `gold` packet it is 0.

## Login

Outside the world the game shows one of a few screens, widgets it shows and hides as it
goes (`Global::kLoginScreen`, `kCharacterSelect`, `kWorldScreen`). `login.screen` names
the one that is shown; `loading` covers the rest: the intro, the connecting screen, and
the fades between two screens, during which none is shown. None of `login.*` needs a
character.

| Screen | Shown | Source |
| ------ | ----- | ------ |
| `server_selection` | From start-up, and whenever the connection to a server ends. | TNTLoginWidget, which holds TNTNewServerSelectWidget2 |
| `character_selection` | After `clist_end`; until the fade into the world. | TCharacterSelectWidget |
| `in_game` | After the fade that follows `at`; the world. | TNaviWidget |

### Servers

`login.servers` reads the server list the login server's answer (`NsTeST`) left in the
connection object (`Global::kNetwork`): one entry per channel,
`<ip>:<port>:<load>:<server>.<channel>.<name>`, grouped here by server in the order they
came.

| Field | Type | Meaning |
| ----- | ---- | ------- |
| `id` | number | The server's number; what `login.selectServer` takes. |
| `name` | string | The server's name, as the list shows it. |
| `channels` | list | `{id, load, loadLevel}`: the channel's number; how full it is, as sent (0 is empty); and the game's grouping of it for the list's colours: 0 below 4, 1 below 12, 2 below 19, 3 from 19 on (the game's "full"). |

There is no language list: the language is fixed for the client by the launcher (a command-line
number), and the server selection only shows servers and channels.

### Characters

`login.characters` reads the records `clist` fills (`clist_start` empties them): the account
has four slots, 0–3; empty ones are left out.

| Field | Type | Meaning |
| ----- | ---- | ------- |
| `slot` | number | 0–3. |
| `name` | string | |
| `class` | string | As for a player. |
| `level`, `heroLevel` | number | |
| `mustRename` | boolean | The server wants a new name first; the game asks for it instead of starting the character. |

### Moving between the screens

| Method | What the game does | Routine |
| ------ | ------------------ | ------- |
| `login.selectServer` | What a click on the server's row and then on the channel's row does: lists the server's channels, then locks the screen and starts a short countdown, after which the widget's painter connects to the channel and logs in with the session the client already has. | `kClickServer`, `kClickChannel` |
| `login.selectCharacter` | What a click on the slot and a second click on the selected slot do: locks the screen, fades out for two seconds and sends `select <slot>`. | `kClickCharacter`, `kStartCharacter` |
| `login.logout` | Ends the connection to the server. The game's handler of a lost connection tears the world down and fades to the server selection. Does nothing on the server selection. | `kDisconnect` |

The click handlers of the server selection belong to the highlight the game moves over the
row under the mouse, and read the row from the highlight's tag. `login.selectServer` passes
them a copy of the highlight with the row put in, so nothing of the game's is written; the
selection marker shows where the real highlight last was.

`login.logout` does not run a button of the game: no button of the world was found that
leaves the server. Leaving the world for the character selection is up to the server
(`mapout`, then `clist`), and no packet of the client that asks for it was found, so there
is no method for it; log out and select the server again instead. The routine is the one
the server selection's back button runs (in one of its two modes, chosen by a flag of the
connection object that was not looked into) and the game runs when it shows the login
screen while connected.

### Notes for a relog

- Each of the three methods only starts what it does; follow it with `login.screen`. A
  method called on the wrong screen, or while its screen is locked, fails with
  `unavailable`.
- `login.selectServer`: the countdown is two frames of the widget, then the connection and
  the login; the screen stays `server_selection` until the server's `clist_end` fades it to
  `character_selection`. A channel that refuses the login ends the connection, and the
  screen stays (or comes back to) `server_selection`. How the server tells a full channel
  apart was not seen; only `load`/`loadLevel` (3 = full in the game's eyes) say it beforehand.
- `login.selectCharacter`: two seconds of fade before `select` is even sent; the screen
  stays `character_selection` (locked) until the fade into the world after `at`.
- `login.logout`: a short fade to the server selection follows; the screen is `loading`
  meanwhile.

Not verified on a live client: all of the above. In particular, whether the server lets a
client that dropped its connection log in again at once with the session it has (the
client keeps it, and the routine that connects to a channel sends it again), and whether
the server selection is filled again or needs a new `NsTeST` after `login.logout` when the
client was started by the launcher.

## Friends

`friends.list` reads the friend list's widget (`Global::kFriendList`), which `finit`
(`finit <id>|<relation>|<online>|<name> ...`) empties and refills and `finfo` updates. It
fails with `unavailable` while no character is in the game.

| Field | Type | Meaning |
| ----- | ---- | ------- |
| `id` | number | Character id. |
| `name` | string | |
| `online` | boolean | |
| `relation` | number | The second number of `finit`, unchanged; what each value means was not verified. |

`friends.joinMiniland` runs what the miniland button of a row of the friend list runs
(`kJoinMiniland`): the character dances for five seconds (`guri 2`, then `guri 5 ...`), and
when the dance is over the game sends `mjoin 1 <id>`. Whether walking cancels the dance was not
checked. The method only checks that the character is on the friend list;
whether the friend has to be online is left to the server. Not verified on a live client.

## Packets

The game and its server talk in lines of text; the first word of a line (its header) names
the kind of packet, e.g. `walk 12 34 0 11` or `stat 4200 4200 900 900 0 1024`. The DLL sees
every packet as that plain text, after the game decrypted it or before it encrypts it, by
hooking the one routine each direction passes through (`Function::kSendPacket` and
`Function::kReceivePacket` in `layout.def`).

Everything is off until `packets.configure` asks for it, and off again once the connection
to the app ends.

| Param     | Meaning |
| --------- | ------- |
| `capture` | Report every packet to the app, as `packets` events (below). |
| `blocked` | Rules `{direction, header}`. A matching packet is dropped: a `sent` one never leaves the game, a `received` one is never handled by it. It is still captured, marked `blocked`. |

`packets.inject` adds a packet: with `direction: "sent"` it goes to the server exactly as if
the game had built it; with `"received"` the game handles it as if the server had sent it
(the server knows nothing of it). It runs on the game's own thread, is not subject to the
rules, and is captured marked `injected`. It fails with `unavailable` if the game has no
connection or is too busy to take it within two seconds.

The `packets` event carries `packets` (in the order they passed) and `dropped`, the number
of earlier packets that were thrown away because more than 4096 were waiting.

| Field       | Type    | Meaning |
| ----------- | ------- | ------- |
| `seq`       | number  | Counts up for the lifetime of the DLL. |
| `time`      | number  | When it passed, Unix milliseconds. |
| `direction` | string  | `sent` (game to server) or `received` (server to game). |
| `text`      | string  | The whole packet, converted from the game's code page to UTF-8. |
| `blocked`   | boolean | Present and true if a rule dropped it. |
| `injected`  | boolean | Present and true if `packets.inject` put it there. |

Packets are what will fill the gaps listed below: the server tells the game things the game
does not keep.

## What the game client does not have

Asked for, looked for in Ghidra, and not there — so the DLL does not make it up:

- **"In combat".** The client keeps no such flag for any entity. The closest thing is an
  action-state byte whose values are not understood yet (apart from "dead").
- **Absolute HP/MP of other entities.** Entities hold percentages only. The server sends
  absolute amounts for the currently targeted entity (`st`), and the client passes them
  straight to the target widget without storing them on the entity.
- **Hero level of untargeted monsters and NPCs**, and their real level when it differs
  from the monster data: both arrive only with `st`.

## Known but not exposed yet

Verified in the same pass and ready to be added to `layout.def` and the layouts when needed:

- A player's **group id** and **gender**; an NPC's **dialog id**; a monster's **element**.

Seen while reading the inventory, not verified field by field:

- **Rarity and upgrade** of equipment (two bytes next to the quantity), and an item's
  **type and subtype** in the item data.
- The bags of **pets, partners and the warehouse**: other slot lists, chosen by the same
  routine as the five bags above.

## Images

Icons and map layouts are not read from the running game at all: the app reads them from
the game's data files (`crates/gamefiles`) of the installation the client runs from.
