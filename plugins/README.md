# Plugins

Built-in parts of NosVibeBOT the player can turn off, one folder each. How to write one is in
[docs/PLUGINS.md](../docs/PLUGINS.md). In short: `cargo xtask plugin new <id>` (with
`--tab`, `--page` or `--background`) starts one from a template, and `pnpm dev` shows it.

| Plugin | What it is |
|---|---|
| [`damage-meter`](damage-meter) | The damage of every character on the map, on a page |
| [`mobbing`](mobbing) | Damage contribution per monster, with farming session stats |

`_template-tab`, `_template-page` and `_template-background` are what a new plugin starts
from, and `registry` is the generated list of plugins (`cargo xtask sync-plugins`).

## Trust

A plugin is compiled into NosVibeBOT and runs with everything NosVibeBOT can do. It is trusted
like the rest of the app: the review of its pull request is what lets it in, and nothing
else holds it back once it is merged.

Logic from somebody who is not trusted that far does not belong in a plugin. It belongs in
a **macro**, which is sandboxed ([docs/MACROS.md](../docs/MACROS.md)), or in a **tool**,
which is another process and asks the player for what it wants
([docs/TOOL_API.md](../docs/TOOL_API.md)).

## What NosVibeBOT does for a plugin

- A plugin that panics, or whose `run` fails, stops alone: the app, the bots and the other
  plugins go on. It is shown as stopped, with why, until it is turned off and on again.
- What a stopped plugin held is given back: the packets it captured are no longer captured,
  the packets it had dropped pass again. What it kept of NosVibeBOT in a task of its own is
  refused from then on, and so is what it kept of a character that left the game.
- A call from its UI is given 10 seconds, ends with the plugin, and is about the character
  the UI showed: not about whoever plays on that game client by the time it arrives.
- What it shows stands in an error boundary of its own.
