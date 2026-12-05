# Plugins

A plugin is a built-in part of NosVibeBOT that the player can turn off: the damage meter, and
whatever comes next. It is a folder of `plugins/`, **compiled into NosVibeBOT**:
a Rust crate linked into the app and a TypeScript module bundled into its window. Nothing
is loaded at run time and nothing is downloaded later. A plugin reaches the app by a pull
request, and is trusted like the rest of the app once it is merged.

## Start one

```
cargo xtask plugin new my-plugin                # a tab on every character's page
cargo xtask plugin new my-plugin --page         # a page of its own, under Plugins in the sidebar
cargo xtask plugin new my-plugin --background   # works in the background, with a settings panel
```

This copies a template to `plugins/my-plugin` and adds it to `plugins/registry`. Then:

1. Say what it does in `plugins/my-plugin/plugin.toml` (its name and one sentence).
2. Run the app (`pnpm dev`). The plugin is on, listed under **Plugins**, and shows what the
   template shows.
3. Change `src/lib.rs` and `ui/index.tsx` into what you want.

The id (`my-plugin`) is the name of the folder, of its route in the window and of its data
folder: small letters, digits and dashes. `cargo xtask plugin remove my-plugin` deletes it
again. (Deleting the folder by hand leaves `plugins/registry` naming a crate that is gone,
and Cargo then builds nothing until `cargo xtask sync-plugins` is run.)

```
plugins/my-plugin/
├─ plugin.toml          its name, a sentence about it, who made it
├─ Cargo.toml           the crate nosvibebot-plugin-my-plugin
├─ src/lib.rs           the Rust side: `pub fn plugin() -> impl Plugin`
├─ ui/index.tsx         the UI side: `export default definePlugin({...})`
├─ ui/*.module.css      its own styles
└─ README.md            what it does, for the next person who reads it
```

A plugin that shows nothing has no `ui/` folder.

## `plugin.toml`

```toml
name = "Damage meter"
description = "How much damage every character on the map deals."
authors = ["@handle"]       # optional: shown with it on the Plugins page
category = "combat"         # optional: combat, farming, utility (the default) or developer
default_enabled = true      # optional: whether it is on until the player turns it off (on by default)
```

That is all of it. A field NosVibeBOT does not know is an error, so that a typo is not
silently ignored. The licence of a plugin is NosVibeBOT's own.

## The Rust side

A plugin crate depends on `nosvibebot-plugin-api`, and on any other crate it needs: add it to
its `Cargo.toml` as usual.

```rust
use nosvibebot_plugin_api::{Call, Character, Host, Plugin, Result, Value, async_trait, bail, json};

pub fn plugin() -> impl Plugin {
    MyPlugin
}

struct MyPlugin;

#[async_trait]
impl Plugin for MyPlugin {
    /// Once, for as long as the plugin is on.
    async fn run(&self, host: Host) -> Result<()> { Ok(()) }

    /// For each character in the game, until it leaves or the plugin is turned off.
    async fn attach(&self, character: Character) -> Result<()> { Ok(()) }

    /// What the plugin's own UI asks.
    async fn call(&self, call: Call) -> Result<Value> {
        match call.method.as_str() {
            "hello" => Ok(json!({ "to": call.character()?.name() })),
            other => bail!("no method `{other}`"),
        }
    }
}
```

All three do nothing by default, so a plugin writes the ones it needs. NosVibeBOT calls
`plugin()` each time the plugin is turned on: what one remembers (behind a lock of its
own) starts empty then.

| | Runs | When it ends |
|---|---|---|
| `run` | once, when the plugin is turned on (or NosVibeBOT starts with it on) | returning `Err`, or panicking, stops the plugin: it is shown as **Stopped**, with why |
| `attach` | for every character in the game on a connected client | the client goes, another character plays on it, or the plugin is turned off; an `Err` is logged and the plugin goes on |
| `call` | each time the UI calls | it is given 10 seconds; a panic fails that call and stops the plugin |

Turning a plugin off, or its failing, cancels its tasks, calls under way included.
**Everything a plugin holds is given back when it stops**: its streams end (and with them
the capture of packets), and the packets it had the game drop pass again. The same happens
for one character when it leaves the game or another one plays on its client. There is
nothing to clean up by hand: a `Host` or a `Character` that a plugin kept in a task of its
own is refused once the plugin stopped or the character left.

### What a plugin can ask

Of the `Host`, NosVibeBOT as the plugin sees it:

| | |
|---|---|
| `host.clients()`, `host.character(client_id)` | the game clients on this PC, and who plays where |
| `host.settings()` / `save_settings(&T)` | its settings: `plugins/<id>/settings.json` in the data folder |
| `host.data_folder()` | a folder of its own: `plugins/<id>/data/` |
| `host.info(..)`, `host.warn(..)` | lines in NosVibeBOT's log, under its name |
| `host.log_lines(limit)`, `host.watch_log()` | NosVibeBOT's log: the lines so far, and the lines from now on |
| `host.search(client_id, kind, query)` | the monsters, items or skills the game knows, by name |
| `host.image(client_id, image)` | an icon or a map of the game files, as PNG |
| `host.emit(event)`, `host.listening(bool)` | tells its own UI something; waits until its UI listens, or stopped listening |

Of a `Character`, one character in the game:

| | |
|---|---|
| `character.game()` | who it is, where, and how it is doing |
| `character.settings()` / `save_settings(&T)` | what it keeps for the character: `plugins/<id>/characters/<character id>.json` |
| `character.inventory()`, `skills()`, `entities()` | what it carries and can cast, and what stands on its map |
| `character.walk(x, y)`, `stop()`, `target(entity)`, `pick_up(id)` | moves it, and makes it act on the map |
| `character.use_skill(cast_id, target)`, `use_item(vnum)` | casts a skill, uses an item |
| `character.ask::<dll::…>(params)` | any other method of the game client (`crates/link/src/api.rs`): pets and partners, login, … |
| `character.packets()` | the packets as they pass, for as long as the stream is kept |
| `character.send_packet(direction, text)` | adds a packet to the traffic |
| `character.block_packets(rules)` | has the game drop packets: a list of its own, next to the player's config and the other plugins' |
| `character.bot_running()`, `start_bot()`, `stop_bot()` | the bot of the character |
| `character.emit(event)`, `character.listening(bool)` | like the host's, about this character's client |

When a plugin needs something NosVibeBOT does not offer yet, it is added to
`nosvibebot-plugin-api` (and implemented in `crates/runtime/src/runtime/plugins.rs`) in the
pull request of the plugin that needs it.

**Listening.** Something that costs the game (capturing packets) or the PC (following the
log) is best done only while somebody looks. The UI listens while a component with
`usePluginEvents` is shown; the Rust side waits for that:

```rust
loop {
    character.listening(true).await;          // somebody opened the tab
    let mut packets = character.packets()?;   // capture starts
    loop {
        tokio::select! {
            batch = packets.next() => match batch {
                Some(batch) => character.emit(batch)?,
                None => return Ok(()),
            },
            () = character.listening(false) => break,   // the stream is dropped: capture stops
        }
    }
}
```

**A loop never blocks.** A plugin runs on the same threads as the rest of NosVibeBOT: wait
with `.await` (`tokio::time::sleep`, a stream, `listening`), never with
`std::thread::sleep`, and put heavy work in `tokio::task::spawn_blocking`.

### Tests

The testkit is a host that is not NosVibeBOT, to test a plugin against:

```rust
use nosvibebot_plugin_api::testkit::{FakeHost, client};

#[tokio::test]
async fn it_greets() {
    let fake = FakeHost::new();
    fake.add_client(client("c", 7, "Hero"));
    let host = fake.host();
    let call = Call { host: host.clone(), character: host.character("c"), method: "hello".into(), params: Value::Null };
    assert_eq!(MyPlugin.call(call).await.unwrap()["to"], "Hero");
}
```

`FakeHost` passes packets and log lines to the plugin (`pass_packets`, `log_line`), says
whether its UI listens (`set_listening`), answers the game client's methods (`answer`) and
what stands on a map (`set_entities`), and remembers what the plugin did (`emitted`,
`sent`, `asked`, `logged`, `capturing`). The templates and the damage meter show it in use.

## The UI side

```tsx
import { type CharacterProps, definePlugin, usePlugin, usePluginEvents } from '@nosvibebot/plugin-sdk'
import { Button } from '@nosvibebot/ui'
import styles from './styles.module.css'

function Tab({ client }: CharacterProps) {
  const plugin = usePlugin()
  usePluginEvents<MyEvent>({ clientId: client.id }, (event) => { /* what `character.emit` sent */ })
  return <Button onClick={() => plugin.call('hello', undefined, client)}>Hello</Button>
}

export default definePlugin({ characterTab: { Tab } })
```

`definePlugin` says what the plugin shows, and so where:

| `definePlugin` | Where |
|---|---|
| `page` | a page of its own, under **Plugins** in the sidebar: `#plugins/<id>` |
| `characterTab: { Tab, Mark? }` | a tab of every character's page, after its own tabs |
| `settings` | with the plugin, on the page where plugins are turned on and off |

`Mark` stands next to the tab's label for as long as the character's page is open,
whichever tab is. It is for a sign that something goes on, and for what must go on while
another tab is looked at.

The UI talks to its own Rust side:

- `usePlugin().call(method, params?, client?)` is answered by `Plugin::call`. With a
  `client`, `call.character()` is the character of that client. It fails with what the
  plugin said, after 10 seconds, or if the plugin does not run.
- `usePluginEvents(about, onEvent, onMissed?)` hears what the Rust side emits: `{}` for
  what a `Host` emits, `{ clientId }` for what a `Character` emits, `undefined` to hear
  nothing. Events that come faster than the window takes them are dropped, and `onMissed`
  is told how many (0 when the window fell behind and cannot say yet whether any of the
  plugin's were among what it lost: read again what can be read again).

What a method takes and answers, and what an event is, is between the two sides of one
plugin. The types NosVibeBOT has a name for (`ClientInfo`, `Packet`, `PacketRule`,
`LogLine`, ...) are exported by `@nosvibebot/plugin-sdk`.

**Imports.** Anything: `@nosvibebot/plugin-sdk`, `@nosvibebot/ui`, React, the files of the
plugin's own folder, and the packages of the window. To use another npm package, add it to
the window (`pnpm --filter @nosvibebot/app add <package>`); a plugin imports it as the window
does.

**Looks.** `@nosvibebot/ui` has the parts the window is made of (`Button`, `Chip`, `Field`,
`Select`, `Search`, `Toolbar`, `Segmented`, `Switch`, `Notice`, `Empty`, `Icon`). Lay them
out with a CSS module of the plugin's own and the variables of `packages/ui/src/tokens.css`
(`var(--surface)`, `var(--muted)`, `var(--radius-lg)`, ...), and the plugin looks like the
rest of NosVibeBOT.

**When it breaks.** Every place a plugin shows something is in an error boundary: what
breaks there is replaced by a line that says so, and the rest of the window goes on. A
plugin that stopped shows why in its place and on the Plugins page; turning it off and on
again starts it anew.

## Before a pull request

```
cargo xtask plugin check                  # it can be built into NosVibeBOT
cargo test -p nosvibebot-plugin-my-plugin
pnpm lint && pnpm typecheck && pnpm test:ui
```

`plugin check` says whether `plugin.toml` reads, whether the crate is named after the
folder (`nosvibebot-plugin-<id>`) and depends on the plugin API of this repository, whether
there is a `ui/index.tsx` when there is a `ui/` folder, and whether `plugins/registry` is
up to date.

## How it is put together

- `plugins/*` are members of the Cargo workspace. `plugins/registry` lists them and is
  written by `cargo xtask sync-plugins`; a test fails when it is not what the folders give.
- The templates are `plugins/_template-tab`, `_template-page` and `_template-background`:
  compiled, tested and type-checked like plugins, but not built into NosVibeBOT.
- The runtime (`crates/runtime/src/runtime/plugins.rs`) is the host: it runs each plugin's
  tasks, catches their panics, gives back what a stopped plugin held, and implements
  `HostApi` over the rest of NosVibeBOT.
- Which plugins there are and what each is doing is told to the window by the runtime. The
  window finds the UIs with `import.meta.glob('plugins/*/ui/index.tsx')`
  (`apps/nosvibebot/src/plugins/uis.ts`), and draws the sidebar and the tabs from what each
  `definePlugin` gives.
- Plugins compile against the API as it is. Whoever changes `nosvibebot-plugin-api` fixes
  every plugin in the same pull request. There is no promise of stability to code outside
  this repository; that promise is only made for the [tool API](TOOL_API.md).
