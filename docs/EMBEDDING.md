# A tool's page inside NosVibeBOT

A [tool](TOOL_API.md) can show a page of its own inside NosVibeBOT's window, under
**External tools** in the sidebar, next to NosVibeBOT's own pages. The page looks like
NosVibeBOT (it gets the window's theme), can name what it shows, put a mark next to its name
in the sidebar and show a short message. It is still the tool's page and not NosVibeBOT's:
the window says so above it, and the page can reach nothing of NosVibeBOT.

- [How it works](#how-it-works)
- [The URL](#the-url)
- [Writing the page](#writing-the-page): `@nosvibebot/embed`
- [The messages](#the-messages)
- [What a page cannot do](#what-a-page-cannot-do)
- [Why a frame cannot reach NosVibeBOT](#why-a-frame-cannot-reach-nosvibebot)
- [The isolation check](#the-isolation-check)

The example [`examples/tools/damage-meter`](../examples/tools/damage-meter) is such a
tool, in TypeScript on Node: the damage every character on the map deals, on a page of its
own.

---

## How it works

```
NosVibeBOT's window ── <iframe sandbox> ── http://127.0.0.1:<port>/  ←── the tool's program
        │                 postMessage: theme, title, badge, toast        │
        │                                                                │ WebSocket
NosVibeBOT (runtime) ←─────────────────── tool API ─────────────────────────┘
```

1. The tool's **program** serves its page on `127.0.0.1`, on a port of its own, and
   registers with the tool API, naming the page as `ui` and asking for `ui.embed`:

   ```json
   { "id": 1, "method": "tool.register", "params": {
     "id": "damage-meter", "name": "Damage meter", "version": "1.0",
     "permissions": ["game.read", "packets.read", "ui.embed"],
     "ui": "http://127.0.0.1:52817/"
   } }
   ```

2. The player allows it, as any tool. The question names `ui.embed`: "Shows a page of
   its own in this window".
3. While the program is connected, the tool shows under **External tools** in the
   sidebar. Opening it shows the page in a frame, under a header with the tool's name, the
   words "A program on this PC, not part of NosVibeBOT", and a button that opens the page in
   a window of its own.
4. The page **gets the game from its own program**, not from NosVibeBOT: the program
   reads it through the tool API (with the permissions the player gave it), and the page
   fetches it from the program, as the example does at `/state`. NosVibeBOT gives the page
   its theme and nothing else.

A frame stays loaded while the player looks at another page, so the page keeps its state
and can keep a badge up to date. It ends when the program disconnects or the player
removes the tool; a new connection of the tool is a new page, loaded anew.

## The URL

`ui` must be

- `http://127.0.0.1:<port>/…`: the address of this machine, by number. Not `localhost`
  (which other programs may answer for), not https, not another host, no user name or
  password, 2048 characters at most;
- **served by the process that registers.** NosVibeBOT asks Windows which process listens
  on that port (the TCP table, `crates/clients/src/peer.rs`), and the answer must be the
  process at the other end of the tool's own connection, and no other process may listen
  there too (on `0.0.0.0` or `::`, say). A tool cannot name a page some other program serves.

Otherwise `tool.register` fails with `invalid_params`, and the message says why. NosVibeBOT
asks Windows again each time the window opens the page: a page whose port was taken over by
another program is not shown.

This says which page the window opens, and no more. Once open, the page can take its frame
to another address of `127.0.0.1` (the window allows frames of no other host), and what is
shown there sits under the tool's name. It is still a sandboxed frame of another origin,
which can reach nothing more, and the window does not take its messages: they come from an
origin that is not the page's.

Listen on `127.0.0.1` (port `0` lets Windows choose a free one) from the same process that
holds the WebSocket. A script that starts a separate web server cannot use `ui`.

What the server tells its page of the game, it tells whoever asks it on that port. Answer
only requests whose `Host` is `127.0.0.1:<port>`: a website that points a name of its own
at `127.0.0.1` asks with that name (the example answers others `421`).

## Writing the page

[`@nosvibebot/embed`](../packages/embed) is one file of JavaScript, with no dependencies,
under MIT: copy `packages/embed/src/embed.js` next to your page and serve it
with it.

```html
<script type="module">
  import { connect } from './embed.js'
  const nosvibebot = connect() // puts the theme on the page as --np-* custom properties
  nosvibebot.setTitle('2 characters')
  nosvibebot.setBadge(1) // next to the tool's name in the sidebar; null for none
  nosvibebot.toast('Mira is low on HP', 'bad') // 'info', 'good' or 'bad'
  nosvibebot.onVisibility((visible) => {
    /* the page is kept loaded while hidden: slow down here */
  })
</script>
```

Use the theme with a fallback, so the page also works in a browser:

```css
body { background: var(--np-panel, #111); color: var(--np-text, #eee); font-family: var(--np-font-ui, system-ui); }
```

The tokens are those of NosVibeBOT's own pages (`packages/ui/src/tokens.css`): `shell`,
`panel`, `surface`, `card`, `card-hi`, `elevated`, `line`, `line-soft`, `line-hi`, `text`,
`muted`, `faint`, `accent`, `accent-hi`, `accent-ink`, `go`, `go-ink`, `warn`, `bad`,
`radius-sm` to `radius-xl`, `font-ui`, `font-display`, `font-mono`. Ignore one you do not
know; new ones may come.

Outside NosVibeBOT (in a browser, or in the tool's own window), `connect()` finds no window
and every call does nothing.

## The messages

What `@nosvibebot/embed` does, for those who write the page without it. Every message is an
object sent with `postMessage`, and carries `nosvibebot: 1`, the version of the messages.

The page sends to `window.parent`:

| `type`     | Fields | |
| ---------- | ------ | --- |
| `ready`    | | The page listens. The window answers with `theme` and `visibility`. |
| `title`    | `title`: string or `null` | Next to the tool's name in the header: one line, 80 characters at most. |
| `badge`    | `badge`: string, integer 0–9999, or `null` | Next to the tool's name in the sidebar: 8 characters at most. |
| `toast`    | `text`: string, `tone`: `info`, `good` or `bad` | Shown for a few seconds under the tool's name, three at most at a time: 200 characters at most. |
| `navigate` | `route`: one or two strings | Goes to a page of the window (`["party"]`, `["party", "<client>"]`), and only while the page is seen. |

The window sends to the page:

| `type`       | Fields | |
| ------------ | ------ | --- |
| `theme`      | `scheme`: `dark`, `tokens`: `{ name: value }` | The look of the window, after `ready`. |
| `visibility` | `visible`: boolean | After `ready`, and whenever the page is shown or hidden. |

The window takes a message only from the frame of that tool, and only from the origin of
its page. Text with control characters or with characters that turn text around
(right-to-left marks and the like) is not shown, nor is anything longer than its limit; a
message the window does not take is not answered. The page takes a message only from
`window.parent`, and `@nosvibebot/embed` only from NosVibeBOT's origins (`http://tauri.localhost`,
or `http://localhost:<port>` in development).

## What a page cannot do

It is a web page in a frame of another origin, with less than a web page usually has:

- **No call to NosVibeBOT, and no data from it**: the frame can reach neither the window's
  page nor NosVibeBOT's commands (below), and the tool API refuses it. Everything about the
  game comes from the tool's own program, which the player allowed.
- The frame runs scripts, sends forms and keeps its own storage
  (`sandbox="allow-scripts allow-forms allow-same-origin"`). It opens no popup or new
  window, cannot move the window to another address, and shows no dialogs
  (`alert`, `confirm`, `print`).
- Camera, microphone, location, screen capture, the clipboard, full screen, payments, USB,
  serial, HID, Bluetooth and MIDI are denied, whatever the page asks for.
- The page is not told what page of NosVibeBOT it sits in (`referrerpolicy="no-referrer"`).

What it keeps is what its own program has: it may fetch from the program, and from the
Internet, as the program itself may. NosVibeBOT's own page reaches nothing beyond the app
(its CSP); a tool's page is the tool's, and the player allowed the tool.

"Open in its own window" opens the page in a separate window of NosVibeBOT's process: that
window has no command of NosVibeBOT at all, cannot leave the page's origin, opens no other
window and downloads nothing. Its title says it is the tool's, and it closes when the
connection whose page it shows ends. What WebView2 asks the player itself (a camera, say)
it asks there as in any browser.

## Why a frame cannot reach NosVibeBOT

NosVibeBOT runs as administrator, and its window can call commands that matter (turning
plugins off, injecting a client, opening files the player picks). The page of a tool runs inside
that window, so what stands between the two is the line this feature rests on.

- **Another origin.** The page is at `http://127.0.0.1:<port>`; NosVibeBOT's own page is at
  `http://tauri.localhost` (a release) or `http://localhost:5173` (development). The
  browser keeps them apart: the frame cannot read the window's page, its address or its
  objects, and the window does not reach into the frame either.
- **Commands are for NosVibeBOT's origin only.** On Windows, Tauri runs its scripts in
  every frame, so a page sees `__TAURI_INTERNALS__`, even with the key that commands
  carry. That does not get it through: every command of NosVibeBOT is allowed to the window
  `main` for its own origin alone (`URL: local` in
  `apps/nosvibebot/src-tauri/capabilities/default.json`), and Tauri refuses a call from
  any other, with or without the key. The message channel of WebView2, Tauri's fallback,
  does not carry a frame's calls at all.
- **The window allows frames of `127.0.0.1` only** (`frame-src http://127.0.0.1:*` in
  `apps/nosvibebot/src-tauri/tauri.conf.json`), cannot itself be put in a frame
  (`frame-ancestors 'none'`), and allows no remote origin a capability
  (no `remote` in it). A test (`a_frame_cannot_be_one_of_the_windows_own_pages`,
  `apps/nosvibebot/src-tauri/src/commands/mod.rs`) fails if one of these changes.
- **The development server** sends `frame-ancestors 'none'` and `X-Frame-Options: DENY`,
  answers no other origin (`cors: false`, `apps/nosvibebot/vite.config.ts`), and the page
  refuses to run in a frame (`apps/nosvibebot/src/main.tsx`): otherwise a tool's page could
  load the window's own page inside its frame, where it would be of NosVibeBOT's origin.
- **Nothing waits for the window to fetch it.** Tauri keeps a message of a channel of
  8 KiB or more for the page to fetch, by a number that counts up, through a command its
  ACL does not check (Tauri 2.13), which a frame holding the key could call. NosVibeBOT
  sends every update in pieces below that size, which Tauri hands to the window's own
  page (`apps/nosvibebot/src-tauri/src/commands/subscriptions.rs`), so there is never
  anything to fetch.
- **The game's images** (`http://gameimage.localhost/…`) are served to NosVibeBOT's origin
  only: the window asks for each with `crossorigin`, and a request from another origin, or
  from none, is refused. A frame cannot even tell which images there are.
- **The tool API refuses the window.** A connection from a process that descends from
  NosVibeBOT's own (its WebView2) is closed before anything is read from it.

What it does not change: a page can show the player whatever it likes, under the tool's
name, and the player can be fooled by it as by any program they run. That is why the
window says above it that it is not NosVibeBOT, and why `ui.embed` is a permission the
player is asked for.

## The isolation check

[`scripts/isolation-check`](../scripts/isolation-check) is a tool whose page tries every
door it knows from inside the window: reading the window, NosVibeBOT's commands without the
key, with a wrong one, with Tauri's own `invoke` and over the message channel, the data
Tauri keeps for the window to fetch, opening a window, moving the window, reading
NosVibeBOT's page and the game's images, and the tool API. Run it against a
debug **and** a release build whenever Tauri or WebView2 changes, or anything in the
list above:

```sh
node scripts/isolation-check/check.mjs
```

Allow it in NosVibeBOT, open **External tools → Isolation check**, and read the terminal.
It ends with "Everything held." and exits 0, or names what got through and exits 1.
