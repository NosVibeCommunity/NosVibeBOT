# Architecture

How NosVibeBOT is put together: the processes, the crates, and where each thing it does
lives. For the rules that keep it safe see [SECURITY_MODEL.md](SECURITY_MODEL.md); for
the layouts of the game see [LAYOUTS.md](LAYOUTS.md).

```
apps/nosvibebot/src-tauri   the shell: window, tray, commands        ┐
        │                                                           │ one process,
crates/runtime            the runtime: composition, tool API,      │ NosVibeBOT.exe,
        │                 plugin host                               │ elevated
  ┌─────┼──────────┬───────────┬──────────┐                         │
 bot  macros   clients     plugin-api   tool-api                    │
  └──┬──┘         │            │                                    │
    link ─────────┘        plugins/*                                ┘
     │  named pipe `NosVibeBOT.Brain`
apps/dll                  nosvibebot.dll, inside each game client
```

Below the shell nothing depends on Tauri, so the runtime also runs without a window
(`--headless`). `game`, `configs` and `gamefiles` are plain data crates under all of it.
Every crate forbids `unsafe` except `nosvibebot-clients`, `nosvibebot-link` and the shell,
which talk to Windows, and `nosvibebot-runtime`, which denies it but for the one call that
asks Windows for the local time.

## The repository

| Path                      | What                                                                       | Stack              |
| ------------------------- | -------------------------------------------------------------------------- | ------------------ |
| `apps/nosvibebot/src-tauri` | The shell of the **NosVibeBOT** app: the window and tray, around the runtime | Rust (Tauri 2)     |
| `apps/nosvibebot/src`       | The UI the window shows: the party, configs, macros, layouts, settings     | Vite + React + TS  |
| `apps/dll`                | DLL injected into the game client; holds one session with the runtime      | C++20, CMake, MSVC |
| `crates/runtime`          | The runtime: puts the crates below together, and serves the tool API       | Rust (tokio)       |
| `crates/bot`              | The bot: plays a character by itself, through a link to its client         | Rust (tokio)       |
| `crates/macros`           | The macro engine: a player's workflows, run as sandboxed Luau              | Rust (mlua)        |
| `crates/clients`          | Finds game clients, injects the DLL it embeds; the layouts of the game     | Rust, CMake        |
| `crates/link`             | The sessions with injected DLLs over the pipe, and every method of them    | Rust (tokio)       |
| `crates/configs`          | The config file format, what a bot and a macro are told, the library       | Rust (serde)       |
| `crates/gamefiles`        | Reads icons, map grids and monster/item names from the game files          | Rust               |
| `crates/game`             | The game data model: the character, the map, entities, packets             | Rust (serde)       |
| `crates/tool-api`         | The tool API as it goes over the wire, and a client of it for tools in Rust | Rust (serde)       |
| `crates/plugin-api`       | What a plugin is written against, and the only crate of NosVibeBOT it sees   | Rust               |
| `plugins/<id>`            | A plugin: a part of NosVibeBOT the player can turn off, compiled into it     | Rust + React       |
| `packages/plugin-sdk`     | What the UI of a plugin is written against                                 | TypeScript         |
| `packages/ui`             | The looks of the window: tokens, base styles, plain components             | CSS, React         |
| `packages/embed`          | For a tool's page shown in the window: the theme, a title, a badge, toasts | JavaScript         |
| `xtask`                   | Chores of the repository: `cargo xtask plugin new`, `plugin check`, `sync-plugins` | Rust        |
| `examples/tools`          | A tool to start from: the damage meter, with a page in the window         | TypeScript (Node)  |
| `scripts/isolation-check` | Shows that a tool's page in the window cannot reach NosVibeBOT               | Node               |

## The app

```
UI (webview) <-> NosVibeBOT (runtime) <-> named pipe <-> nosvibebot.dll  (game client 1)
          commands and events                           <-> nosvibebot.dll  (game client 2) ...
```

NosVibeBOT ships as a **single executable**: the UI and the DLL are embedded in it.
The window is a webview (WebView2, part of Windows 10 and 11) that shows the UI. Neither
the installer nor NosVibeBOT downloads WebView2: on a PC without it, NosVibeBOT says so
and where Microsoft's installer is, and exits. The UI and the runtime talk without a network (`apps/nosvibebot/src-tauri/src/commands`):

- **Commands.** What the UI asks is one command per request, answered with a result or
  failing with why: each is a typed method of the runtime (`crates/runtime/src/runtime`)
  behind a thin wrapper, called from `apps/nosvibebot/src/bridge/commands.ts`.
- **Subscriptions.** What the UI hears without asking each time (the clients, a map, a
  client's packets, a bot, the macros, the library, the plugins) comes over a channel per subscription:
  how things are when it starts, then every change (`Runtime::subscribe`,
  `crates/runtime/src/views.rs`). A subscription ends when the UI ends it, when the page
  reloads or when the window is destroyed; what nobody is subscribed to costs the game
  nothing.
- **Images** of the game are served to `<img>` under a scheme of the app's own
  (`apps/nosvibebot/src-tauri/src/images.rs`).
- **Pages of tools** (`ui.embed`) are frames of the window, of their own origin on
  `127.0.0.1`, under External tools (`apps/nosvibebot/src/tools`). They and the window
  exchange a few `postMessage`s and nothing else; `packages/embed` is the page's side
  ([EMBEDDING.md](EMBEDDING.md)).

The TypeScript types of all of it are generated from the Rust ones
(`apps/nosvibebot/src/generated`, named for the UI by `src/protocol.ts`).

The UI (`apps/nosvibebot/src`) is `shell/` (the frame, and the list of pages),
`bridge/` (the only code that talks to the app), `features/` (a folder per page, with
its data hooks and its styles), `plugins/` (the places where plugins show something)
and `shared/`. A page is an entry of `shell/registry.tsx`, a tab of a character's page an
entry of `features/character/tabs.tsx`; the plugins that are on add pages and tabs of
their own.

Closing the window quits NosVibeBOT, unless the player chose in Settings to keep it running:
then it stays in the notification area (`apps/nosvibebot/src-tauri/src/tray.rs`) and its bots
play on, where its icon opens the window again and its menu quits. Starting NosVibeBOT a second time shows the window of the first. `NosVibeBOT --headless`
runs without a window, for those who only use the tool API.

NosVibeBOT always runs as administrator, so it can inject a game client regardless of how
the game was started: started without, it starts itself again as one and Windows shows the
UAC prompt (`apps/nosvibebot/src-tauri/src/win32.rs`). `cargo run` / `pnpm dev` from a terminal that is
not elevated therefore opens NosVibeBOT in a console window of its own; start them from an
**elevated terminal** to keep its output where you typed.

## Updates

Players install NosVibeBOT with `NosVibeBOT-Setup.exe`, and it updates itself. Both are
[Velopack](https://velopack.io)'s: the `vpk` CLI packs a release (`.github/workflows/release.yml`),
and the `velopack` crate in the app finds, downloads and installs the next one
(`crates/runtime/src/runtime/updates.rs`). Tauri's bundler and updater are not used.

- **Where it is installed.** Per user, in `%LocalAppData%\NosVibeBOT`, without asking for an
  administrator: the setup does not need one, only NosVibeBOT itself when it starts. The
  data folder (below) is elsewhere, and no update touches it.
- **Channels.** The player follows **stable** (releases made from `main`, versions `X.Y.Z`)
  or **dev** (made from `dev`, `X.Y.Z-dev.N`, pre-releases of the next stable version).
  NosVibeBOT asks on its first start and keeps the answer as `updateChannel` in
  `settings.json`; Settings → General changes it. Each channel has its own feed in the
  GitHub releases, `releases.<channel>.json`, and dev releases are pre-releases there.
  Stable is read from the newest stable release (`releases/latest/download`), dev from
  GitHub's list of releases, which Velopack reads the newest ten of.
- **Checking.** When NosVibeBOT starts, then every four hours, it asks the feed of its
  channel for a newer version and downloads it in the background. A downloaded update is
  installed when NosVibeBOT next starts, or at once when the player presses "Restart to
  update". A build that Velopack did not install (`cargo run`, `pnpm build`) checks nothing,
  and neither does one whose player has not chosen a channel yet (`--headless` never asks:
  set `updateChannel` in `settings.json` for it).
- **Changing channel** looks at the other feed at once, and deletes what was downloaded
  from the old one (Velopack would install it at the next start otherwise). Only whole
  packages come from the new channel: its delta packages patch versions that are not the
  one installed. From dev to stable that can be an older version: the player is warned
  first, and it is installed by the restart they ask for (Velopack deletes an older package
  when NosVibeBOT next starts, so it is downloaded again if they wait). That is why settings and configs stay readable by older
  versions: a field is only ever added, with a default, never changed or taken away. From
  stable to dev it never is: right after a stable release the newest dev one is older, and
  NosVibeBOT waits for a newer one.
- **Elevation.** Velopack's setup and updater start NosVibeBOT to tell it about an install,
  an update or an uninstall; `main()` answers them first, before it asks to be
  administrator. An update downloaded before is installed by the first NosVibeBOT that
  runs, once it is elevated, and only when no other NosVibeBOT runs (a named mutex says):
  Velopack waits for it to exit, installs, and starts the new version; if that one is not
  elevated, it asks to be, like any NosVibeBOT that starts. Before it hands over, NosVibeBOT
  writes `update.json` in the data folder: a NosVibeBOT started meanwhile exits instead of
  running the old version, and one that starts as the old version again (Velopack could not
  install the new one) opens without trying again until its next start.
- **Privacy.** The update checks send nothing about the player. Velopack's random id of the
  installation, which it would send along, is left out.
- **Game clients.** An update replaces the app, not the DLL inside game clients injected
  before it. After an update the sidebar says so once: restart those game clients.

A maintainer makes a release by hand, with `.github/workflows/release.yml`.

## The data folder

Everything NosVibeBOT knows is in the `NosVibeBOT` folder under `%APPDATA%` (Settings in the
app opens it; `NOSVIBEBOT_DATA_DIR` names another):

| Path                             | What                                                        |
| -------------------------------- | ----------------------------------------------------------- |
| `configs/<id>.yaml`              | A config: combat, skills, items, a route, drops, packets or a macro |
| `sets/<id>.yaml`                 | A set: one config per tab plus routes, to give a character in one go |
| `characters/<character id>.yaml` | What a character plays (its loadout): configs by their ids  |
| `layouts/<game version>.json`    | What NosVibeBOT needs to know about a version of the game ([LAYOUTS.md](LAYOUTS.md)) |
| `settings.json`                  | Where the game's data files are, which plugins are off, the window, the names chosen for characters, the update channel, and the version that last ran |
| `official.json`                  | The SHA-1 of the official game client's files, from Gameforge's patchlist |
| `update.json`                    | Only while an update is being installed: from which version to which (see Updates) |
| `tools.json`                     | The tools the player allowed: each program, its permissions, a hash of its token |
| `plugins/<id>/`                  | What a plugin keeps: its settings, a file per character, a `data` folder |
| `nosvibebot.log`                   | What NosVibeBOT had to say                                    |
| `runtime/`                       | The DLL, as it is written out to be injected                |

The files can be copied, passed on and edited by hand. Configs, sets and loadouts are read
when NosVibeBOT starts and written whenever something changes (`crates/configs/src/library.rs`);
layouts are read again whenever a file in their folder changes.


Character names can be hidden (Settings): each game client's DLL changes the names in
the server's packets that carry them (`apps/dll/src/game/names.cpp`) before the game reads
them, so the game, NosVibeBOT, plugins and tools all see the same made-up names. These are made
from the real name and a seed, so every client agrees on them, unless the player chose
a name for that character id.

## Game clients and sessions

- **Discovery.** NosVibeBOT lists every top-level window whose Win32 class is `TNosTaleMainF`
  (the caption and executable name are not used) and tells the UI.
- **Injection.** *Inject* in the UI makes NosVibeBOT write the embedded DLL to
  `runtime/nosvibebot-<hash>.dll` in its data folder and load it with a `LoadLibraryW` remote
  thread. `LoadLibraryW` is resolved from the game's own `kernel32`, so the x64 app can
  inject the x86 game directly.
- **Sessions.** The runtime serves one named pipe, `NosVibeBOT.Brain`; each injected DLL connects
  to it and gets its own independent session (`crates/link`), keyed by the
  game's process id as reported by Windows. The DLL reconnects on its own, so restarting
  NosVibeBOT does not require re-injecting. Only one NosVibeBOT can run per machine.
- **Pipe protocol.** Frames of a little-endian `u32` length + JSON; the runtime calls
  methods (`"player.get"`) and the DLL answers each call with a result or an error code.
  The DLL also sends events (captured packets), but only after a method asked for them.
  Defined in `crates/link/src/wire.rs`, mirrored in `apps/dll/src/ipc/protocol.hpp`.
- **API groups.** Methods are grouped by what they are about — `client.*` (the DLL itself),
  `player.*`, `map.*`, `entities.*` (players, monsters, NPCs and items on the map),
  `inventory.*`, `skills.*`, `companions.*`, `packets.*` (the traffic with the game server) — in `crates/link/src/api.rs`
  and `apps/dll/src/api/`.
  To add one: declare it in `api.rs` (name, params, result), register a handler under the
  same name in the matching `apps/dll/src/api/*_api.cpp`, and call it with
  `session.call::<group::Method>(params)`.
- **Game data model.** `crates/game/src/world.rs` (`Player`, `Map`, `Gauge`, …) is the
  shared vocabulary of the DLL, the app and the UI, and the shape the tool API
  exposes. Each session refreshes its `GameState` once a second;
  the entities of a map are followed only while somebody is subscribed to them (the map of
  a character's page, a tool, a bot): the runtime then looks at the map every 200 ms and
  sends what changed since the last look (mostly moves, a few bytes each) rather than the
  whole list. A subscription starts with the whole list. `apps/dll/DATA.md` lists every field, where the game keeps it, and what the
  game does not have.
- **Inventory and skills.** Read from the game's inventory window and skill bar
  (`apps/dll/src/game/inventory.cpp`, `skills.cpp`; both are lists of slots, `slots.cpp`).
  Nothing is pushed: the UI asks every second or two for as long as the tab that
  shows them is open, and counts running cooldowns down by itself in between.
- **Acting in the game.** Walking, casting, using an item and ordering the pets around
  (`apps/dll/src/game/actions.cpp`) run the game's own routines for clicks and keys, never
  packets: the game moves the character on screen and sends what it would send for a
  player. Those routines check their caller, so they are only reached through
  `call_game()` (`apps/dll/src/game/call.hpp`). A packet is the fallback for something
  the game has no clear routine for.
- **The bot.** `crates/bot/src` plays a character by itself: `runner.rs` looks at
  the game five times a second and decides the next order (walk to the next point of the
  route, attack, cast, drink a potion, pick up a drop), `rules.rs` decides what may be
  attacked and when a rule applies. What it plays is edited in the Combat, Skills, Items,
  Route and Drop tabs of a character's details. The bot runs in the runtime, so it goes on
  while the window is closed. Monsters and items are added there by
  name or vnum, from `Item.dat` and `monster.dat` in the game files (`crates/gamefiles/src/catalog.rs`),
  named in the language the client runs in.
  The game's own walking only finds its way over a short distance; sent further, it heads
  straight for the cell and stops at the first wall. So the bot finds the way on the
  map's cell grid (`crates/gamefiles/src/path.rs`) and sends the character one short,
  straight leg of it at a time. The Route tab draws the same ways (`route_ways`).
- **Configs.** Each of those tabs, and the blocked packets of the Packets tab, is a config
  of its own (`crates/configs/src/config.rs`); a route config is the route of one map,
  and a point of it can be a portal the bot goes through to the route of the next map.
  The player's collection is the files in `configs/` and `sets/` of the data folder; a
  character is given configs by their ids (its loadout, in `characters/`), so editing a
  tab edits the config, for every character that plays it. The UI keeps a copy of
  the collection for its pages and tells the runtime what changed
  (`apps/nosvibebot/src/features/configs/library.ts`, `put_configs` / `forget_configs`); the
  runtime writes the files, has the bots and macros that play a changed config follow it,
  and tells every window that the collection changed. Bots and macros are given
  configs by id only, so the UI has the runtime take pending edits before it starts one. `.yaml` files
  are also what the Configs page takes in, as somebody passes one on.
- **The official client only.** NosVibeBOT reads a game client by itself only if it is the
  official NosTale: its `NostaleClientX.exe` and the `EWSF.EWS` next to it have the SHA-1
  of Gameforge's patchlist (`crates/clients/src/official.rs`, asked for every 15 minutes
  and kept in `official.json`). Any other client (a private server's may guard its memory
  and ban who reads it) is neither read from the outside nor injected, unless the player
  injects it at their own risk in the window; a tool cannot.
- **Before injecting.** A client that has no DLL yet is read from the outside, so the
  UI already shows which character it is logged in with (name, class, level,
  HP/MP, portrait, map). It is the DLL's own reading code, built a second time as a static
  library (`nosvibebot_reader`, `apps/dll/src/peek`) and linked into the app, pointed at the
  game process and validated against its executable on disk with the same layout the DLL
  gets (see below). Refreshed with the client scan, every two seconds.
- **Images.** Character portraits and map layouts come from the game's own data files:
  the runtime finds the `NostaleData` folder next to the executable of a running client
  (or takes the one set under Settings), reads the icon or map from it
  (`crates/gamefiles`) and serves it to the UI as a PNG. Nothing is downloaded from
  anywhere.
- **Packets.** The DLL hooks the two routines every packet passes through as plain text
  (`apps/dll/src/game/packets.cpp`), so it can capture packets, drop them by header, and
  add its own in either direction (on the game's thread, `game_thread.cpp`). All of it is
  off until asked for: the hooks are installed on first use and do nothing while idle,
  the DLL reports packets to the runtime only while the runtime wants them, and the runtime
  wants them only while someone does: the packet logger (the Packets tab of a character,
  while it logs that client), a subscription of a tool, or a macro waiting for a packet. Each of them is an owner of
  its own interest (`Owner`, `crates/link/src/session.rs`), so one ending does not end
  the others; the packet logger's ends when its logging stops or the character's page closes, also when the page reloads. When
  NosVibeBOT exits, the DLL drops all rules and stops capturing.
- **Reading the game.** `apps/dll/src/game` reads the game's objects with fault-safe copies
  (`memory.cpp`); entities live in their own files (`player.cpp`, `map.cpp`) and contain no
  addresses or offsets of their own.
- **Character details.** Clicking a character in the UI opens its details, one tab
  per subject (`apps/nosvibebot/src/features/character/`), among them Packets, the packet
  logger; then the tabs of the plugins that are on. A tab only asks the runtime for data
  while it is shown.
- **Macros.** Workflows of the player's own (`crates/macros/src`), on the Macros
  page of the UI: steps put together there (and kept as `.yaml`), which the app turns
  into Luau and runs on a sandboxed engine with an API to read the game, act in it and wait
  for it. Players never write Luau themselves. A macro plays one
  character, or several at once, each in a column of its own that
  meets the others at sync steps; each says what its bot helps with meanwhile. They start
  by hand, from a route point, or by a trigger (interval, condition, map, packet) armed on
  characters. They are configs like
  the others (kind `macro`), so they are kept and put into sets the same way. See
  [MACROS.md](MACROS.md).
- **Plugins.** Parts of NosVibeBOT that can be turned off on the Plugins page: the log
  viewer, for now. A plugin is a folder of `plugins/`, compiled into the
  app: a Rust crate that reaches NosVibeBOT through `nosvibebot-plugin-api`, and a UI written
  against `@nosvibebot/plugin-sdk` and `@nosvibebot/ui`. The runtime runs each one's tasks,
  stops it alone when it panics, and gives back what it held
  (`crates/runtime/src/runtime/plugins.rs`). Plugins are trusted like the rest of the app
  ([plugins/README.md](../plugins/README.md)); [PLUGINS.md](PLUGINS.md) says how to write one.
- **Tool API.** Programs of the user's own ("tools") use NosVibeBOT through a websocket on
  `ws://127.0.0.1:47800` (`crates/runtime/src/tools`): they list and connect the clients, read
  the character, the map and its entities, act in the game, log in, and subscribe to packets,
  map changes and the bot. A tool says who it is first; NosVibeBOT asks Windows which program
  holds the connection (`crates/clients/src/peer.rs`), asks the player once, and holds every
  call to the permissions the player allowed (`tools/book.rs`, `tools/methods.rs`). Every
  call and event is described in [TOOL_API.md](TOOL_API.md); the wire types and a
  Rust client are `crates/tool-api`, and `examples/tools` has a tool to start from.


## Configuration

| Variable              | Used by        | Default                        |
| --------------------- | -------------- | ------------------------------ |
| `NOSVIBEBOT_DATA_DIR`   | nosvibebot       | the `NosVibeBOT` folder under `%APPDATA%` |
| `NOSVIBEBOT_API_ADDR`   | nosvibebot       | `127.0.0.1:47800` (where the tool API listens; only an address of this machine is accepted) |
| `NOSVIBEBOT_DLL_ARCH`   | nosvibebot build | `Win32` (`x64` for a 64-bit target process) |
| `NOSVIBEBOT_UPDATE_FEED` | nosvibebot      | the GitHub releases; a folder made by `vpk pack`, to try an update from it |

`NosVibeBOT --headless` runs without a window. A tool that was allowed before keeps working
there; a new one has to be allowed in the window first.

## Build notes

- `crates/clients/build.rs` builds `apps/dll` with CMake and embeds the result via
  `include_bytes!`, so `cargo build -p nosvibebot` builds both.
- The DLL's architecture follows the **target process**, not the NosVibeBOT binary.
