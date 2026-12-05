// The UI's view of the player's characters: one entry per game client on this PC.

import type { ClientInfo, Gauge, PlayerClass } from '../../protocol.ts'

export interface Character {
  /** The game client the character plays in; its `id` tells characters apart. */
  client: ClientInfo
  /** Why the last thing asked of this client failed, if it did. */
  error?: string
}

export type Tone = 'ok' | 'warn' | 'bad' | 'off'

export interface CharacterState {
  label: string
  tone: Tone
}

export function stateOf({ client, error }: Character): CharacterState {
  if (client.status === 'injecting') return { label: 'Injecting', tone: 'warn' }
  if (client.status === 'connected') {
    if (!client.game) return { label: 'No character', tone: 'warn' }
    return { label: client.botRunning ? 'Bot running' : 'In game', tone: 'ok' }
  }
  return error ? { label: 'Injection failed', tone: 'bad' } : { label: 'Not injected', tone: 'off' }
}

/** Where to ask for things about this character: its game client. */
export const sourceOf = (c: Character) => ({ clientId: c.client.id })

export const isConnected = (c: Character) => c.client.status === 'connected'

/** Whether there is a character to ask about: the client is injected and one is in the game. */
export const isPlayable = (c: Character) => isConnected(c) && c.client.game !== undefined

/** Whether the client is the official game client, the only one NosVibeBOT reads by itself. */
export const isOfficial = ({ client }: Character) => client.integrity === 'official'

/**
 * What to tell the player of a client that is not the official game client: a line, and on hover why it matters.
 */
export function integrityNotice({ client }: Character): { text: string; hint: string; tone: Tone } | undefined {
  const risk =
    'A private server may have its own protection, which can get your account banned the moment NosVibeBOT is injected. ' +
    'NosVibeBOT does not read this client by itself; injecting it is at your own risk.'
  switch (client.integrity) {
    case 'official':
      return undefined
    case 'modified':
      return {
        text: 'Not the official game client: injecting it is at your own risk',
        hint:
          "This client's files are not those of the official NosTale (Gameforge's patchlist): it seems to be a private server, " +
          `or a client that is not updated yet. ${risk}`,
        tone: 'warn',
      }
    default:
      return {
        text: 'Not checked against the official game client: injecting it is at your own risk',
        hint: `NosVibeBOT could not compare this client's files with Gameforge's patchlist yet (is there no internet?). ${risk}`,
        tone: 'warn',
      }
  }
}

/**
 * Whether the client is read with a layout made for its very version of the game.
 * Otherwise, what to tell the player.
 */
export function layoutNotice({ client }: Character): { text: string; tone: Tone } | undefined {
  const layout = client.layout
  if (!layout?.gameVersion) return undefined
  if (layout.problem) return { text: `Game version ${layout.gameVersion}: ${layout.problem}`, tone: 'bad' }
  if (!layout.layoutVersion) {
    return { text: `No layout for game version ${layout.gameVersion}: add one under Settings > Game layouts`, tone: 'bad' }
  }
  if (!layout.exact) {
    return {
      text: `No layout for game version ${layout.gameVersion}: using the one of ${layout.layoutVersion}, some things may not work`,
      tone: 'warn',
    }
  }
  return undefined
}
export const needsAttention = (c: Character) => stateOf(c).tone === 'bad'

const CLASS_LABEL: Record<PlayerClass, string> = {
  adventurer: 'Adventurer',
  swordsman: 'Swordsman',
  archer: 'Archer',
  magician: 'Magician',
  martial_artist: 'Martial Artist',
  unknown: 'Unknown class',
}

/** CSS custom property holding the accent colour of a class. */
const CLASS_TINT: Record<PlayerClass, string> = {
  adventurer: '--adventurer',
  swordsman: '--swordsman',
  archer: '--archer',
  magician: '--magician',
  martial_artist: '--martial',
  unknown: '--adventurer',
}

export const classLabel = (c: PlayerClass) => CLASS_LABEL[c] ?? CLASS_LABEL.unknown
export const tintOf = (c: Character) => `var(${CLASS_TINT[c.client.game?.player.class ?? 'unknown'] ?? '--adventurer'})`

/** The name to show: the character's, or the game window's while there is none. */
export const nameOf = (c: Character) => c.client.game?.player.name || c.client.title || 'Game client'

export function mapLabel(c: Character): string | undefined {
  const map = c.client.game?.map
  return map && (map.name || `map ${map.id}`)
}

/** One line under the name: what the character is, or where the client runs. */
export function metaOf(c: Character): string {
  const game = c.client.game
  if (!game) return `Process ${c.client.pid}`
  return `${classLabel(game.player.class)} in ${mapLabel(c)}`
}

const formatNumber = (n: number) => n.toLocaleString('en-US')

/** `21,430 / 24,800`, or `86%` while absolute amounts are unknown. */
export function gaugeText(gauge: Gauge): { current: string; max?: string } {
  return gauge.current !== undefined && gauge.max !== undefined
    ? { current: formatNumber(gauge.current), max: formatNumber(gauge.max) }
    : { current: `${gauge.percent}%` }
}
