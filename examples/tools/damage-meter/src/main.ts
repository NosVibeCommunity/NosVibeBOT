// SPDX-License-Identifier: MIT
// Damage meter: how much damage every character on the map deals, counted from the
// packets of one game client, on a page shown inside NosVibeBOT's window under External
// tools. The same as NosVibeBOT's built-in plugin of that name, as a program of its own.
//
//   node src/main.ts            (Node 22.18 or newer: it runs TypeScript as it is)
//
// Asks for `game.read` (who plays where, who stands on the map), `packets.read` (the hits)
// and `ui.embed` (its page). This one process talks to the tool API and serves the page,
// on 127.0.0.1 (docs/EMBEDDING.md): the page gets the counts from it, never from NosVibeBOT.

import { readFileSync } from 'node:fs'
import { type IncomingMessage, type ServerResponse, createServer } from 'node:http'
import { stripTypeScriptTypes } from 'node:module'
import { fileURLToPath } from 'node:url'
import { type ClientInfo, NosVibeBOT, type ToolEvent } from './api.ts'
import { type Entity, type Event, Meter, type Snapshot, read } from './meter.ts'

const TOKEN = fileURLToPath(new URL('../damage-meter.token', import.meta.url))
const UI = new URL('../ui/', import.meta.url)
// Straight from the repository: nothing to install first.
const EMBED = fileURLToPath(new URL('../../../../packages/embed/src/embed.js', import.meta.url))
/** The packets that tell the meter something; only these are asked for. */
const HEADERS = ['su', 'die', 'revive', 'in']
/** How often the map is looked at to learn who is who, at most. */
const LOOK_EVERY_MS = 2000
/** How often it is looked at anyway, while the meter counts: names change when NosVibeBOT's Settings hide them. */
const REFRESH_EVERY_MS = 10_000

/** The meter of one game client, and what it takes to keep it. */
interface Tracked {
  meter: Meter
  /** The subscription to the client's packets, while the player wants the meter on (its clock stops meanwhile while
   * no character of the client is in the game). */
  subscription?: number
  looked: number
  /** The packets are taken one after the other, also while the map is being looked at. */
  queue: Promise<void>
}

let clients: ClientInfo[] = []
const tracked = new Map<string, Tracked>()
// Where NosVibeBOT listens: the address it was started with (NOSVIBEBOT_API_ADDR), as NosVibeBOT reads it.
const nosvibebot = await NosVibeBOT.connect(`ws://${process.env.NOSVIBEBOT_API_ADDR ?? '127.0.0.1:47800'}`)

/** The clients it can count through: a character in the game, and NosVibeBOT's DLL in it, which tells the hits. */
const playing = () => clients.filter((client) => client.game && client.status === 'connected')

/** The meter of a client's character: a new one if another character plays there now. */
function trackedOf(client: ClientInfo): Tracked {
  const player = client.game!.player
  let entry = tracked.get(client.id)
  if (!entry || entry.meter.own.id !== player.id) {
    // Whether the player wants it on is whether the packets are asked for, whoever plays.
    entry = { meter: new Meter(player), subscription: entry?.subscription, looked: 0, queue: Promise.resolve() }
    entry.meter.switch(entry.subscription !== undefined)
    tracked.set(client.id, entry)
  }
  return entry
}

/** Learns who is who from what stands on the client's map. */
async function look(clientId: string, entry: Tracked) {
  entry.looked = Date.now()
  try {
    entry.meter.learn(await nosvibebot.call<Entity[]>('entities.list', { client: clientId, types: ['player', 'npc'] }))
    // Its own look too: a specialist changes the portrait.
    const own = clients.find((client) => client.id === clientId)?.game?.player
    if (own) entry.meter.see(own)
  } catch (e) {
    console.warn(`cannot see who is on the map: ${(e as Error).message}`)
  }
}

async function take(clientId: string, entry: Tracked, event: Event) {
  const since = Date.now() - entry.looked
  const wanted = entry.meter.isStranger(event) || entry.meter.hasUnknown
  if (since >= REFRESH_EVERY_MS || (since >= LOOK_EVERY_MS && wanted)) await look(clientId, entry)
  entry.meter.take(event)
}

/** The switches asked for, one after the other: one never finds another half done. */
let switching = Promise.resolve()

/** Turns a client's meter on or off: its packets are asked for only while it is on. */
function turn(client: ClientInfo, on: boolean): Promise<void> {
  const done = switching.then(() => apply(client, on))
  switching = done.catch(() => {})
  return done
}

async function apply(client: ClientInfo, on: boolean) {
  const entry = trackedOf(client)
  entry.meter.switch(on)
  if (on && entry.subscription === undefined) {
    let subscription: number
    try {
      ;({ subscription } = await nosvibebot.call<{ subscription: number }>('subscribe', {
        topic: 'packets',
        client: client.id,
        direction: 'received',
        headers: HEADERS,
      }))
    } catch (e) {
      // Without the packets it counts nothing: it does not say it counts.
      entry.meter.switch(false)
      throw e
    }
    entry.subscription = subscription
    await look(client.id, entry)
  } else if (!on && entry.subscription !== undefined) {
    const subscription = entry.subscription
    entry.subscription = undefined
    await nosvibebot.call('unsubscribe', { subscription })
  }
}

nosvibebot.onEvent = (event: ToolEvent) => {
  if (event.topic === 'clients') {
    clients = event.data as ClientInfo[]
    // A meter the player wants on stops its clock while no character of its client is in the game, and counts
    // again once one is: the same character, or a new meter for another one.
    for (const [id, entry] of tracked) {
      if (entry.subscription === undefined) continue
      const client = playing().find((c) => c.id === id)
      if (client) trackedOf(client).meter.switch(true)
      else entry.meter.switch(false)
    }
    return
  }
  if (event.topic !== 'packets' || !event.client) return
  const entry = tracked.get(event.client)
  const { text, injected } = event.data as { text: string; injected?: boolean }
  const told = injected ? undefined : read(text)
  if (!entry || entry.subscription !== event.subscription || !told) return
  // Packets come only while a character is in the game: back before the client list says so, the clock goes on.
  if (!entry.meter.on) entry.meter.switch(true)
  const clientId = event.client
  entry.queue = entry.queue.then(() => take(clientId, entry, told))
}
nosvibebot.onClose = () => {
  console.log('NosVibeBOT closed the connection.')
  process.exit(0)
}

// ---------------------------------------------------------------- the page, served by this process

/** What the page shows: the clients it can count through, and the meter of the one asked about. */
function state(clientId: string | null): { clients: { id: string; name: string; map: string }[]; client?: string; meter?: Snapshot } {
  const list = playing().map((c) => ({ id: c.id, name: c.game!.player.name, map: c.game!.map.name }))
  const client = playing().find((c) => c.id === clientId) ?? playing()[0]
  if (!client) return { clients: list }
  const entry = trackedOf(client)
  // While it does not count, the names are learned when the page looks: they change when NosVibeBOT's Settings hide them.
  if (!entry.meter.on && Date.now() - entry.looked >= REFRESH_EVERY_MS) void look(client.id, entry)
  return { clients: list, client: client.id, meter: entry.meter.snapshot() }
}

/** The pictures of portrait icons asked for so far: `null` for one the game files have none of. */
const portraits = new Map<number, Promise<Buffer | null>>()

/** A portrait icon as PNG, from the game files of any client (`images.get`). */
function portrait(icon: number): Promise<Buffer | null> {
  let asked = portraits.get(icon)
  if (!asked) {
    const client = playing()[0]?.id
    asked = nosvibebot.call<{ png: string | null }>('images.get', { client, kind: 'icon', id: icon }).then(
      ({ png }) => (png ? Buffer.from(png, 'base64') : null),
      () => {
        // Asked again next time: the game files may be found by then.
        portraits.delete(icon)
        return null
      },
    )
    portraits.set(icon, asked)
  }
  return asked
}

const TYPES: Record<string, string> = { '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.ts': 'text/javascript' }

/** A file of ../ui: TypeScript is sent as JavaScript, with its types taken out. */
function file(name: string, response: ServerResponse) {
  const extension = /\.[a-z]+$/.exec(name)?.[0] ?? ''
  if (!/^[a-z]+\.[a-z]+$/.test(name) || !TYPES[extension] || name.endsWith('.test.ts')) return response.writeHead(404).end()
  let text: string
  try {
    text = readFileSync(new URL(name, UI), 'utf8')
  } catch {
    return response.writeHead(404).end()
  }
  if (extension === '.ts') text = stripTypeScriptTypes(text)
  response.writeHead(200, { 'Content-Type': TYPES[extension], 'Cache-Control': 'no-store' }).end(text)
}

async function handle(request: IncomingMessage, response: ServerResponse) {
  const url = new URL(request.url ?? '/', 'http://127.0.0.1')
  const json = (value: unknown) => response.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify(value))
  if (request.method === 'GET') {
    if (url.pathname === '/') return file('index.html', response)
    if (url.pathname === '/embed.js') return response.writeHead(200, { 'Content-Type': 'text/javascript' }).end(readFileSync(EMBED))
    if (url.pathname === '/state') return json(state(url.searchParams.get('client')))
    const icon = /^\/portrait\/(\d{1,5})\.png$/.exec(url.pathname)?.[1]
    if (icon) {
      const png = await portrait(Number(icon))
      if (!png) return response.writeHead(404).end()
      return response.writeHead(200, { 'Content-Type': 'image/png', 'Cache-Control': 'max-age=3600' }).end(png)
    }
    return file(url.pathname.slice(1), response)
  }
  // What changes something needs a header a form of another website cannot send.
  if (request.method !== 'POST' || request.headers['x-damage-meter'] !== '1') return response.writeHead(403).end()
  const client = playing().find((c) => c.id === url.searchParams.get('client'))
  if (!client) return response.writeHead(404).end()
  if (url.pathname === '/switch') await turn(client, url.searchParams.get('on') === '1')
  else if (url.pathname === '/reset') trackedOf(client).meter.reset()
  else return response.writeHead(404).end()
  json(state(client.id))
}

const server = createServer((request, response) => {
  // Only for its own address: a website whose name a DNS trick points at 127.0.0.1 asks
  // with its own name, and is told nothing of the game.
  const address = server.address()
  if (typeof address !== 'object' || request.headers.host !== `127.0.0.1:${address?.port}`) return response.writeHead(421).end()
  handle(request, response).catch((e: Error) => {
    if (!response.headersSent) response.writeHead(500, { 'Content-Type': 'text/plain' })
    response.end(e.message)
  })
})
// Any free port of 127.0.0.1, and nothing else: the page is for this machine only.
await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
const page = `http://127.0.0.1:${(server.address() as { port: number }).port}/`

// ---------------------------------------------------------------- registering

try {
  console.log('Registering (answer the question in NosVibeBOT if it asks)...')
  await nosvibebot.register(
    { id: 'damage-meter', name: 'Damage meter', version: '1.0', permissions: ['game.read', 'packets.read', 'ui.embed'], ui: page },
    TOKEN,
  )
  clients = await nosvibebot.call<ClientInfo[]>('clients.list')
  await nosvibebot.call('subscribe', { topic: 'clients' })
  console.log(`Open NosVibeBOT: External tools > Damage meter (${page}). Ctrl+C ends it.`)
} catch (e) {
  console.error((e as Error).message)
  process.exit(1)
}
