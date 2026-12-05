# Game layouts

How NosVibeBOT knows a version of the game client, and what to do after a game update.

Nothing about the client's internals is built into NosVibeBOT or the DLL. The DLL only knows
*what* it needs — the names and types in `apps/dll/src/game/layout/layout.def`: the globals
and routines it finds by code signature, the Delphi classes it relies on, their field
offsets and a few constants. The values are a **layout**, a JSON document
(format: `apps/dll/src/game/layout/spec.hpp`), one **per version of the game executable**
(its file version, e.g. `0.9.3.3261`): the file `layouts/<version>.json` in the data
folder. Players can change these files and add new ones themselves, so a game update
does not need a new NosVibeBOT.

1. NosVibeBOT reads the file version of every client's executable and takes the layout of
   exactly that version, or else the one of the **highest** version there is a file for
   (`crates/clients/src/layouts.rs`). The folder is read again whenever a file in it changes;
   no restart is needed. `note` entries are for people and are left out of what the DLL gets.
2. NosVibeBOT reads not-injected clients with the layout, and hands it to each DLL as its
   first call (`layout.load`). Until then the DLL answers `layout_missing`; injecting needs
   a layout.
3. The DLL validates the layout against the live client (every signature must match
   exactly once, every class keep its size, every field fit its class) and answers
   `unsupported_client`, listing each failed check, instead of reading a client that does
   not match. A layout that works stays for the life of the game process.
4. The UI warns on a client whose version has no layout of its own (the highest
   one is used, which may not fit).

The layouts NosVibeBOT is built with (`crates/clients/layouts/*.json`) are written to the
folder when it starts, where there is no file for their version yet: a file the player
changed is never replaced.

**Settings > Game layouts** in the app edits them: each entry (with notes on where in the client it
came from), duplicate a layout under a new version, import JSON. **Check**
validates the draft against the executable of a running client (or any game executable on
the PC) and shows the result per entry; **Probe** finds where a pattern occurs (and what
its operand points at) or a class's VMT and size.

After a game update: open the latest layout, **Check** it against the new client, fix what
fails (verifying each value in Ghidra), and **Save as** the new version. The file can then
be passed on to other players, who drop it into their `layouts` folder. Offline, the same
check runs from the command line:

```sh
pnpm check:client "C:\path\to\NostaleClientX.exe" layout.json   # --all lists every field
pnpm check:client --template > layout.json                          # every entry, no values
```

What no check can prove is that an offset *inside* an unchanged-size class is still right,
so re-check the fields of any class the update touched. Adding an entry to `layout.def`
means adding it to the layouts (the editor's **Add missing** does that).

## Making a layout with an AI agent

A coding agent (Claude Code, Codex, Cursor and others) can do most of the work of a new
layout when it can look into the game client. [REA](https://github.com/morluto/rea)
("Reverse Engineer Anything") gives it that: decompiling, searching for byte patterns,
following references, reading the classes of a Windows executable. The agent starts from
the newest layout, finds again in your client what each failing entry points at, and
checks the result until every entry passes. You review it and keep it.

Only analyse the game client installed on your own PC, and share the layout, never the
client's files or code.

### 1. What you need

- A clone of this repository, so the agent can read how layouts work and run the check:
  see [CONTRIBUTING.md](../CONTRIBUTING.md#build-it) for what building takes.
- [Node.js](https://nodejs.org) (the repository needs it anyway).
- [Ghidra](https://ghidra-sre.org) 12.2 or newer, and a 64-bit JDK 25 or newer: REA's
  decompiler on Windows. REA does not install them.
- The version of your client: in PowerShell,
  `(Get-Item "C:\path\to\NostaleClientX.exe").VersionInfo.FileVersion`.

### 2. Install REA

From a folder outside the game's folder and outside the repository:

```powershell
$env:GHIDRA_INSTALL_DIR = "C:\tools\ghidra_12.2_PUBLIC"   # where you unpacked Ghidra
$env:JAVA_HOME = "C:\Program Files\Java\jdk-25"          # where the JDK is
npx rea-agents setup
```

Setup shows which agents it found and what it will change, and asks before it writes
anything. Choose your agent, then restart it. Set the two variables for good (System
Properties → Environment Variables) so the agent sees them too. Check that everything is
ready:

```powershell
npx rea-agents@latest doctor --provider ghidra
```

### 3. Ask the agent

Open the agent in the repository's folder and give it this prompt, with your client's
path and version filled in:

```text
Make a NosVibeBOT game layout for my game client, using the REA tools.

Client: C:\path\to\NostaleClientX.exe
Version: 0.9.3.XXXX   (its file version)

First read docs/LAYOUTS.md, apps/dll/src/game/layout/layout.def (every entry and its type),
apps/dll/src/game/layout/spec.hpp (the JSON format) and the layout of the highest version in
crates/clients/layouts/. Copy that layout to crates/clients/layouts/<version>.json and work
on the copy.

Then, until every entry passes:
1. Run `pnpm check:client "<client>" crates/clients/layouts/<version>.json --all` and take the entries that fail.
2. For each one, open the client with REA and find again what the entry points at. Its "note"
   says where it was found: a packet handler, a routine, what the code does there. Start from
   the old pattern (search for it, then for shorter parts of it), follow the references around
   it, and decompile to confirm it is the same code.
   - globals: a pattern that matches exactly once, with ?? for every address and for every
     byte that differs between builds; "operand" is the byte at which the address starts.
   - functions: a pattern of the routine's first instructions, matching exactly once.
   - classes: the Delphi class name, and the instance size from its VMT.
   - fields: the offset, confirmed by the code that reads or writes it, in the class named in
     layout.def.
   - constants: confirmed by the code that compares with them.
   Update each entry's "note" with where you found it in this version.
3. Never guess. An entry you cannot confirm keeps its old value, and you tell me which and why.

Also re-check the fields of every class whose size changed: the check cannot tell a field that
moved inside a class of the same size.

Do not change the client's files, do not run or inject the game, and do not copy the client's
code or data anywhere but the patterns of the layout. When you are done, show me the output of
the check and list every entry you changed, with how you confirmed it.
```

### 4. Check it yourself

An agent's layout is a draft until it passes on your client:

- `pnpm check:client "C:\path\to\NostaleClientX.exe" crates/clients/layouts/<version>.json --all` passes for
  every entry.
- Import it in **Settings > Game layouts**, **Check** it against the running client, and
  **Save as** its version. Then play a little: the [smoke test](../CONTRIBUTING.md#smoke-test)
  lists what to try.
- A layout that works is welcome as a pull request (`crates/clients/layouts/<version>.json`),
  so the next players get it with NosVibeBOT.

