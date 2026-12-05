# Macros

Macros are workflows of a player's own: walk somewhere, fight what is there, use an item,
wait for something, do it with several characters at once. They run in the NosVibeBOT app,
next to the bot or instead of it, and keep running with no UI open.

- [The Macros page](#the-macros-page)
- [Characters](#characters)
- [Steps](#steps)
- [Macros and the bot](#macros-and-the-bot)
- [Time-spaces and NPC dialogs](#time-spaces-and-npc-dialogs)
- [When a macro runs](#when-a-macro-runs)
- [Permissions and safety](#permissions-and-safety)
- [How it works](#how-it-works)

---

## The Macros page

Macros have a page of their own in the UI (**Macros** in the sidebar):

- **Macros**: a tree in the sidebar (the chevron opens and closes it) with **New macro**, to make one for one character or for two, and each macro under it.
- **The editor**: the name and description, when it starts (one line), and a **column for
  each character** the macro plays, with who plays it, what its bot does meanwhile, and its
  steps.
- **Run**: who plays each column, **Run** / **Stop**, and **Armed** for a macro with a
  trigger.
- **Activity**: the runs (with the step each character is at) and what the macros wrote;
  for the macro shown, or for all.

## Characters

A macro plays one character, or several together (on the same PC). Each is a **column** of
the editor, with:

- its name (*Character*, *Tank*, *Healer*), which the steps of the others name it by;
- **played by**: which of the player's characters plays it, remembered per macro;
- what its **bot** does meanwhile (see below), and the configs the bot plays;
- its **steps**.

The columns run **at the same time**, each on its own character. Where they have to wait for
each other, each has a **Wait for each other** step of the same name: a character that gets there waits until every other one with a step of that name
is there too (or has ended), then they all go on. Other steps about the others: **Go to a
character** (walk up to it), **Cast skill** on another character (a heal), and checks about
another character (*Tank's HP below 60%*).

An error in any column (or a **Stop the macro** step) ends the whole macro; the error says
whose it was.

## Steps

What a character does is a list of **steps**: cards done one after the other. *Walk a route* (points and portals picked on
  the live map, walked without stopping, from map to map), *Wait for map*, *On a map* (the
  steps of one map, once the character is there and its monsters came), *Fight here until
  clear* (clear for a few seconds, so that late monsters and waves are fought too), *Kill
  monsters around*, *Cast skill*, *Use item*, *Pick up items*, *Talk to NPC*, *Sit or
  stand*, *Wait* (a set time, or a random one between two), *Wait until*, *If … then … otherwise*, *Repeat*, *Repeat while*,
  *Stop the macro*, *Wait for each other*, *Go to a character*, *Bot helps with*, *Bot*
  (follow its route, start, stop, let go), *Write to the log*, *Tell me*, the time-space
  steps *Skip NPC dialogs*, *Enter time-space*, *Start time-space*, *Pull levers* and *Take
  reward and leave* (see [below](#time-spaces-and-npc-dialogs)), and for the curious *Send
  packet* and *Wait for packet*. Checks are things like *HP below 40%*, *at least 5
  monsters within 20 cells*, *fewer than 3 free slots in the main bag*, *a player within 15
  cells*, *on map 145*, *Buff is ready*.

**Walk a route** shows the map of the character playing the column, with its monsters, NPCs
and portals. A click on the ground adds a point, a click on a portal goes through it (the
route goes on on the map behind it, shown as a tab), a click on a point takes it away.

Macros are configs, like combat or routes: they are `.yaml` files in the data folder, can be
duplicated and put into sets. A route point of the
kind *Macro* runs one (of one character) when the bot gets there.

## Macros and the bot

Each character of a macro says what its bot does while the macro runs:

- **The macro moves it**: the macro moves the character, and the bot only **helps**, with
  what is switched on: **Use items** (potions, food, buffs; on by default), **Fight around**
  (attack the monsters around the character), **Pick up drops**. A bot that has something to
  do and was not running is started for the macro and stopped when it ends. The macro may
  choose the **configs** the bot plays meanwhile (combat, skills, items, drop), shown with
  what they hold; otherwise the character's own.
- **The bot keeps playing**: the bot is left as it is (playing its route, or stopped), and
  the macro runs alongside it. Meant for buffs, potions, feeding a pet, watching and
  telling.

Steps that use the bot: **Fight here until clear** (`bot.fight()`) has it fight where the
character is and pick up the drops until nothing is left, then go back to what it helps
with; **Bot helps with** (`bot.help{...}`) switches what it helps with from there on; **Bot:
follows its route** (`bot.follow_route()`), **let go** (`bot.resume()`).

Two macros that move the same character cannot run at once.

For example, a lure-and-kill loop: *Repeat forever* → *Wait until* at least 5 monsters within
20 cells → *Walk a route* (the lure) → *Fight here until clear* → *Use item* (the mount) →
*Wait 3 s* → *Walk a route* (the second part) → *Fight here until clear* → *Send packet*
`$TpSaved` → *Wait 3 s*.

## Time-spaces and NPC dialogs

A time-space run is a few steps: **Skip NPC dialogs** → **Enter time-space** (walk onto its
stone, enter, start) → an **On a map** block for each room, with what is to be done there
(*Fight here until clear*, **Pull levers**, …) and, last, *Walk a route* to its portal →
**Take reward and leave**.

- **On a map** (`map.arrive()`): holds the steps of one map. It waits until the character is
  on the map (if one is set; rooms of a time-space may share a map id, which is fine, as
  the blocks follow one another), then up to a few seconds for the room's first monsters,
  which the server brings a moment after the character came in. So no *Wait* is needed
  after a portal. A room without monsters (a lever, say) just waits those seconds.
- **Fight here until clear** ends once nothing has been left to fight or pick up for a few
  seconds (3 by default), so that monsters that come late, or in waves, are fought too.

- **Skip NPC dialogs** (`dialogs.skip()`): the dialogs that have nothing to choose (story
  lines of quests, the mentor of a time-space) stop the character until they are clicked
  away. From this step on, until the macro ends, they never show: NosVibeBOT answers them as
  clicking their one button would. Dialogs with a choice (a shop, a question) still show.
- **Enter time-space** (`timespace.enter()`): walks onto the stone (or stays on it), waits
  for the window of the time-space and enters. With *and start it*, the offer to start is
  answered whenever it comes from then on, without its box showing: on entering, or (in
  most time-spaces) when the character first steps onto the portal out of the first room.
  A route can simply walk through that portal.
- **Start time-space** (`timespace.start()`): the same answering, for a time-space entered
  some other way; it can wait for the start before going on.
- **Portals** that do not take the character at once (as the first one of a time-space
  until it is started) are walked off and onto again, a few times, by every step and
  function that goes through portals.
- **Pull levers** (`timespace.pull_levers()`): walks to the levers that are not pulled yet
  and pulls them, the nearest first, holding still while each one's bar fills; nothing
  happens where there are none.
- **Take reward and leave** (`timespace.reward()`, `timespace.leave()`): once the time-space
  is over, which is when the character steps on its last portal. That portal leads nowhere:
  the server answers with the score, and the route step that goes through it counts that
  as through. Walk onto it with a route (or *Use portal*) right before this step.

What they send, as client 0.9.3.3261 does (read from its code):

| What | The game | NosVibeBOT |
| --- | --- | --- |
| A dialog opens | the server sends `npc_req <entity type> <entity id> <dialog id>`; its button sends `<command> <entity type> <entity id>`, the command (`n_run 6 0` for the mentor) coming from `npctalk.dat` of the game files | drops `npc_req` while skipping; sends the answer of a dialog with one way through, hands the others to the game |
| Onto the stone | a walk that ends on it sends `wreq`; the server answers with the window, `rbr …` | waits for `rbr` (and sends `wreq` itself if the character already stood there) |
| Enter | the window's Enter button sends `wreq 1` | the same, then waits for the new map |
| Start | the server asks with `dlgi #rstart^… rstart …` (on entering, or when a walk ends on the first portal, which sends `preq`); Yes sends its first word | drops `dlgi` until then; sends the first word of the offer, hands any other `dlgi` to the game |
| A lever | an item on the ground ("Pull Lever (Before)" 1000, "Wooden Lever (Before)" 1053); clicking it sends `get 1 <character id> <item id>`, the server answers `delay <ms> <type> <command>` (as `delay 5000 4 #git^3368168`), and the game shows a bar for that long (the character dances), sending `guri 5 1 <character id> <percent> <type>` every second, then `guri 5 1 <character id> 100 <type>` and the command; doing anything but standing cancels it | walks there, stands a moment, sends `get` (the game's own pick-up does nothing when called from outside the game's code) and stands still while the game fills the bar; tries again if the game cancels it (`guri 5 1 <character id> -1 <type>`), and finishes it as the game does (`guri 5 1 <character id> 100 <type>`, then the command) if the game does not |
| The end | stepping on the last portal ends the time-space: the server sends `score …` and the game shows the result window | a portal step counts the score as getting through |
| The reward, leaving | the window's buttons send `rsel`, then `escape` | waits for the score (if no step saw it yet), sends `rsel`, two seconds later `escape`, then waits for the new map |

## When a macro runs

Every macro can be started by hand (**Run**), and (one of one character) from a route
point. Its **trigger** may also start it by itself:

| Trigger | Fires |
| --- | --- |
| By hand | never by itself |
| Every so often | this long after it last ended (and after arming, the first time) |
| When something holds | when all (or any) of its checks hold, at most once per *cooldown* after it last ended |
| When arriving on a map | on any map, or on one |
| When a packet comes | when a packet with that header (and text) passes |

A trigger fires only where it is **armed** (with the characters its columns say). Nothing is
armed whenever NosVibeBOT starts: nothing runs by itself until the player says so. A macro
that is already running is not started again, and an armed macro follows the changes made
to it.

## Permissions and safety

The pickers of items, skills and NPCs show icons and offer what the character has first
(its bags, its skill bar, the NPCs around it), and everything the game files know. The game
files are those of a running client, or the `NostaleData` folder set in **Settings**,
so they work without a client too.

NosVibeBOT runs as administrator, and macros may come from `.yaml` files of other players.
Players only put steps together; the app turns them into Luau and runs that in a sandbox:

- It gets the Luau language and the macro API, and nothing else: no files, no processes,
  no network, no `require`, `load`, `loadstring`, `getfenv`/`setfenv` or `debug`.
  Precompiled bytecode is never loaded, only source text.
- Its memory is limited (32 MiB), and a macro that computes for more than 3 seconds without
  waiting for anything is ended.
- Stopping a run ends it wherever it is waiting, and gives the bot back.

What a sandbox cannot stop is a macro doing harm *inside the game*. What goes beyond
playing the character is found in the steps of the macro, and is all it may do:

| Permission | Allows |
| --- | --- |
| `packets` | the *Send packet* step, and the steps that send packets of their own: *Skip NPC dialogs*, *Enter time-space*, *Start time-space*, *Pull levers* and *Take reward and leave* |

Nothing has to be declared: a macro with a *Send packet* step is seen to send packets.
The UI shows what a macro may do next to it. Reading packets (*Wait for packet*,
packet triggers) needs no permission.

## How it works

- **Model** (`crates/configs/src/macros.rs`): the macro config, steps, checks and
  triggers, and what a NosVibeBOT reports about runs. The steps-to-Luau compiler is
  `crates/macros/src/compile.rs` (`to_lua`, each step announced with `__step(n)` so the UI
  can show where a run is). The
  `test-scripts` feature lets a macro be raw Luau; only the engine's tests use it, to reach
  every function of the API.
- **Engine** (`crates/macros/src`): `sandbox.rs` makes the Luau state (mlua with
  Luau) and its limits, `api.rs` is the API the Luau of the steps calls, `ctx.rs` what it works with for one run (a
  copy of the game that is at most 150 ms old, so a check with several parts reads the game
  once), `lib.rs` the runs, the triggers and the log. Each character of a run has a Luau
  state of its own, all of them on the run's task; `sync()` meets in `ctx.rs` (`Syncs`).
  Every function that waits for the game is asynchronous, so a waiting macro holds no
  thread.
- **The bot** (`crates/bot/src`): a run *holds* the bots of the characters it moves,
  which then do what the macro directs (`Directive`: what they help with, and fighting until
  clear) instead of their route. A route point of the kind `macro` starts the macro and
  waits for it to end.
- **Packets** are captured for macros only while one waits for them or a packet trigger is
  armed.
- **UI**: the Macros page and the editor (`apps/nosvibebot/src/features/macros/`), and what
  it knows of steps and checks (`model.ts` there, over the types generated from the Rust
  ones).
- **Commands**: `run_macro`, `stop_macro`, `arm_macro`, `disarm_macro` from the UI, which
  name a macro of the library by its id; the `macros` subscription tells the armed macros,
  the runs and the log (`crates/runtime/src/runtime/host.rs`, `views.rs`).
