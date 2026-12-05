// What stands on the map of a character. A map is watched for as long as something on the
// page shows it, by one subscription however many parts of the page look at it.

import { useCallback, useSyncExternalStore } from 'react'
import { subscribe } from '../../bridge/subscribe.ts'
import type { Entity, EntityChanges, EntityKey } from '../../protocol.ts'
import { type Character, isPlayable } from '../party/party.ts'

const entityKey = ({ type, id }: EntityKey) => `${type}:${id}`

/** A map's entities after `changes` happened to them. */
export function applyChanges(entities: Entity[], changes: EntityChanges): Entity[] {
  const byKey = new Map(entities.map((entity) => [entityKey(entity), entity]))
  for (const gone of changes.removed ?? []) byKey.delete(entityKey(gone))
  for (const entity of changes.updated ?? []) byKey.set(entityKey(entity), entity)
  for (const { x, y, direction, ...key } of changes.moved ?? []) {
    const entity = byKey.get(entityKey(key))
    if (!entity) continue // moved before we heard of it; the next full list brings it
    const placed = { ...entity, position: { x, y } }
    byKey.set(entityKey(key), placed.type !== 'item' && direction !== undefined ? { ...placed, direction } : placed)
  }
  return [...byKey.values()]
}

/** The watched map of one client, shared by everything that shows it. */
interface Watch {
  entities?: Entity[]
  listeners: Set<() => void>
  stop: () => void
}

const watches = new Map<string, Watch>()

function watch(clientId: string, listener: () => void) {
  let known = watches.get(clientId)
  if (!known) {
    const started: Watch = {
      listeners: new Set(),
      stop: subscribe({ topic: 'entities', clientId }, (update) => {
        if (update.type === 'entities') started.entities = update.entities
        // Changes to a map that was never told whole mean nothing.
        else if (update.type === 'entity_changes' && started.entities) started.entities = applyChanges(started.entities, update)
        else return
        for (const each of started.listeners) each()
      }),
    }
    watches.set(clientId, started)
    known = started
  }
  const watched = known
  watched.listeners.add(listener)
  return () => {
    watched.listeners.delete(listener)
    if (watched.listeners.size === 0) {
      watched.stop()
      watches.delete(clientId)
    }
  }
}

/**
 * What stands on the character's map, for as long as the component is shown. Only the DLL
 * can watch a map, so there is nothing for a client that is not injected or has no
 * character in the game; `undefined` then, and until the map was first told.
 */
export function useEntities(character: Character | undefined): Entity[] | undefined {
  const clientId = character && isPlayable(character) ? character.client.id : undefined
  // The same function for as long as the client is the same: React subscribes anew
  // whenever it is given another, which would end the watch and start it again.
  const follow = useCallback((listener: () => void) => (clientId ? watch(clientId, listener) : () => undefined), [clientId])
  return useSyncExternalStore(follow, () => (clientId ? watches.get(clientId)?.entities : undefined))
}
