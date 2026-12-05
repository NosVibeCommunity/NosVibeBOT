# Changelog

What changed for players, plugin authors and tool authors. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Two things are versioned on
their own: NosVibeBOT and the tool API. The plugin API changes with the plugins of this
repository, which are fixed in the same pull request.

## Unreleased

The first open version of NosVibeBOT.

### Added

- **Bot**: routes across maps, combat, skills, potions and drops, on every game client of the PC.
- **Macros**: routines built step by step in the app, for one character or several, run in a Luau sandbox.
  They are listed in the sidebar, as a tree under Macros.
- **Plugins**: built-in parts of the app that can be turned off. The first is a damage meter.
  `cargo xtask plugin new <id>` starts one from a template.
- **Tool API 2**: a tool registers, the player allows it once, and every method and topic takes a permission.
  A tool may show a page of its own in the window (`@nosvibebot/embed`). A Rust client and a TypeScript example
  come with it.
- **Game layouts**: what NosVibeBOT knows of a client version is a JSON file, made, checked and saved in the app
  (Settings → Game layouts).
- **Official clients only, by default**: a client is read only when its files match Gameforge's patchlist.
  Another (a private server's) can still be injected, at the player's own risk.
- **Privacy**: made-up names for every character, or names of the player's choosing.
- A Discord button in the sidebar, with how many are online.
- **Installer and updates**: `NosVibeBOT-Setup.exe` installs NosVibeBOT without asking for an
  administrator, and NosVibeBOT updates itself from then on.
- **Stable and Dev**: on its first start NosVibeBOT asks which releases to follow. Settings → General
  changes it, with a warning before going back to an older version.

### Security

- The commands of the window are an allowlist, bound to NosVibeBOT's own page.
- The tool API listens on this machine only, and refuses NosVibeBOT's own window.
- Licensed under MIT.
