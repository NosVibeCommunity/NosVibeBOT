// SPDX-License-Identifier: MIT
// A small client of NosVibeBOT's tool API (docs/TOOL_API.md): calls that wait for their
// answer, events to a handler, and registering with the token kept in a file.

import { existsSync, readFileSync, writeFileSync } from 'node:fs'

/** An event of a subscription. */
export interface ToolEvent {
  subscription: number
  topic: string
  client?: string
  data: unknown
  /** How many events were thrown away before this one, because the tool read too slowly. */
  lost?: number
}

/** A game client, as `clients.list` and the topic `clients` tell it (with `game.read`). */
export interface ClientInfo {
  id: string
  status: string
  game?: {
    player: { id: number; name: string; class: string; portraitIcon?: number }
    map: { id: number; name: string }
  }
}

/** What the tool says of itself to `tool.register`. */
export interface Tool {
  id: string
  name: string
  version?: string
  permissions: string[]
  ui?: string
}

interface Waiting {
  resolve: (result: unknown) => void
  reject: (error: Error) => void
}

export class NosVibeBOT {
  readonly #socket: WebSocket
  readonly #waiting = new Map<number, Waiting>()
  #next = 1
  /** Told every event. */
  onEvent: (event: ToolEvent) => void = () => {}

  private constructor(socket: WebSocket) {
    this.#socket = socket
    socket.addEventListener('message', ({ data }) => this.#take(JSON.parse(String(data))))
    socket.addEventListener('close', () => {
      for (const { reject } of this.#waiting.values()) reject(new Error('NosVibeBOT closed the connection'))
      this.#waiting.clear()
    })
  }

  /** Connects to NosVibeBOT, which must be running. */
  static connect(url = 'ws://127.0.0.1:47800'): Promise<NosVibeBOT> {
    return new Promise((resolve, reject) => {
      const socket = new WebSocket(url)
      socket.addEventListener('open', () => resolve(new NosVibeBOT(socket)), { once: true })
      socket.addEventListener('error', () => reject(new Error(`cannot reach NosVibeBOT at ${url}: is it running?`)), { once: true })
    })
  }

  /** Called once NosVibeBOT closed the connection. */
  set onClose(handler: () => void) {
    this.#socket.addEventListener('close', handler)
  }

  call<T>(method: string, params: object = {}): Promise<T> {
    return new Promise((resolve, reject) => {
      const id = this.#next++
      this.#waiting.set(id, { resolve: (result) => resolve(result as T), reject })
      this.#socket.send(JSON.stringify({ id, method, params }))
    })
  }

  /**
   * Says who the tool is. The first time, NosVibeBOT asks the player, and answers a token,
   * which is kept in `tokenFile` and sent the next time instead of asking again.
   */
  async register(tool: Tool, tokenFile: string): Promise<string[]> {
    const token = existsSync(tokenFile) ? readFileSync(tokenFile, 'utf8').trim() : undefined
    const answer = await this.call<{ permissions: string[]; token?: string }>('tool.register', { ...tool, token })
    if (answer.token) writeFileSync(tokenFile, answer.token)
    return answer.permissions
  }

  #take(message: { type: string; id?: number; result?: unknown; error?: { code: string; message: string } } & Partial<ToolEvent>) {
    if (message.type === 'response' && message.id !== undefined) {
      const waiting = this.#waiting.get(message.id)
      this.#waiting.delete(message.id)
      if (message.error) waiting?.reject(new Error(`${message.error.code}: ${message.error.message}`))
      else waiting?.resolve(message.result)
    } else if (message.type === 'event') {
      this.onEvent(message as ToolEvent)
    }
  }
}
