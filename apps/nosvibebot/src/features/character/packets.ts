// The packet logs of the game clients, and which of them are being logged.
//
// Packets arrive in bursts, many times a second, and the log outlives the tab that shows
// it, so it is kept here, outside React. A client's packets are captured for as long as its
// log is on and the character's page is open, and not a moment longer: capturing costs the
// game something, and the runtime captures exactly while somebody is subscribed.

import { useEffect, useSyncExternalStore } from 'react'
import type { Packet, PacketRule } from '../../protocol.ts'
import { useSubscription } from '../../shared/useSubscription.ts'
import { type Character, isConnected } from '../party/party.ts'

/** How many packets are kept per client; older ones are forgotten. */
const MAX_KEPT = 5000
/** How many clients have a log at once; the one written longest ago is forgotten. */
const MAX_LOGS = 8

export interface PacketLog {
  packets: Packet[]
  /** Packets that were lost on the way from the game (it produced them faster than they were collected). */
  lost: number
}

const EMPTY: PacketLog = { packets: [], lost: 0 }

/** A log after more packets arrived, and `dropped` of them were lost on the way. */
export function appended(log: PacketLog, packets: Packet[], dropped: number, keep = MAX_KEPT): PacketLog {
  return { packets: [...log.packets, ...packets].slice(-keep), lost: log.lost + dropped }
}

/** Log per game client, by its id; the one written last is the last. */
const logs = new Map<string, PacketLog>()
/** The clients whose log is on. */
const logging = new Set<string>()
const listeners = new Set<() => void>()

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

function write(clientId: string, log: PacketLog) {
  logs.delete(clientId)
  logs.set(clientId, log)
  for (const oldest of logs.keys()) {
    if (logs.size <= MAX_LOGS) break
    logs.delete(oldest)
  }
  listeners.forEach((listener) => listener())
}

/** Turns the log of a client on or off. */
export function setLogging(clientId: string, on: boolean) {
  if (on === logging.has(clientId)) return
  if (on) logging.add(clientId)
  else logging.delete(clientId)
  listeners.forEach((listener) => listener())
}

/** Whether the log of a client is on. */
export function useLogging(clientId: string): boolean {
  return useSyncExternalStore(subscribe, () => logging.has(clientId))
}

/**
 * Has a character's packets arrive in its log for as long as its log is on, its client is
 * connected and the component is shown. Lives next to the Packets tab's label, not in the
 * tab, so that looking at another tab does not interrupt the log; leaving the character's
 * page turns the log off.
 */
export function usePacketCapture(character: Character) {
  const clientId = character.client.id
  const active = useLogging(clientId) && isConnected(character)
  useSubscription(active ? { topic: 'packets', clientId } : undefined, (update) => {
    if (update.type !== 'packets') return
    write(clientId, appended(logs.get(clientId) ?? EMPTY, update.packets, update.dropped))
  })
  useEffect(() => () => setLogging(clientId, false), [clientId])
}

export function clearPackets(clientId: string) {
  write(clientId, EMPTY)
}

/** The log of a client, kept up to date. */
export function usePacketLog(clientId: string): PacketLog {
  return useSyncExternalStore(subscribe, () => logs.get(clientId) ?? EMPTY)
}

/** The first word of a packet, which names its kind. */
export const headerOf = (text: string) => text.split(' ', 1)[0] ?? ''

export const sameRule = (a: PacketRule, b: PacketRule) => a.direction === b.direction && a.header === b.header

/** A list of rules with one more, unless it has that one already. */
export const withRule = (rules: PacketRule[], rule: PacketRule) => (rules.some((r) => sameRule(r, rule)) ? rules : [...rules, rule])

/** A list of rules without one. */
export const withoutRule = (rules: PacketRule[], rule: PacketRule) => rules.filter((r) => !sameRule(r, rule))

/** The rules in force that are in none of the lists: dropped by something those lists do not show. */
export const besides = (inForce: PacketRule[], ...lists: PacketRule[][]) =>
  inForce.filter((rule) => !lists.some((list) => list.some((r) => sameRule(r, rule))))
