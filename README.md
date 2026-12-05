<div align="center">

<img src="assets/logo.png" alt="" width="80" height="80" />

# NosVibeBOT

**The free, open-source bot and toolbox for NosTale. Free today, free forever.**

[![Discord](https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Fdiscord.com%2Fapi%2Finvites%2F8FB8nFfYD7%3Fwith_counts%3Dtrue&query=%24.approximate_presence_count&suffix=%20online&label=Discord&logo=discord&logoColor=white&color=5865F2&style=for-the-badge)](https://discord.gg/8FB8nFfYD7)
[![License: MIT](https://img.shields.io/badge/license-MIT-f5b83d?style=for-the-badge)](LICENSE)
[![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D4?style=for-the-badge&logo=windows&logoColor=white)](#run-and-build)

![Rust](https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust&logoColor=white)
![Tauri](https://img.shields.io/badge/Tauri%202-24C8D8?style=flat-square&logo=tauri&logoColor=white)
![React](https://img.shields.io/badge/React-20232A?style=flat-square&logo=react&logoColor=61DAFB)
![TypeScript](https://img.shields.io/badge/TypeScript-3178C6?style=flat-square&logo=typescript&logoColor=white)
![C++20](https://img.shields.io/badge/C%2B%2B20-00599C?style=flat-square&logo=cplusplus&logoColor=white)
![Luau](https://img.shields.io/badge/Luau-00A2FF?style=flat-square&logo=lua&logoColor=white)

<br />

<a href="https://discord.gg/8FB8nFfYD7">
  <img src="https://img.shields.io/badge/Join%20our%20Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Join our Discord" height="60" />
</a>

**Players, developers, ideas and help: it all happens on [Discord](https://discord.gg/8FB8nFfYD7).**

[Docs](#documentation) · [Contribute](#-contribute) · [Run and build](#run-and-build)

<br />

<img src="assets/screenshot.png" alt="NosVibeBOT: a character's route on the map, with its points and walking settings" width="900" />

</div>

## Features

- 🎯 **Bot**: routes across maps, combat, skills, potions and drops, on as many game clients as your PC runs.
- 🧩 **Macros**: build routines step by step, for one character or several playing together. They run in a sandbox.
- 🔌 **Plugins**: parts of the app you can turn off, such as the damage meter.
- 🛠️ **Tool API**: your own programs, in any language, use NosVibeBOT over a local WebSocket.
- 🔄 **Survives game updates**: what NosVibeBOT knows about a client version is a JSON layout you can edit in the app.
- 🔒 **Local only**: no server, no account, no sign-in. Everything stays on your PC.

## 💛 Free forever, and built together

NosVibeBOT is the only free bot in the NosTale community, and it will stay that way: no subscription, no paid tier, no account.
Everything is MIT.

That is an opportunity for developers. Through the [Tool API](docs/TOOL_API.md) you can build your own tools on top of NosVibeBOT,
and sell them if you like. Players who use them do not pay a monthly fee for the bot underneath, so your tool is the only thing they
pay for, which makes it a far easier sell than anything built on a paid bot.

The more people build on it, the better it gets for everyone. **[Help make NosVibeBOT a real alternative to the paid
bots.](#-contribute)**

## Download

**[Download NosVibeBOT-Setup.exe](https://github.com/NosVibeCommunity/NosVibeBOT/releases/latest/download/NosVibeBOT-Setup.exe)**
and run it. NosVibeBOT installs itself without asking for an administrator, and updates
itself from then on. It asks for administrator rights when it starts, to inject game clients.

On its first start it asks which version you want to use:

- **Stable** (recommended): tested releases. Updates less often, and everything should just work.
- **Dev**: the newest features first, released as they are made. Things may break, and you help find what does.

Switch at any time in **Settings → General → Updates**. Going back from Dev to Stable can install an older version: your
configs stay, but features that are only in Dev go away. Every release is on the
[releases page](https://github.com/NosVibeCommunity/NosVibeBOT/releases).

## Run and build

To work on NosVibeBOT, build it from source.

**You need**: Windows 10 or 11, [Rust](https://rustup.rs) (stable, MSVC), Visual Studio 2022 with the C++ workload, CMake ≥ 3.24,
Node.js ≥ 22.13 and pnpm.

```sh
pnpm install
pnpm dev     # the UI's dev server, with the app showing it
pnpm build   # target/release/NosVibeBOT.exe: one file with the UI and the DLL inside
```

NosVibeBOT runs as administrator so it can inject any game client. Run `pnpm dev` from an **elevated terminal** to keep its output
where you typed.

## Documentation

| Document                                     | What it covers                                           |
| -------------------------------------------- | -------------------------------------------------------- |
| [Architecture](docs/ARCHITECTURE.md)         | How it is put together, and where each part lives        |
| [Macros](docs/MACROS.md)                     | The macro builder and the engine behind it               |
| [Plugins](docs/PLUGINS.md)                   | Writing a plugin                                         |
| [Tool API](docs/TOOL_API.md)                 | Writing a tool: every call and event                     |
| [Embedding](docs/EMBEDDING.md)               | A tool's page inside NosVibeBOT's window                 |
| [Game layouts](docs/LAYOUTS.md)              | Supporting a new game version, with no code              |
| [Security model](docs/SECURITY_MODEL.md)     | What NosVibeBOT trusts, and what keeps the rest apart    |
| [Game data](apps/dll/DATA.md)                | Where in the game client each piece of data comes from   |
| [Example tools](examples/tools)              | A tool to start from: the damage meter                   |

## 🤝 Contribute

**Developers are very welcome.** NosVibeBOT is a community project, and every pull request makes it a better free option for the
players. Good places to start:

- 🐛 **Fixes**: anything that breaks on your machine or your characters.
- 🔌 **Plugins**: a new part of the app, from a template in one command ([Plugins](docs/PLUGINS.md)).
- 🛠️ **Tools**: your own program on the [Tool API](docs/TOOL_API.md), free or paid.
- 🔄 **Game layouts**: a game update came out? A new layout keeps everyone playing ([Game layouts](docs/LAYOUTS.md)).
- 📖 **Docs** and ideas: anything that was hard to figure out is worth writing down.

Read [CONTRIBUTING.md](CONTRIBUTING.md) for the checks to run and how a change gets in, and say hi on
[Discord](https://discord.gg/8FB8nFfYD7) before you start something big. Found a security problem? Please report it privately, as
[SECURITY.md](SECURITY.md) says.

<div align="center">

<a href="https://discord.gg/8FB8nFfYD7">
  <img src="https://img.shields.io/badge/Join%20our%20Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Join our Discord" height="48" />
</a>

</div>

## License

[MIT](LICENSE): the app, the DLL, the plugins, the crates, the packages and the examples. [NOTICE](NOTICE) lists what NosVibeBOT is
built with.
