// SPDX-License-Identifier: MIT
// What the meter counts, from the packets the server sends: who hit whom and how hard, who
// died and who came back. Read the way the server builds them (as the server emulator
// Morkhan does, WingsAPI.Packets/ServerPackets/Battle):
//
// - `su <caster type> <caster id> <target type> <target id> <skill> <cooldown> <hit
//   animation> <hit effect> <x> <y> <alive> <hp %> <damage> <hit mode> <reflected> [<hp>
//   <max hp>]`: a hit. Every hit on the map is sent to everyone on it.
// - `die <type> <id> <killer type> <killer id>`: an entity died.
// - `revive 1 <id> …`: a character came back to life.
// - `in 1 <name> - <id> …`, `in 2 <vnum> <id> <x> <y> <direction> … <owner type> <owner
//   id> …`, `in 3 <vnum> <id> …`: an entity came onto the map (a monster also when it
//   respawns, with the id it had).
//
// Entity types: 1 a character, 2 an NPC (pets and partners among them), 3 a monster.
// Damage that names no caster (`dm`, as of a poison) is nobody's to count.

export const PLAYER = 1
export const NPC = 2
export const MONSTER = 3

/** An entity of the map: its type and id. */
export interface Key {
  type: number
  id: number
}

/** How a hit landed, from the hit mode of `su`. */
export type Landed = 'hit' | 'critical' | 'missed' | 'not'

function landed(mode: number): Landed {
  if (mode === 0 || mode === 5) return 'hit'
  if (mode === 3 || mode === 6) return 'critical'
  if (mode === 1 || mode === 4 || mode === 7) return 'missed'
  // No damage was meant (a buff), or the target was out of range.
  return 'not'
}

/** What a packet tells the meter. */
export type Event =
  | { kind: 'hit'; caster: Key; target: Key; alive: boolean; damage: number; landed: Landed }
  | { kind: 'died'; who: Key }
  | { kind: 'revived'; id: number }
  /** A character came onto the map, with its name. */
  | { kind: 'player'; id: number; name: string }
  /** An NPC came onto the map; `owner` is the character whose pet or partner it is. */
  | { kind: 'npc'; id: number; owner?: number }
  | { kind: 'monster'; id: number }

/** What a packet from the server tells the meter, if anything. */
export function read(text: string): Event | undefined {
  const words = text.split(' ')
  const number = (at: number): number | undefined => {
    const word = words[at]
    return word !== undefined && /^-?\d+$/.test(word) ? Number(word) : undefined
  }
  const key = (at: number): Key | undefined => {
    const [type, id] = [number(at), number(at + 1)]
    return type !== undefined && id !== undefined && type >= 0 && id >= 0 ? { type, id } : undefined
  }
  switch (words[0]) {
    case 'su': {
      const [caster, target, alive, damage, mode] = [key(1), key(3), number(11), number(13), number(14)]
      if (!caster || !target || alive === undefined || damage === undefined || mode === undefined) return undefined
      // A negative damage is no damage.
      return { kind: 'hit', caster, target, alive: alive !== 0, damage: Math.max(0, damage), landed: landed(mode) }
    }
    case 'die': {
      const who = key(1)
      return who && { kind: 'died', who }
    }
    case 'revive': {
      const id = number(2)
      return number(1) === PLAYER && id !== undefined ? { kind: 'revived', id } : undefined
    }
    case 'in':
      switch (number(1)) {
        case PLAYER: {
          const [id, name] = [number(4), words[2]]
          return id !== undefined && name ? { kind: 'player', id, name } : undefined
        }
        case NPC: {
          const id = number(3)
          if (id === undefined) return undefined
          const owner = number(11) === PLAYER ? number(12) : undefined
          return { kind: 'npc', id, ...(owner !== undefined && owner >= 0 && { owner }) }
        }
        case MONSTER: {
          const id = number(3)
          return id !== undefined ? { kind: 'monster', id } : undefined
        }
      }
  }
  return undefined
}

/** One character's line in the table. */
export interface Row {
  id: number
  name: string
  /** Known once the character was seen on the map. */
  class?: string
  /** The icon of its portrait, as the game shows it (for `images.get`); known as the class is. */
  portrait?: number
  /** The character of the game client the meter is about. */
  isSelf: boolean
  /** What the character itself did, then what its pets and partner did. */
  damage: number
  companionDamage: number
  hits: number
  criticals: number
  misses: number
  maxHit: number
  /** Monsters it (or its pets and partner) dealt the last hit to. */
  kills: number
  deaths: number
}

/** The meter as the page shows it. */
export interface Snapshot {
  on: boolean
  /** How long the meter has counted, since it was last reset. */
  elapsedMs: number
  /** The most damage first. */
  rows: Row[]
}

/** An entity as the tool API's `entities.list` answers it: what the meter reads of it. */
export interface Entity {
  type: string
  id: number
  name?: string
  class?: string
  portraitIcon?: number
  ownerId?: number
  isPet?: boolean
  isPartner?: boolean
}

/** The character whose game client it is. */
export interface Own {
  id: number
  name: string
  class?: string
  portraitIcon?: number
}

/** How a character looks in the table: its class and portrait, which change with its specialist. */
interface Look {
  class?: string
  portrait?: number
}

const keyOf = ({ type, id }: Key) => `${type} ${id}`

/** The meter of one game client: counts while it is on, from what its character sees. */
export class Meter {
  readonly own: Own
  #rows = new Map<number, Row>()
  #names = new Map<number, string>()
  #looks = new Map<number, Look>()
  /** Whose pet or partner an NPC is; `null` for an NPC that is nobody's. */
  #owners = new Map<number, number | null>()
  /** Characters and monsters that died and did not come back yet. */
  #fallen = new Set<string>()
  #counted = 0
  #since: number | undefined
  readonly #now: () => number

  constructor(own: Own, now: () => number = Date.now) {
    this.own = own
    this.#now = now
    this.see(own)
  }

  get on(): boolean {
    return this.#since !== undefined
  }

  switch(on: boolean) {
    if (on && this.#since === undefined) {
      this.#since = this.#now()
      // Who came back to life meanwhile was not seen: a death is counted again.
      this.#fallen.clear()
    }
    if (!on && this.#since !== undefined) {
      this.#counted += this.#now() - this.#since
      this.#since = undefined
    }
  }

  /** Forgets what was counted; the meter stays on or off. */
  reset() {
    this.#rows.clear()
    this.#fallen.clear()
    this.#counted = 0
    if (this.#since !== undefined) this.#since = this.#now()
  }

  /** Learns who is who from what stands on the map. */
  learn(entities: readonly Entity[]) {
    for (const entity of entities) {
      if (entity.type === 'player') {
        if (entity.name) this.#name(entity.id, entity.name)
        this.see(entity)
      } else if (entity.type === 'npc') {
        const companion = entity.isPet || entity.isPartner
        this.#owners.set(entity.id, companion && entity.ownerId !== undefined ? entity.ownerId : null)
      }
    }
  }

  /** Learns how a character looks. */
  see(player: { id: number; class?: string; portraitIcon?: number }) {
    const look: Look = {}
    if (player.class) look.class = player.class
    if (player.portraitIcon !== undefined) look.portrait = player.portraitIcon
    this.#looks.set(player.id, look)
    const row = this.#rows.get(player.id)
    if (row) Object.assign(row, look)
  }

  /** Whether a hit comes from an NPC whose owner is not known yet: the map is to be looked at before it is taken. */
  isStranger(event: Event): boolean {
    return event.kind === 'hit' && event.caster.type === NPC && !this.#owners.has(event.caster.id)
  }

  /** Takes what a packet tells. A hit of an NPC whose owner is not known is nobody's. */
  take(event: Event) {
    switch (event.kind) {
      case 'hit':
        return this.#hit(event)
      case 'died':
        this.#fall(event.who)
        return
      case 'revived':
        this.#fallen.delete(keyOf({ type: PLAYER, id: event.id }))
        return
      case 'player':
        this.#name(event.id, event.name)
        this.#fallen.delete(keyOf({ type: PLAYER, id: event.id }))
        return
      case 'npc':
        this.#owners.set(event.id, event.owner ?? null)
        return
      case 'monster':
        this.#fallen.delete(keyOf({ type: MONSTER, id: event.id }))
    }
  }

  #hit({ caster, target, alive, damage, landed }: Extract<Event, { kind: 'hit' }>) {
    // Who the hit counts for: a character, or the owner of a pet or partner.
    let counted: { id: number; companion: boolean } | undefined
    if (caster.type === PLAYER) counted = { id: caster.id, companion: false }
    else if (caster.type === NPC) {
      const owner = this.#owners.get(caster.id)
      if (owner != null) counted = { id: owner, companion: true }
    }
    // Whoever acts is alive.
    if (caster.type === PLAYER) this.#fallen.delete(keyOf(caster))
    if (counted) {
      const row = this.#row(counted.id)
      const lands = landed === 'hit' || landed === 'critical'
      if (lands && counted.companion) row.companionDamage += damage
      else if (lands) {
        row.damage += damage
        row.hits += 1
        if (landed === 'critical') row.criticals += 1
        row.maxHit = Math.max(row.maxHit, damage)
      } else if (landed === 'missed' && !counted.companion) row.misses += 1
    }
    if (alive) this.#fallen.delete(keyOf(target))
    else if (landed !== 'not' && this.#fall(target) && target.type === MONSTER && counted) this.#row(counted.id).kills += 1
  }

  /** Counts the death of a character; true if the entity was alive until now. */
  #fall(who: Key): boolean {
    const key = keyOf(who)
    if (this.#fallen.has(key)) return false
    this.#fallen.add(key)
    if (who.type === PLAYER) this.#row(who.id).deaths += 1
    return true
  }

  #name(id: number, name: string) {
    this.#names.set(id, name)
    const row = this.#rows.get(id)
    if (row) row.name = name
  }

  #row(id: number): Row {
    let row = this.#rows.get(id)
    if (!row) {
      const isSelf = id === this.own.id
      // What the map says first: a name can change (NosVibeBOT's Settings can hide them).
      const name = this.#names.get(id) ?? (isSelf ? this.own.name : `#${id}`)
      row = { id, name, isSelf, damage: 0, companionDamage: 0, hits: 0, criticals: 0, misses: 0, maxHit: 0, kills: 0, deaths: 0 }
      Object.assign(row, this.#looks.get(id))
      this.#rows.set(id, row)
    }
    return row
  }

  /**
   * Whether the map is to be looked at for somebody in the table: a character known by its id only, or whose portrait is
   * not known (one that came onto the map while the meter counted is named by its `in` packet, which tells nothing of
   * its portrait).
   */
  get hasUnknown(): boolean {
    return [...this.#rows.values()].some((row) => (!row.isSelf && !this.#names.has(row.id)) || row.portrait === undefined)
  }

  snapshot(): Snapshot {
    const total = (row: Row) => row.damage + row.companionDamage
    const rows = [...this.#rows.values()].map((row) => ({ ...row })).sort((a, b) => total(b) - total(a) || a.name.localeCompare(b.name))
    const elapsedMs = this.#counted + (this.#since === undefined ? 0 : this.#now() - this.#since)
    return { on: this.on, elapsedMs, rows }
  }
}
