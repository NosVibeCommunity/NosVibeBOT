# Contributing to NosVibeBOT

Thank you for wanting to. This page is everything needed to build NosVibeBOT from a fresh
clone, check a change, and get it merged.

## Build it

Windows 10 or 11 with:

- **Rust**, stable, MSVC toolchain (`rust-toolchain.toml` pins the version)
- **Visual Studio 2022** with the "Desktop development with C++" workload, and **CMake**
  3.24 or newer on `PATH` (the DLL is C++20, built for 32-bit by default, like the game)
- **Node.js** ≥ 22.13 and **pnpm**: `npm install -g pnpm@12.16.1`, the version
  `package.json` pins (or `corepack enable`, on a Node that still has Corepack)
- WebView2, which Windows 10 and 11 have

```sh
git clone https://github.com/NosVibeCommunity/NosVibeBOT.git
cd NosVibeBOT
pnpm install
pnpm dev        # from an elevated terminal: the UI's dev server, and NosVibeBOT showing it
```

The first build downloads two pinned C++ libraries (nlohmann/json and MinHook) and takes
a few minutes. `pnpm build` makes `target/release/NosVibeBOT.exe`, a single file with the
UI and the DLL inside.

NosVibeBOT needs to run as administrator and starts itself again as one if it does not.
Most of it needs no game: the tests run against a fake game (`nosvibebot-link`'s `testkit`),
and `NOSVIBEBOT_DATA_DIR` points NosVibeBOT at a data folder other than your own.

## Find your way

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) says where everything lives. The short of it:

| To change | Look in |
| --------- | ------- |
| What a page of the window shows | `apps/nosvibebot/src/features/<page>` |
| What the window can ask of the app | `apps/nosvibebot/src-tauri/src/commands`, `crates/runtime/src/runtime` |
| What the bot does | `crates/bot` |
| Macros | `crates/macros`, [docs/MACROS.md](docs/MACROS.md) |
| What is read from the game, or done in it | `apps/dll/src/game`, `crates/link/src/api.rs` |
| A plugin | `plugins/<id>`, [docs/PLUGINS.md](docs/PLUGINS.md) |
| The tool API | `crates/tool-api`, `crates/runtime/src/tools`, [docs/TOOL_API.md](docs/TOOL_API.md) |
| A new version of the game client | No code: a layout, [docs/LAYOUTS.md](docs/LAYOUTS.md) |

## Branches

- **`dev`** takes the pull requests. Dev releases are made from it.
- **`main`** is what stable releases are made from: `dev` is merged into it when it is
  ready to be one.

Merging into either releases nothing: the maintainers make releases by hand.

## Check it

CI (`.github/workflows/ci.yml`, on [Blacksmith](https://blacksmith.sh) runners) runs these
on the pull requests of the maintainers (skipping the Rust or the Node checks when a change
touches none of their files), and before every release. Run them yourself before
a pull request; all of them pass:

```sh
pnpm format:check && pnpm lint && pnpm typecheck     # the UI: Prettier, ESLint, TypeScript
pnpm test:ui                                         # the UI's logic: vitest
pnpm gen:types:check                                 # the UI's types are what the Rust types give
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask plugin check                             # every plugin can be built into NosVibeBOT
node --test "scripts/*.test.mjs"                     # the scripts of the repository
```

- The types the UI shares with the app are generated: after changing a Rust type that
  derives `ts_rs::TS`, run `pnpm gen:types` and commit the result.
- The tool API is described three times, and tests hold them together: `METHODS` in
  `crates/tool-api`, the handlers in `crates/runtime/src/tools/methods.rs`, and
  `docs/TOOL_API.md`. A new method goes into all three, with the permission it takes.
- After a change to Tauri, WebView2, the window's CSP or capabilities, or how tools' pages
  are shown: run the isolation check against a debug and a release build
  ([docs/EMBEDDING.md](docs/EMBEDDING.md#the-isolation-check)), and say in the pull
  request that everything held.
- What needs a game cannot be tested by a machine. Say in the pull request what you tried
  on a live client; the [smoke test](#smoke-test) below is the list.

## What a change should look like

- **One thing per pull request**, small enough to read. A refactor and a feature are two.
- **Tests with the change**: a fix comes with the test that failed before it.
- **Words.** The code, the comments, the docs and the UI use the same ones: *runtime*,
  *UI*, *shell*, *game client*, *session*, *character*, *config*, *set*, *loadout*,
  *layout*, *plugin*, *tool* (see [Words](#words)).
  Comments say why, in plain sentences; what the code does is the code's to say.
- **Commits** are `Area: what changed, as a sentence` (`Bot: a drop behind a wall is
  walked around`).
- **No `unsafe`** outside `nosvibebot-clients`, `nosvibebot-link`, the shell and the DLL (and
  the one call of `nosvibebot-runtime` that asks for the local time), and
  every `unsafe` block says why it is sound.
- **Nothing of the game** is committed: no game files, no artwork, no dumps of the client.
  What NosVibeBOT knows of a client is offsets and signatures in a layout.

### Rules that are not up for a quick change

These keep players safe ([docs/SECURITY_MODEL.md](docs/SECURITY_MODEL.md)); a pull request
that touches one says so at the top.

- The tool API never gets a method that takes a path, a file or a command.
- A new tool API method is tagged with a permission, and is refused without it.
- A Tauri command is listed in `build.rs` and in the capability of the main window, and
  the window never shows a page that is not NosVibeBOT's own.
- NosVibeBOT talks to the game clients and the tools of this machine. Online it only reads
  Gameforge's patchlist, the Discord invite's counts and its own GitHub releases (for
  updates); nothing is ever sent about the player, and a new connection is a change to the
  security model.

### Words

| Term        | Means                                              |
| ----------- | -------------------------------------------------- |
| runtime     | The core that runs behind the window               |
| UI          | The React frontend                                 |
| shell       | The Tauri binary: window, tray, commands           |
| game client | A running game process                             |
| session     | The pipe connection to one injected DLL            |
| character   | Who a game client is logged in as                  |
| plugin      | An extension in this repository, compiled in       |
| tool        | An external program using the tool API             |
| tool API    | The WebSocket on `127.0.0.1:47800`                 |

### Smoke test

Run elevated on a real game client, for a change that touches the game:

1. A client is found and shows its name, portrait and map before injection.
2. Inject; the character page shows the inventory, skills, and entities moving on the map.
3. Packet logging on and off; block one header; send one packet.
4. Start and stop the bot on a route; edit a config while it runs and see it follow.
5. Run a macro; arm a trigger.
6. Layout check and probe; save and delete a layout.
7. Close the window, reopen it from the tray; a second start focuses the first.
8. `--headless` with the Python example of `docs/TOOL_API.md`.
9. Restart NosVibeBOT with an injected client; the DLL reconnects.

## Plugins

A plugin is the usual way to add something a player can turn off. `cargo xtask plugin new
<id>` (with `--tab`, `--page` or `--background`) starts one from a template, and `pnpm dev`
shows it; [docs/PLUGINS.md](docs/PLUGINS.md) is the guide. A plugin is part of the app and
runs with everything NosVibeBOT can do, so it is reviewed like any other change to the app.

## Reporting

- A question, or just to talk: [Discord](https://discord.gg/8FB8nFfYD7).
- A bug or an idea: an issue, with the templates there.
- **A security problem: not an issue.** See [SECURITY.md](SECURITY.md).
- A game update broke NosVibeBOT: that is a layout, not a bug in the code. See
  [docs/LAYOUTS.md](docs/LAYOUTS.md); a layout that works for a new version is a welcome
  pull request (`crates/clients/layouts`).

## Licence of what you contribute

By sending a pull request you agree that your contribution is under the MIT licence, as
everything here is ([LICENSE](LICENSE)). You keep the copyright of what you wrote. Do not
send code you may not license this way.

Everybody here keeps to the [code of conduct](CODE_OF_CONDUCT.md).
