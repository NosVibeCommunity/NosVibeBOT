// What went wrong the last time something was asked of a game client: starting its bot,
// injecting it, running a macro on it. It is shown with the character until something
// asked of that client works again.

import { useSyncExternalStore } from 'react'

/** Replaced, never changed, so that whoever holds it can tell that it changed. */
let failures: ReadonlyMap<string, string> = new Map()
const listeners = new Set<() => void>()

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

function set(clientId: string, message: string | undefined) {
  if (failures.get(clientId) === message) return
  const next = new Map(failures)
  if (message === undefined) next.delete(clientId)
  else next.set(clientId, message)
  failures = next
  for (const listener of listeners) listener()
}

/** What is being done for each client: the next thing waits for it. */
const busy = new Map<string, Promise<unknown>>()

/**
 * Does something that was asked of a game client, once everything asked of it before was
 * answered: what changes a client waits for the game, and must happen in the order it was
 * asked for. Why it failed, if it did, is shown with the character; `undefined` is
 * answered then.
 */
export function attempt<T>(clientId: string, action: () => Promise<T>): Promise<T | undefined> {
  const turn = (busy.get(clientId) ?? Promise.resolve()).then(async () => {
    try {
      const result = await action()
      set(clientId, undefined)
      return result
    } catch (e) {
      set(clientId, (e as Error).message)
      return undefined
    }
  })
  busy.set(clientId, turn)
  void turn.then(() => {
    if (busy.get(clientId) === turn) busy.delete(clientId)
  })
  return turn
}

/** Why the last thing asked of each game client failed, for those where it did; by client id. */
export function useFailures(): ReadonlyMap<string, string> {
  return useSyncExternalStore(subscribe, () => failures)
}

/** Forgets what is known about clients that are gone. */
export function keepFailuresOf(clientIds: string[]) {
  for (const id of [...failures.keys()]) if (!clientIds.includes(id)) set(id, undefined)
}
