# Example tools

Programs that use NosVibeBOT through the [tool API](../../docs/TOOL_API.md). A tool
registers with the fewest permissions it needs, and keeps the token NosVibeBOT gives it next
to itself (`*.token`, which git ignores).

| Example | Language | Permissions | What it does |
| ------- | -------- | ----------- | ------------ |
| [`damage-meter`](damage-meter) | TypeScript, Node 22.18+, no packages to run | `game.read`, `packets.read`, `ui.embed` | The damage of every character on the map, on a page shown in NosVibeBOT's window under External tools ([EMBEDDING.md](../../docs/EMBEDDING.md)). The same as NosVibeBOT's built-in plugin of that name, as a program of its own. |

Run NosVibeBOT with its window open, start the example, and answer the question NosVibeBOT
asks: it shows the program (for a script, its interpreter) and what it wants to do. The
next start asks nothing. Under **Plugins → External tools** you can take it back.

```sh
node examples/tools/damage-meter/src/main.ts
```

It does not connect a game client: it works with the clients NosVibeBOT is connected to
already (a tool that should connect them itself asks for `clients.inject`).

The examples are yours to start from: MIT, like everything here.
