# Security model

NosVibeBOT runs as administrator, loads a DLL into another program, and takes code and data
from other people: plugins, macros, configs, layouts, tools. This page says what it trusts,
what it does not, and what keeps the two apart. To report a hole in any of it, see
[SECURITY.md](../SECURITY.md).

## What is at stake

- **The PC.** NosVibeBOT is an elevated process. Anything that could make it open a file,
  start a program or load code of somebody else's choosing would hand that somebody the
  machine.
- **The game account.** Whoever can act through NosVibeBOT can play the character, talk in
  its name, and read its chat.

NosVibeBOT itself holds no password and no session of the game: it never sees the login.
It listens on this machine only. It goes online for three things, all read-only and over HTTPS:
Gameforge's patchlist (`spark.gameforge.com`), to tell an official game client from a
private server's; the member counts of the Discord invite shown in the sidebar; and the
GitHub releases of `NosVibeCommunity/NosVibeBOT`, for its updates (the feed of the player's
channel, then the package it names, checked against the SHA-256 in the feed). Nothing about
the player is sent with any of them.

## Who is trusted with what

| | Runs as | Trusted | Kept in bounds by |
| --- | --- | --- | --- |
| The app (shell, runtime, UI) and the DLL | administrator; the DLL inside the game | Fully | Review of this repository |
| **Plugins** (`plugins/*`) | Part of the app | Fully, once merged | Review of this repository, like the rest of the app. **Not a sandbox** ([plugins/README.md](../plugins/README.md)). |
| **Macros**, also from other players | A Luau sandbox in the app | Not at all outside the game; inside it, as far as the player who runs them | The sandbox: no files, processes, network or loading of code; limits on memory and time ([MACROS.md](MACROS.md)) |
| **Configs and sets**, also from other players | Data | Not at all | Parsed into typed values; an id is never a path |
| **Layouts** | Data that tells the app and the DLL where to read and what to call in the game | **Like code.** A wrong layout crashes the game; a hostile one could do worse inside it | Validated against the client before use; only from the player's own folder. Layouts fetched from anywhere will have to be signed. |
| **Tools** (other programs on this PC) | Their own process, usually not elevated | Only with what the player allowed each of them | Registration, consent, permissions (below) |
| **A tool's page** in NosVibeBOT's window | A frame of the window, of another origin | Not at all | The origin, the capability bound to NosVibeBOT's own origin, the sandbox of the frame ([EMBEDDING.md](EMBEDDING.md)) |
| Web pages | A browser | Not at all | Refused by origin, unless served from this machine; then a tool like any other |
| Other machines | | Not at all | Nothing listens beyond `127.0.0.1` / `[::1]`, and other addresses are refused at start |

## The window

The UI is a web page in a WebView2 window of an elevated process, so what that page can
ask of the app is the line that matters most.

- Every Tauri command is named in `apps/nosvibebot/src-tauri/build.rs` and allowed to the
  window `main` alone (`capabilities/default.json`); a test holds the lists together. A
  command that is not listed cannot be called by anything.
- The window shows NosVibeBOT's own page, and frames of tools' pages: the content security
  policy allows frames of `http://127.0.0.1` only (`frame-src http://127.0.0.1:*`), no
  remote scripts and no connection but to the app, and forbids being framed
  (`frame-ancestors 'none'`). No remote origin is given a capability.
- What plugins show is part of that page, reviewed with them. What a tool shows
  (`ui.embed`) is a page of another origin in a sandboxed frame. Tauri puts its scripts in
  that frame too, but its commands answer NosVibeBOT's own origin only, and the tool API
  refuses the window's processes; the isolation check (`scripts/isolation-check`) shows
  it against a real build. A tool's page gets the theme and nothing else
  ([EMBEDDING.md](EMBEDDING.md)).
- Some commands of the window take a path (opening a game executable to check a layout
  against). That is the player's own choice in the player's own window, and the reason no
  such command is ever offered to a plugin or a tool.

## The tool API

The tool API lets a program without rights use one that runs as administrator. It is
therefore held to the game:

1. **No method takes a path, a file or a command, and none ever may.** What a tool can
   reach through NosVibeBOT is the game client and nothing else on the PC.
2. **A tool says who it is before anything else** (`tool.register`). Until then a
   connection is told the version and the list of methods, and nothing of the game.
3. **NosVibeBOT checks who is asking.** It asks Windows which process holds the other end
   of the connection (the TCP table, `crates/clients/src/peer.rs`) before it reads a word
   from it, and shows the player that program, next to what the tool calls itself. A
   connection whose process cannot be told is closed.
4. **The player allows it, in NosVibeBOT's own window**: the program, and the list of
   permissions, all or none. The question cannot be answered by the tool, and its yes is
   held back for a moment after it shows.
5. **A token** says "this is the tool you allowed" the next time: 256 random bits, told
   once, kept by NosVibeBOT as a hash. It is good only together with the same program file
   (by its contents) and for the same permissions or fewer; otherwise the player is asked
   again and told why.
6. **Every call is checked** against what the tool was allowed
   (`crates/runtime/src/tools/methods.rs`), every topic too. `METHODS` in
   `crates/tool-api` names the permission of each method, and a method that is not in it
   does not exist.
7. **The player can take it back** at any time (Plugins → External tools); connections of
   that tool are closed at once, with what was on its way to them. A call already under
   way finishes, unanswered.
8. **What a tool may do is bounded too**: one registration at a time per connection, one
   question at a time per tool id and two per program, a minute's rest for the program after a no, 64
   calls at once per connection, and ten seconds to become a websocket.

What this is good for, and what not:

- It **does** stop a program from using the game behind the player's back, a web page
  from driving it, and a tool that was allowed to read from sending packets.
- It **does not** protect against malware that already runs as the player. Such a program
  can read a tool's token from its file, and needs no NosVibeBOT to do harm. The token is
  not a secret from the player's own account, and is not meant to be.
- For a script, the program Windows names is the interpreter. The player sees
  `python.exe`, and the token tells one script from another.
- A tool that was allowed `packets.send` or `game.act` can do in the game whatever the
  player could. The permissions say what a tool may touch, not that it is harmless.

## The game client and the DLL

- The DLL talks to the app over one named pipe, which only the player's own account,
  administrators and SYSTEM can open (`crates/link/src/listener.rs`), and the app checks
  which process is at the other end of each connection.
- The DLL carries out a fixed list of methods (`crates/link/src/api.rs`). It reads the
  game with fault-safe copies and refuses a client its layout does not fit, rather than
  reading at offsets that may be wrong.
- The DLL that is injected is the one compiled into the app, written out under a name
  that carries its hash.
- The development switch that loads an arbitrary DLL (`--inject-test`) exists only in
  builds with the `dev-tools` feature, which a release is built without.

## Known limits

- **The UI is elevated.** A hole in WebView2 that a page could use would be a hole in an
  administrator process. NosVibeBOT shows its own page and, in frames, pages of tools the
  player allowed with `ui.embed`, served from this machine; a hole in the frame's isolation
  would let such a page call NosVibeBOT's commands, so `ui.embed` is asked for like any
  other permission; the
  lasting fix is an unelevated window with a small elevated helper, which the runtime's
  independence from Tauri keeps possible.
- **Plugins are not sandboxed.** Their review is the boundary.
- **Layouts are trusted like code**, and so are only ever the player's own files.
- **Updates are as trustworthy as the releases of the repository.** They are not
  code-signed yet: whoever could publish a release of `NosVibeCommunity/NosVibeBOT` could
  ship code to every player. Anybody with write access to the repository can publish one,
  so only maintainers have it. The release workflow refuses anybody else, and any branch but
  `main` or `dev`, but that guards against mistakes, not against a writer; the `release`
  environment can require a maintainer's approval as well.
- **The installed files are the player's to change.** NosVibeBOT is installed per user, in
  `%LocalAppData%\NosVibeBOT`, and runs as administrator from there; so does Velopack's
  `Update.exe` when NosVibeBOT installs an update. A program that runs as the player can
  change those files, or the downloaded packages, and have its code run as administrator
  the next time NosVibeBOT starts or updates. Installing for all users, under
  `Program Files`, would close that, at the cost of an administrator for the setup and for
  every update.
- **Nothing here hides NosVibeBOT from the game or its publisher.** That is not a goal.
