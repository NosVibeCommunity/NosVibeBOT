# Damage meter, as a tool

NosVibeBOT's built-in damage meter plugin (`plugins/damage-meter`), written as a third-party
tool instead: a program of its own, in TypeScript, that talks to NosVibeBOT through the
[tool API](../../../docs/TOOL_API.md) and shows its page inside NosVibeBOT's window under
**External tools** ([EMBEDDING.md](../../../docs/EMBEDDING.md)).

```sh
node examples/tools/damage-meter/src/main.ts
```

Node 22.18 or newer runs the TypeScript as it is: there is nothing to build and nothing to
install to run it. The first start asks the player in NosVibeBOT's window; the answer's
token is kept in `damage-meter.token`. If NosVibeBOT listens on another address
(`NOSVIBEBOT_API_ADDR`), start the tool with the same variable.

## What it does

The same as the plugin: a page with the damage every character on the map deals, as one
game client sees it, with its share, DPS, hits, critical rate, largest hit, kills and
deaths; pets and partners count for their owner. Each character has its portrait, as the
game shows it: `portraitIcon` of the map's players (`entities.list`), which the program
gets as a picture with `images.get` and serves to its page at `/portrait/<icon>.png`. **Seen by** picks the client, **Start**
and **Stop** turn its meter on and off, **Reset** forgets the counts, and a click on a
heading sorts. How the packets are read is in the plugin's README and in `src/meter.ts`.

It asks for

- `game.read`: which clients have a character in the game (`clients.list`, the topic
  `clients`), and who stands on the map (`entities.list`), for names and the owners of pets;
- `packets.read`: the topic `packets`, only the headers `su`, `die`, `revive` and `in`,
  and only while a meter is on;
- `ui.embed`: its page in the window.

## How it is put together

| File | |
|---|---|
| `src/main.ts` | The program: connects, registers, keeps a meter per client, and serves the page on `127.0.0.1` |
| `src/api.ts` | A small client of the tool API: calls, events, the token |
| `src/meter.ts` | What is counted, from the packets |
| `ui/index.html`, `ui/style.css` | The page, in NosVibeBOT's theme (`--np-*`, with fallbacks for a browser) |
| `ui/page.ts` | What the page does: asks the program for `/state`, and `POST`s `/switch` and `/reset` |
| `ui/table.ts` | The order of the table and how numbers are written |

The program sends the page's TypeScript as JavaScript, with the types taken out by Node
(`stripTypeScriptTypes`, which Node calls experimental and says so once). The page gets
`@nosvibebot/embed` from the program too, by an import map.

What changes the meter needs the header `X-Damage-Meter`, which a form of another website
cannot send, and every request must name the program's own address (`Host`), as
EMBEDDING.md asks.

## Checks

```sh
pnpm --filter @nosvibebot/example-damage-meter test        # node:test, no packages
pnpm --filter @nosvibebot/example-damage-meter typecheck
```

`pnpm test:tools` and `pnpm typecheck` at the root run them too.
