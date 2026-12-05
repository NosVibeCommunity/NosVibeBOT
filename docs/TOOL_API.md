# NosVibeBOT tool API

The tool API lets programs of your own ("tools") use NosVibeBOT: list the game clients on
your machine, connect to them, read the character, the map, the monsters and the bags,
make the character walk, fight, use items and log in, and follow the packets the game
exchanges with its server.

A tool talks to the NosVibeBOT app (the runtime) over a **WebSocket**, in **JSON**. It never
talks to the game or the DLL directly; NosVibeBOT does that for it. Any language with a
WebSocket library works: Python, JavaScript, C#, Rust, AutoHotkey...

- [Connecting](#connecting)
- [Registering](#registering): who the tool is, what it may do
- [Messages](#messages): calls, responses, events, errors
- [Choosing a client](#choosing-a-client)
- [Methods](#methods)
  - [API](#api) · [Clients](#clients) · [Player](#player) · [Map](#map) ·
    [Entities](#entities) · [Inventory](#inventory) · [Skills](#skills) ·
    [Companions](#companions) · [Login](#login) · [Friends](#friends) ·
    [Packets](#packets) · [Game files](#game-files) · [Bot](#bot)
- [Subscriptions and events](#subscriptions-and-events)
- [Data types](#data-types)
- [Examples](#examples)

---

## Connecting

NosVibeBOT listens on **`ws://127.0.0.1:47800`** while it runs. Only programs on the same
machine can connect. To listen on another port, start NosVibeBOT with the environment variable
`NOSVIBEBOT_API_ADDR`, e.g. `NOSVIBEBOT_API_ADDR=127.0.0.1:50000`. Only an address of this
machine is accepted: NosVibeBOT refuses to start with one that other machines can reach.

Any path works (`ws://127.0.0.1:47800/` is fine). A connection can do nothing with the
game until the tool [registered](#registering) and the player allowed it.

**Web pages.** A browser sends the address of the page in the `Origin` header. NosVibeBOT
lets in pages served from this machine only (`http://localhost:…`, `http://127.0.0.1:…`)
and refuses every other website with `403`, so that a page you happen to visit cannot
drive your game. Programs send no `Origin` and may always connect.

A page shown inside NosVibeBOT's own window (see [`ui`](#registering) and
[EMBEDDING.md](EMBEDDING.md)) is refused, whatever its address: its process is part of
NosVibeBOT's window, not a tool. Such a page talks to the program that serves it.

Right after connecting, NosVibeBOT sends a welcome:

```json
{ "type": "welcome", "app": "0.1.0", "api": 2 }
```

`api` is the version of this document. It goes up only when something changes in a way
that breaks existing tools; new methods, new fields and new error codes may be added
at any time, so ignore fields you do not know.

Version 2 added [registering](#registering): a tool written for version 1 connects as
before, and is answered `unregistered` until it registers.

Several tools may be connected at once, and NosVibeBOT's own UI and bots keep
working next to them. When a tool disconnects, its subscriptions end.

---

## Registering

NosVibeBOT runs as administrator and plays your account. A tool is let use it only after
**you** allowed that tool, for the things it asked for and no more.

The first call of a connection is `tool.register`:

```json
{ "id": 1, "method": "tool.register", "params": {
  "id": "drop-counter", "name": "Drop counter", "version": "1.2.0",
  "permissions": ["game.read", "packets.read"]
} }
```

| Param         | Required | Meaning |
| ------------- | -------- | ------- |
| `id`          | yes      | The tool's id: small letters, digits and dashes, starting with a letter, 64 characters at most. What the player allowed is kept under it. |
| `name`        | yes      | What the player is shown: one line, 64 characters at most. |
| `version`     | no       | The tool's own version: one line, 32 characters at most. |
| `permissions` | no       | What it wants to do (see below). Ask for what the tool uses and no more: the player sees the list, and allows all of it or none. |
| `token`       | no       | The token an earlier `tool.register` answered. |
| `ui`          | no       | A page of the tool's own, shown in NosVibeBOT's window under External tools: `http://127.0.0.1:<port>/…`, served by the process that registers. Needs the permission `ui.embed`. See [EMBEDDING.md](EMBEDDING.md). |

**The first time**, NosVibeBOT asks the player in its window. The question shows the name
and the permissions the tool sent, and what Windows says about the process that asks: its
program file and its process id. The call waits for the answer, for up to two minutes.
If the player allows it, the answer carries a token:

```json
{ "type": "response", "id": 1, "result": {
  "permissions": ["game.read", "packets.read"],
  "token": "5f2b0c9d7a1e4f38b6c2d9e0a4f1b7c35f2b0c9d7a1e4f38b6c2d9e0a4f1b7c3"
} }
```

**Keep the token** (in a file next to the tool, say) and send it as `token` the next
time. NosVibeBOT tells it once, and keeps only a hash of it. With the token, the tool is
let in without a question, as long as

- it is the same program file as when it was allowed (NosVibeBOT compares the file's
  contents: an updated tool asks again), and
- it asks for permissions it was allowed, or fewer. The connection gets the ones it asked
  for.

Otherwise the player is asked again, and is told why. A new answer replaces the old one:
the old token stops working, and connections that used it are closed (see below).

The call fails with **`denied`** if the player says no, does not answer in time, or cannot
be asked. After a no, the same program is refused without a question for a minute,
whatever id it asks as: do not ask in a loop. Only one connection at a time may ask as one
id. The question needs NosVibeBOT's window open, so a tool cannot be allowed for the first
time while NosVibeBOT runs without one (`--headless`) or sits closed in the tray: open the
window and start the tool again. A question that shows when the window is closed waits for
it, within the two minutes. Once allowed, the token works without the window.

The player sees the allowed tools under **Plugins → External tools**, and can take back
what a tool was allowed at any time. Its connections are closed at that moment, and what
was on its way to them is thrown away. A call that was already being carried out still
finishes (a walk the character started goes on, say), but its answer is not sent.

The same happens to the connections of a tool when the player allows it anew (because
it asked for more, or is another program by now): those connections were let in with
what no longer stands. Connect again with the new token.

For a script, the program Windows names is the interpreter (`python.exe`, `node.exe`),
and for a web page it is the browser. The token then tells the tools of one interpreter
apart, so keep it where other programs do not read it.

### Permissions

| Permission       | Allows |
| ---------------- | ------ |
| `game.read`      | Reading the character, the map, the entities, the bags, the skills, the companions, the friends and the game's files (names and icons). `game.get`, the `game` of a `ClientInfo`, and the topic `entities`. |
| `game.act`       | Playing the character: walking, fighting, using items and skills, picking up, ordering the companions, visiting a miniland. |
| `packets.read`   | The topic `packets`: everything the game and its server say to each other, the chat and whispers among it. |
| `packets.send`   | `packets.send`: saying anything to the server in the character's name, or to the game in the server's. |
| `packets.block`  | `packets.blocked` and `packets.block`, and `blockedPackets` of a `ClientInfo`: which packets are dropped. |
| `login`          | The login screens: reading the servers and the characters of the account, choosing them, and logging out. |
| `bot.read`       | `bot.get`, the topic `bot`, and `botRunning` of a `ClientInfo`: what NosVibeBOT's bot does and which configs the character plays. |
| `bot.control`    | `bot.start` and `bot.stop`. |
| `clients.inject` | `clients.inject`: loading NosVibeBOT's DLL into a game client. |
| `ui.embed`       | Showing the page named by `ui` inside NosVibeBOT's window ([EMBEDDING.md](EMBEDDING.md)). The page gets NosVibeBOT's theme and nothing else: no method, no data. |

A registered tool needs no permission to list the game clients (`clients.list`,
`clients.get`, `clients.ping`, the topic `clients`): which clients run, and whether
NosVibeBOT is connected to them. What else a `ClientInfo` tells is there only with the
permission for it: `game` with `game.read`, `botRunning` with `bot.read`,
`blockedPackets` with `packets.block`. A call for something the tool was not allowed
fails with `forbidden`; the message names the permission.

There is no permission for files, programs or anything else outside the game, and there
never will be: no method takes a path or a command.

### What this is, and what it is not

Registering means that a program does not use your game behind your back, and that a
tool which only reads cannot send packets. It is not a wall against malware: a
program that already runs as you on your machine can do you harm without NosVibeBOT. Allow
the tools you would run anyway, from people you trust. See
[SECURITY_MODEL.md](SECURITY_MODEL.md).

---

## Messages

Every message is one WebSocket **text** frame holding one JSON object. Messages are at
most 1 MiB.

### Calls

A tool asks for something with a call:

```json
{ "id": 1, "method": "player.get", "params": { "client": 4812 } }
```

| Field    | Required | Meaning |
| -------- | -------- | ------- |
| `id`     | no       | Anything (a number, a string, an object). It comes back in the response, so you can tell the responses apart. |
| `method` | yes      | Which method, e.g. `player.walk`. Case matters. |
| `params` | no       | An object with the method's params. Leave it out, or send `{}`, for methods without params. |

### Responses

Every call is answered by exactly one response with the same `id`, holding either
`result` or `error`:

```json
{ "type": "response", "id": 1, "result": { "id": 4211, "name": "Ninja", "...": "..." } }
```

```json
{ "type": "response", "id": 2, "error": { "code": "unavailable", "message": "no character is in the game" } }
```

A method that only does something answers `"result": null`.

**Calls run side by side.** A tool may send many calls without waiting, and the answers
can come back in another order than the calls: a quick `player.get` does not wait
behind a slow `clients.inject`. Use `id` to match them up.

A call that the DLL does not answer within 5 seconds fails with `timeout`.

### Events

After a [`subscribe`](#subscriptions-and-events), NosVibeBOT also sends events on its own:

```json
{
  "type": "event",
  "subscription": 7,
  "topic": "packets",
  "client": "4812-133820019991230000",
  "data": { "seq": 1022, "time": 1763560000123, "direction": "received", "text": "stat 4200 4200 900 900 0 1024" }
}
```

| Field          | Meaning |
| -------------- | ------- |
| `subscription` | The id `subscribe` returned. |
| `topic`        | `packets`, `entities`, `clients` or `bot`. |
| `client`       | The client it is about; absent for `clients`. |
| `data`         | Depends on the topic; see [Subscriptions and events](#subscriptions-and-events). |
| `lost`         | Present when events were thrown away before this one (see below): how many. |

**Read fast enough.** NosVibeBOT keeps up to 8192 messages waiting for each tool. If a tool
does not read them in time, new events are thrown away (never responses), and the next
event that gets through carries `lost`. A busy map can produce hundreds of packets a
second, so read the socket on its own thread or task, and subscribe only to what you
need (packets can be filtered by header).

### Errors

| `code`               | Meaning |
| -------------------- | ------- |
| `parse_error`        | The message is not JSON, or not a call. `id` is `null` in the response. |
| `too_large`          | The message is larger than 1 MiB. |
| `unknown_method`     | There is no such method. `api.methods` lists them. |
| `unregistered`       | The connection did not [register](#registering). Call `tool.register`. (A connection whose tool the player removes is closed instead.) |
| `forbidden`          | The tool was not allowed the permission this takes. The message names it. |
| `denied`             | `tool.register`: the player did not allow the tool, or could not be asked. |
| `invalid_params`     | A param is missing or has the wrong type. The message says which. |
| `no_client`          | There is no such game client, or none is running. |
| `not_connected`      | The game client is not connected to NosVibeBOT (call `clients.inject`), or its connection ended. |
| `unavailable`        | The game cannot do it now: no character is in the game yet, the entity is not on the map, the skill cools down, the wrong login screen is shown... |
| `unsupported_client` | The layout NosVibeBOT has for this build of the game client does not match it (the game was updated). |
| `layout_missing`     | NosVibeBOT has no layout for this client: there is no file in the `layouts` folder of its data folder. |
| `timeout`            | The game did not answer in time. |
| `failed`             | Something else went wrong; the message says what. |
| `internal`           | A bug in NosVibeBOT. |

---

## Choosing a client

Every method about a game client takes a **`client`** param, either

- the client's **id**, a string such as `"4812-133820019991230000"`, as `clients.list`
  gives it. It stays the same for as long as the game process runs. Or
- the **process id** of the game, a number such as `4812`. The task manager shows it.

`client` may be left out when there is **only one** client to choose from: the only
client running, or, for methods that need the DLL, the only **connected** one. With
several clients and no `client`, the call fails with `invalid_params`.

A client is **connected** once NosVibeBOT's DLL is loaded into it (its `status` is
`connected`). Reading the character and acting in the game need a connected client;
`clients.inject` connects one. The methods that need it are marked *connected* below.
The others work with any running client.

---

## Methods

In the tables, `?` marks an optional param. Data types such as `Player` are described
under [Data types](#data-types). Every method below except those in [API](#api) and
`clients.list` also takes `client`, which is not repeated in the tables.

Each section says which [permission](#permissions) its methods take. The methods of
[API](#api) work on any connection; all others need a registered one.

### API

| Method          | Params | Result |
| --------------- | ------ | ------ |
| `api.version`   | –      | `{ "app": "0.1.0", "api": 2 }` |
| `api.methods`   | –      | The names of all methods, sorted. |
| `tool.register` | `id`, `name`, `version?`, `permissions?`, `token?` | `{ "permissions": [...], "token"? }`: see [Registering](#registering). |

### Clients

`clients.inject` takes the permission `clients.inject`, `game.get` takes `game.read`; the
others take none. What a `ClientInfo` shows depends on the tool's permissions (see
[Permissions](#permissions)).

| Method           | Params | Result | |
| ---------------- | ------ | ------ | - |
| `clients.list`   | –      | `ClientInfo[]` | Every game client running on this machine. |
| `clients.get`    | –      | `ClientInfo` | One client. |
| `clients.inject` | –      | `ClientInfo` | Connects a client: loads the DLL into the game and waits until it is connected (up to ten seconds). Does nothing for a client that is connected already. Fails with `failed` and the reason if the DLL could not be loaded, and always for a client whose `integrity` is not `official`: only the player can take that risk, in NosVibeBOT's window. |
| `clients.ping`   | –      | `{ "pipeMicros": 180, "uptimeMs": 3600000 }` | *Connected.* Round trip between NosVibeBOT and the DLL, and how long the DLL has been running in the game. |
| `game.get`       | –      | `GameState` or `null` | The character and the map, as NosVibeBOT last saw them; `null` while no character is in the game. Refreshed every second for connected clients and every two seconds for the others: it works **without** connecting. For fresh data use `player.get` and `map.get`. |

### Player

The client's own character. All *connected*. `player.get` takes `game.read`, the others
`game.act`.

| Method           | Params | Result | |
| ---------------- | ------ | ------ | - |
| `player.get`     | – | `Player` | The character, with absolute HP and MP, gold, and where it walks to. Fails with `unavailable` while no character is in the game. |
| `player.walk`    | `x`, `y` | boolean | Walks to a cell, as a click on the ground does: the game finds the way. `false` if it found none (or the character sits). Returns at once; the walk takes its time. Walking onto a portal goes through it. |
| `player.stop`    | – | `null` | Stops walking, and drops the attack the character was about to make. |
| `player.pickUp`  | `id` | `null` | Picks up an item lying on the map (its entity `id`), as a click on it does: walks there first. `unavailable` if the item is not there. |
| `player.collect` | `id` | `null` | Walks to an NPC (its entity `id`) and asks for what it offers, as a click on it does: a dialog, or the gathering of a collectable such as a plant. |
| `player.target`  | `type`, `id` | `null` | Makes an entity the game's target, as a click on it does. |
| `player.rest`    | `rest?` | `null` | Sits down (`true`) or stands up (`false`); toggles without `rest`. |

```json
{ "id": 3, "method": "player.walk", "params": { "x": 54, "y": 120 } }
```

### Map

Takes `game.read`.

| Method    | Params | Result | |
| --------- | ------ | ------ | - |
| `map.get` | – | `Map` | *Connected.* The map the character is on, with its portals. |

### Entities

Everything on the character's map: players (the own character among them), monsters,
NPCs and items lying on the ground. All *connected*, and all take `game.read`.

Ids are unique **per type** only: a monster and an item can share an id. So an entity
is named by `type` and `id` together.

| Method              | Params | Result | |
| ------------------- | ------ | ------ | - |
| `entities.list`     | `types?` | `Entity[]` | Everything on the map, or only the listed types, e.g. `{"types": ["monster", "npc"]}`. |
| `entities.players`  | – | `Entity[]` | The players; same as `entities.list` with `["player"]`. |
| `entities.monsters` | – | `Entity[]` | The monsters. |
| `entities.npcs`     | – | `Entity[]` | The NPCs, pets and partners among them. |
| `entities.items`    | – | `Entity[]` | The items lying on the map. |
| `entities.get`      | `type`, `id` | `Entity` | One entity; `unavailable` if it is not on the map. |

To follow the map as it changes instead of asking again and again, subscribe to
[`entities`](#topic-entities).

### Inventory

All *connected*. `inventory.get` takes `game.read`, `inventory.use` takes `game.act`.

| Method          | Params | Result | |
| --------------- | ------ | ------ | - |
| `inventory.get` | – | `Bag[]` | What the character carries, bag by bag. |
| `inventory.use` | `vnum`, `target?` | `null` | Uses one item of this vnum from the main or etc bag, as its key does. With `target` (`{ "type": "monster", "id": 2310 }`), that entity first becomes the game's target, and the game uses the item on it. For an item the game asks about first ("Use the item.", as for an Amulet of Return), this only opens that box. |

### Skills

All *connected*. `skills.list` takes `game.read`, `skills.use` takes `game.act`.

| Method        | Params | Result | |
| ------------- | ------ | ------ | - |
| `skills.list` | – | `Skill[]` | The skills the character has now, with the cooldowns that run. |
| `skills.use`  | `castId`, `target?`, `select?` | `null` | Casts a skill, as its key does; the game walks into range first. `target` is `{type, id}`; without it, the game's own target (or the character). With `"select": true`, the target first becomes the game's target, as a click does (its frame shows and the server reports its HP). |

```json
{ "id": 9, "method": "skills.use", "params": { "castId": 0, "target": { "type": "monster", "id": 2310 }, "select": true } }
```

### Companions

The pets and the partner that follow the character. All *connected*. `companions.list`
takes `game.read`, the others `game.act`.

| Method                | Params | Result | |
| --------------------- | ------ | ------ | - |
| `companions.list`     | – | `Companion[]` | The pets and the partner, with their skills. |
| `companions.walk`     | `x`, `y` | number | Sends them all to a cell; how many found a way. |
| `companions.attack`   | `type`, `id` | number | Orders them all to attack an entity; how many were ordered. |
| `companions.useSkill` | `companion`, `slot`, `target?`, `select?` | `null` | Uses a skill of the pet (`"pet"`) or the partner (`"partner"`) by its key `slot`, 0–2. `target` and `select` as for `skills.use`. `unavailable` while the skill cools down. |

### Login

The screens outside the world. They work **without** a character in the game, but need a
connected client. Each method only **starts** what it does; follow it with
`login.screen` until the screen you wait for shows. All take the permission `login`.

| Method                  | Params | Result | |
| ----------------------- | ------ | ------ | - |
| `login.screen`          | – | string | `loading`, `server_selection`, `character_selection` or `in_game`. `loading` also covers the fades between screens. |
| `login.servers`         | – | `Server[]` | The servers and channels of the server selection, with how full each channel is. Empty until the login server has sent them. |
| `login.selectServer`    | `server`, `channel` | `null` | Clicks the server, then the channel: the game connects and logs in. `unavailable` unless the server selection shows that channel. |
| `login.characters`      | – | `CharacterSlot[]` | The characters of the account, on the character selection. |
| `login.selectCharacter` | `slot` | `null` | Starts the game with the character in a slot (0–3). |
| `login.logout`          | – | `null` | Leaves the server; the game goes back to the server selection. The game has no way back to the character selection only: log out and select the server again. |

A relog, step by step: `login.logout` → wait for `server_selection` → `login.selectServer`
→ wait for `character_selection` → `login.selectCharacter` → wait for `in_game`.

### Friends

All *connected*. `friends.list` takes `game.read`, `friends.joinMiniland` takes `game.act`.

| Method                 | Params | Result | |
| ---------------------- | ------ | ------ | - |
| `friends.list`         | – | `Friend[]` | The friend list. |
| `friends.joinMiniland` | `id` | `null` | Visits a friend's miniland, as the friend list's button does: the character dances for five seconds, then the game asks to join. |

### Packets

The game and its server talk in lines of text; the first word (the **header**) names
the kind of packet: `walk 54 120 0 11`, `stat 4200 4200 900 900 0 1024`... To receive
packets, subscribe to [`packets`](#topic-packets). All *connected*. `packets.send` takes
the permission `packets.send`, the other two `packets.block`.

| Method            | Params | Result | |
| ----------------- | ------ | ------ | - |
| `packets.send`    | `direction`, `text` | `null` | Adds a packet to the traffic. `"sent"`: it goes to the server exactly as if the game had sent it. `"received"`: the game handles it as if the server had sent it; the server knows nothing of it. `unavailable` if the game has no connection. |
| `packets.blocked` | – | `PacketRule[]` | The packets NosVibeBOT drops for this client now. |
| `packets.block`   | `rules` | `null` | Replaces those rules. A `sent` packet that matches never leaves the game; a `received` one is never handled by it. `[]` drops nothing. |

`packets.block` replaces the rules of the character's Packets config too, and those come
back, next to the rules of `packets.block`, when the config or the loadout is changed in
the UI. Plugins drop packets by lists of their own, which these two methods neither show
nor change. Prefer the UI for rules that should last.

```json
{ "id": 4, "method": "packets.send", "params": { "direction": "sent", "text": "say Hello" } }
{ "id": 5, "method": "packets.block", "params": { "rules": [ { "direction": "received", "header": "spk" } ] } }
```

Prefer the methods above to packets: they act through the game itself, which shows what
happens and keeps its own state right. A packet the game did not build can confuse it, and
the server may notice it.

### Game files

Read from the data files of the game installation the client runs from; any running
client will do, connected or not. Both take `game.read`. They answer names and pictures
of the game by number; neither takes a path.

| Method           | Params | Result | |
| ---------------- | ------ | ------ | - |
| `catalog.search` | `kind`, `query` | `CatalogEntry[]` | Every kind of monster (`"kind": "monster"`), item (`"item"`) or skill (`"skill"`) the game knows whose name contains `query` (ignoring case), or whose vnum it is; closest first, 50 at most. Names are in the language the client runs in. The first search of a language takes a moment. |
| `images.get`     | `kind`, `id` | `{ "png": "<base64>" }` | An icon (`"kind": "icon"`, the `icon` of items, skills, monsters...) or the layout of a map (`"kind": "map"`, one pixel per cell, walkable cells opaque) as a base64 PNG; `png` is `null` if the game has none. |

```json
{ "id": 6, "method": "catalog.search", "params": { "kind": "monster", "query": "fox" } }
```

### Bot

NosVibeBOT's own bot: what it plays is set up in the UI; tools can start it, stop
it and watch it. All *connected*. `bot.get` takes `bot.read`, the other two `bot.control`.

| Method      | Params | Result | |
| ----------- | ------ | ------ | - |
| `bot.get`   | – | `{ "loadout": Loadout, "status": BotStatus }` | What the bot does, and which configs the character plays. |
| `bot.start` | – | `null` | Starts it. `failed` if it runs already. |
| `bot.stop`  | – | boolean | Stops it, and the character with it; `false` if it was not running. |

---

## Subscriptions and events

| Method          | Params | Result | |
| --------------- | ------ | ------ | - |
| `subscribe`     | `topic`, `client?`, filters | `{ "subscription": 7 }` | Starts receiving events. |
| `unsubscribe`   | `subscription` | boolean | Stops one; `false` if this connection has no such subscription. |
| `subscriptions` | – | `[{ "subscription", "topic", "client" }]` | This connection's subscriptions. |

A topic takes a permission, as the methods do: `packets` takes `packets.read`,
`entities` takes `game.read`, `bot` takes `bot.read`, and `clients` none.

Without `client`, a subscription covers **every** client, including clients that start or
connect later. A tool may hold any number of subscriptions, even several of one topic
(with different filters, say); each event comes once per matching subscription. All of
them end when the tool disconnects, or when the player takes back what it was allowed.

Subscribing costs nothing until there is something to send, but packets and entities
make the game client do work while somebody listens. Unsubscribe from what you no longer
need.

### Topic `packets`

```json
{ "id": 10, "method": "subscribe", "params": { "topic": "packets", "client": 4812, "direction": "received", "headers": ["su", "st", "drop"] } }
```

| Filter      | Meaning |
| ----------- | ------- |
| `direction` | `"sent"` or `"received"` only; both when absent. |
| `headers`   | Only packets whose first word is one of these; all when absent. Case matters. |

One event per packet, in the order the packets passed; `data` is a `Packet`:

```json
{ "type": "event", "subscription": 11, "topic": "packets", "client": "4812-1338...",
  "data": { "seq": 5120, "time": 1763560000123, "direction": "received", "text": "drop 2072 91238 54 120 3 0 -1" } }
```

`seq` counts up by one for every packet of the client (across all headers and directions),
so a gap in it means packets were lost. That happens when the game produced more than
4096 packets before NosVibeBOT could read them, or when the tool read too slowly (then the
event also carries `lost`).

Packets that a rule of `packets.block` dropped arrive too, with `"blocked": true`;
packets of `packets.send` with `"injected": true`.

### Topic `entities`

```json
{ "id": 12, "method": "subscribe", "params": { "topic": "entities", "client": 4812 } }
```

NosVibeBOT looks at the client's map five times a second. The first event holds everything
on it; the next ones only what changed:

```json
{ "...": "...", "topic": "entities", "data": { "kind": "all", "entities": [ { "type": "monster", "id": 2310, "...": "..." } ] } }
```

```json
{ "...": "...", "topic": "entities", "data": {
  "kind": "changes",
  "updated": [ { "type": "item", "id": 91238, "vnum": 2072, "...": "..." } ],
  "moved":   [ { "type": "monster", "id": 2310, "x": 55, "y": 118, "direction": 2 } ],
  "removed": [ { "type": "monster", "id": 2299 } ]
} }
```

| Field     | Meaning |
| --------- | ------- |
| `updated` | Entities that appeared, or changed in some way other than moving (HP, say): in full. Absent if none. |
| `moved`   | Entities that only went to another cell: `type`, `id`, the new `x` and `y`, and `direction` (absent for items). Absent if none. |
| `removed` | Entities no longer on the map: `type` and `id`. Absent if none. |

Keep a table of entities by `type` + `id`: replace it on `all`, then apply `updated`
(insert or replace), `moved` (set the position) and `removed` (delete). Another `all` can
come at any time, for instance when another tool or the UI starts watching:
replace the table again. On a map change, everything of the old map is `removed` and the
new map's entities come as `updated`.

### Topic `clients`

```json
{ "id": 13, "method": "subscribe", "params": { "topic": "clients" } }
```

`data` is the whole `ClientInfo[]` list. The first event comes right away; then one
whenever anything in the list changes: a client starts, stops, connects, logs in, or its
character's HP, position or map changes (checked about once a second). Takes no
`client`.

### Topic `bot`

```json
{ "id": 14, "method": "subscribe", "params": { "topic": "bot", "client": 4812 } }
```

`data` is a `BotStatus`, sent whenever what the bot does changes:

```json
{ "...": "...", "topic": "bot", "data": { "running": true, "activity": "Fighting Fox" } }
```

---

## Data types

Field names are camelCase. A field marked `?` may be absent. Numbers are whole numbers
unless said otherwise. Strings coming from the game (names) are in the language the game
runs in.

### ClientInfo

A game client running on this machine.

| Field            | Type | Meaning |
| ---------------- | ---- | ------- |
| `id`             | string | Its id, for `client`. |
| `pid`            | number | Process id of the game. |
| `title`          | string | The game window's caption. |
| `status`         | string | `ready` (not connected), `injecting` (being connected) or `connected`. |
| `error`          | string? | Why the last `clients.inject` failed. |
| `game`           | `GameState`? | The character and map, while a character is in the game. Only with `game.read`. |
| `botRunning`     | boolean? | `true` while NosVibeBOT's bot plays it. Only with `bot.read`. |
| `blockedPackets` | `PacketRule[]`? | What NosVibeBOT drops for it. Only with `packets.block`. |
| `layout`         | object | `gameVersion` (the executable's version), `layoutVersion` (the game version of the layout NosVibeBOT reads it with), `exact` (made for this very version) and `problem` (why it does not work). |
| `integrity`      | string | `official` (its `NostaleClientX.exe` and `EWSF.EWS` are those of Gameforge's patchlist), `modified` (they are not: a private server's client, say, or one not updated yet) or `unchecked` (the patchlist could not be had yet). NosVibeBOT reads only an `official` client by itself. |

### GameState

| Field    | Type |
| -------- | ---- |
| `player` | `Player` |
| `map`    | `Map` |

### Entity

An object with `type` (`"player"`, `"monster"`, `"npc"` or `"item"`) and the fields of
that type below.

### Player

| Field           | Type | Meaning |
| --------------- | ---- | ------- |
| `type`          | `"player"` | In entity lists only. |
| `id`            | number | Character id, unique per server. |
| `name`          | string | |
| `class`         | string | `adventurer`, `swordsman`, `archer`, `magician`, `martial_artist`, or `unknown`. |
| `level`         | number | |
| `heroLevel`     | number | 0 without hero levels. |
| `hp`, `mp`      | `Gauge` | Absolute amounts for the own character only. |
| `position`      | `Position` | |
| `direction`     | number | Where it faces, 0–7. |
| `speed`         | number | Movement speed, in the game's unit. |
| `title`         | `{vnum, name}`? | The title shown above the character. |
| `family`        | `{id, name}`? | |
| `isGm`          | boolean | Shown as a game master. |
| `portraitIcon`  | number? | The icon of its portrait, as the game shows it: as itself, in its specialist, or as the monster it looks like (for `images.get`). |
| `isResting`     | boolean | Sits. |
| `gold`          | number? | Own character: the gold it carries. |
| `destination`   | `Position`? | Own character, while it walks: where to. |

### Monster

| Field       | Type | Meaning |
| ----------- | ---- | ------- |
| `type`      | `"monster"` | |
| `id`        | number | Unique among the monsters of the map. |
| `vnum`      | number | Which monster it is. |
| `name`      | string | |
| `level`     | number | |
| `heroLevel` | number | 0 until the monster has been targeted. |
| `race`      | number | The race number of the game's monster data. |
| `icon`      | number | Its face (for `images.get`); 0 if none. |
| `isBoss`    | boolean | The game marks it as a boss, or shows it in a boss bar. |
| `hp`, `mp`  | `Gauge` | Percent only. |
| `position`, `direction`, `speed` | | As for a player. |

The game client keeps no "in fight" flag and no absolute HP of monsters; follow packets
(`su`, `st`) for those.

### Npc

A monster's fields (with `"type": "npc"`, no `isBoss`), plus:

| Field       | Type | Meaning |
| ----------- | ---- | ------- |
| `ownerId`   | number? | For a pet or partner: the character it belongs to. |
| `isPartner` | boolean | |
| `isPet`     | boolean | |

### Item (lying on the map)

| Field         | Type | Meaning |
| ------------- | ---- | ------- |
| `type`        | `"item"` | |
| `id`          | number | Unique among the items on the map; for `player.pickUp`. |
| `vnum`        | number | Which item it is. |
| `name`        | string | |
| `icon`        | number | |
| `quantity`    | number | |
| `ownerId`     | number? | The character it was dropped for; others cannot pick it up for a while. |
| `isQuestItem` | boolean | |
| `position`    | `Position` | |

### Gauge

| Field     | Type | Meaning |
| --------- | ---- | ------- |
| `percent` | number | 0–100. |
| `current` | number? | Own character only. |
| `max`     | number? | Own character only. |

### Position

`{ "x": 54, "y": 120 }`: a cell of the map, from the top left corner.

### Map

| Field     | Type | Meaning |
| --------- | ---- | ------- |
| `id`      | number | |
| `name`    | string | Empty if unknown. |
| `width`, `height` | number | In cells. |
| `portals` | `Portal[]` | The ways out of the map. |

### Portal

| Field       | Type | Meaning |
| ----------- | ---- | ------- |
| `position`  | `Position` | Where the game draws it. |
| `area`      | `{from, to}` | The cells (both corners included) that lead through it: walk onto one and stop there. |
| `targetMap` | number? | The map behind it. |
| `type`      | number | The server's number for its kind. |
| `id`        | number | The server's number for it. |

### Bag

| Field   | Type | Meaning |
| ------- | ---- | ------- |
| `type`  | string | `equipment`, `main`, `etc`, `specialists` or `costumes`. Worn equipment is not a bag. |
| `slots` | number? | How many slots may be used (first three bags only). |
| `items` | `InventoryItem[]` | The filled slots, in slot order. |

### InventoryItem

| Field      | Type | Meaning |
| ---------- | ---- | ------- |
| `slot`     | number | Position in the bag, from 0. |
| `vnum`     | number | |
| `name`     | string | |
| `icon`     | number | |
| `quantity` | number | |
| `kind`     | string? | `potion`, `food` or `snack` for the items that restore HP or MP. |

### Skill

| Field      | Type | Meaning |
| ---------- | ---- | ------- |
| `vnum`     | number | Which skill it is. |
| `castId`   | number | What `skills.use` takes. |
| `name`     | string | |
| `icon`     | number | |
| `range`    | number | In cells. |
| `castable` | boolean | `false` for passive skills and the like. |
| `target`   | string? | `entity`, `self`, `self_or_entity` or `cell`. |
| `cooldown` | `{totalMs, remainingMs}`? | Present while it cannot be used again yet; `remainingMs` as of the call. |

### Companion

| Field    | Type | Meaning |
| -------- | ---- | ------- |
| `id`     | number | Its id among the NPCs of the map. |
| `kind`   | string | `pet` or `partner`. |
| `skills` | list | `Skill` fields plus `slot`, the key 0–2 for `companions.useSkill`. |

### Server, CharacterSlot, Friend

| Type | Fields |
| ---- | ------ |
| `Server` | `id` (for `login.selectServer`), `name`, `channels`: `[{ id, load, loadLevel }]`. `load` is how full the channel is (0 is empty); `loadLevel` is the game's grouping of it, 0–3, where 3 is full. |
| `CharacterSlot` | `slot` (0–3), `name`, `class`, `level`, `heroLevel`, `mustRename` (the server wants a new name first; it cannot be started). |
| `Friend` | `id`, `name`, `online`, `relation` (the server's number for the kind of relation). |

### Packet, PacketRule

| Type | Fields |
| ---- | ------ |
| `Packet` | `seq` (counts up per client), `time` (Unix milliseconds), `direction` (`sent` or `received`), `text`, `blocked?` (`true` if a rule dropped it), `injected?` (`true` if it came from `packets.send`). |
| `PacketRule` | `direction`, `header`: drops every packet of that direction whose first word is `header`. |

### CatalogEntry

| Field    | Type | Meaning |
| -------- | ---- | ------- |
| `vnum`   | number | |
| `name`   | string | |
| `icon`   | number | 0 if none. |
| `level`  | number? | Monsters only. |
| `isBoss` | boolean? | Monsters only; present when `true`. |

### BotStatus, Loadout

| Type | Fields |
| ---- | ------ |
| `BotStatus` | `running`, `activity?` (one line, such as `"Walking to point 3 of 8"`), `error?` (why it stopped by itself). |
| `Loadout` | The ids of the configs the character plays: `combat?`, `skills?`, `items?`, `drops?`, `packets?`, `routes` (a list). |

---

## Examples

### Python

Needs `pip install websockets`.

```python
import asyncio, itertools, json, pathlib
import websockets

TOKEN = pathlib.Path(__file__).with_suffix(".token")

class NosVibeBOT:
    """A small client: call() waits for the answer; events go to on_event."""

    def __init__(self, url="ws://127.0.0.1:47800"):
        self.url, self.ids, self.waiting = url, itertools.count(1), {}

    async def connect(self, on_event):
        self.socket = await websockets.connect(self.url, max_size=None)
        print(json.loads(await self.socket.recv()))  # the welcome
        asyncio.create_task(self._read(on_event))

    async def _read(self, on_event):
        async for text in self.socket:
            message = json.loads(text)
            if message["type"] == "response":
                self.waiting.pop(message["id"]).set_result(message)
            elif message["type"] == "event":
                on_event(message)

    async def call(self, method, **params):
        id = next(self.ids)
        self.waiting[id] = asyncio.get_running_loop().create_future()
        await self.socket.send(json.dumps({"id": id, "method": method, "params": params}))
        message = await self.waiting[id]
        if "error" in message:
            raise RuntimeError(f'{message["error"]["code"]}: {message["error"]["message"]}')
        return message["result"]

    async def register(self, **tool):
        """Says who this tool is. The first time, NosVibeBOT asks the player."""
        token = TOKEN.read_text() if TOKEN.exists() else None
        answer = await self.call("tool.register", token=token, **tool)
        if "token" in answer:
            TOKEN.write_text(answer["token"])
        return answer["permissions"]

def on_event(event):
    if event["topic"] == "packets":
        print("<<", event["data"]["text"])

async def main():
    nosvibebot = NosVibeBOT()
    await nosvibebot.connect(on_event)
    await nosvibebot.register(id="fox-hunter", name="Fox hunter", version="1.0",
                            permissions=["game.read", "game.act", "packets.read", "clients.inject"])

    clients = await nosvibebot.call("clients.list")
    client = clients[0]["id"]
    await nosvibebot.call("clients.inject", client=client)

    me = await nosvibebot.call("player.get", client=client)
    print(me["name"], me["hp"])

    # Attack the nearest monster with the first skill.
    monsters = await nosvibebot.call("entities.monsters", client=client)
    here = me["position"]
    nearest = min(monsters, key=lambda m: abs(m["position"]["x"] - here["x"]) + abs(m["position"]["y"] - here["y"]))
    skill = (await nosvibebot.call("skills.list", client=client))[0]
    await nosvibebot.call("skills.use", client=client, castId=skill["castId"],
                        target={"type": "monster", "id": nearest["id"]}, select=True)

    # Print every drop and every chat message for a minute.
    await nosvibebot.call("subscribe", topic="packets", client=client, direction="received", headers=["drop", "say"])
    await asyncio.sleep(60)

asyncio.run(main())
```

### JavaScript (a page on localhost)

For Node 22 and newer, which have a `WebSocket` but no `localStorage`, see
[examples/tools/damage-meter](../examples/tools/damage-meter), a whole tool in
TypeScript: the same client in `src/api.ts`, with the token in a file.

```js
const socket = new WebSocket('ws://127.0.0.1:47800')
const waiting = new Map()
let nextId = 1

const call = (method, params = {}) =>
  new Promise((resolve, reject) => {
    const id = nextId++
    waiting.set(id, { resolve, reject })
    socket.send(JSON.stringify({ id, method, params }))
  })

socket.onmessage = ({ data }) => {
  const message = JSON.parse(data)
  if (message.type === 'response') {
    const { resolve, reject } = waiting.get(message.id)
    waiting.delete(message.id)
    message.error ? reject(new Error(`${message.error.code}: ${message.error.message}`)) : resolve(message.result)
  } else if (message.type === 'event' && message.topic === 'entities') {
    console.log(message.data.kind, message.data)
  }
}

socket.onopen = async () => {
  const token = localStorage.getItem('nosvibebot-token') ?? undefined
  const registered = await call('tool.register', { id: 'map-watcher', name: 'Map watcher', permissions: ['game.read'], token })
  if (registered.token) localStorage.setItem('nosvibebot-token', registered.token)

  const [client] = await call('clients.list')
  console.log(await call('map.get', { client: client.id }))
  await call('subscribe', { topic: 'entities', client: client.id })
}
```

### Raw messages

What a tool sends and gets, in order, for "walk to a cell and watch the HP":

```text
<- {"type":"welcome","app":"0.1.0","api":2}
-> {"id":0,"method":"tool.register","params":{"id":"hp-watcher","name":"HP watcher","permissions":["game.read","game.act","packets.read"],"token":"5f2b...b7c3"}}
<- {"type":"response","id":0,"result":{"permissions":["game.read","game.act","packets.read"]}}
-> {"id":1,"method":"clients.list"}
<- {"type":"response","id":1,"result":[{"id":"4812-1338...","pid":4812,"title":"NosTale","status":"connected","game":{...}}]}
-> {"id":2,"method":"player.walk","params":{"client":4812,"x":54,"y":120}}
<- {"type":"response","id":2,"result":true}
-> {"id":3,"method":"subscribe","params":{"topic":"packets","client":4812,"direction":"received","headers":["stat"]}}
<- {"type":"response","id":3,"result":{"subscription":7}}
<- {"type":"event","subscription":7,"topic":"packets","client":"4812-1338...","data":{"seq":88,"time":1763560000123,"direction":"received","text":"stat 4100 4200 900 900 0 1024"}}
-> {"id":4,"method":"unsubscribe","params":{"subscription":7}}
<- {"type":"response","id":4,"result":true}
```

---

For where in the game client each field comes from, and what was and was not verified on
a live client, see [apps/dll/DATA.md](../apps/dll/DATA.md).
