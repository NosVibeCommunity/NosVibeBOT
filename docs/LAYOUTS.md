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

