import { useQueryClient } from '@tanstack/react-query'
import { useMemo, useRef, useState } from 'react'
import type { ClientInfo } from '../../protocol.ts'
import { forgetMissingImages } from '../../shared/gameImage.ts'
import { useSubscription } from '../../shared/useSubscription.ts'
import { keepFailuresOf, useFailures } from './notices.ts'
import type { Character } from './party.ts'

/** What is asked about one client is kept under a key whose second part is its id. */
const ABOUT_A_CLIENT = ['inventory', 'skills', 'bot']

/**
 * The game clients on this PC, as NosVibeBOT tells them: all of them whenever anything about
 * one changes. `undefined` until it has told for the first time.
 */
function useClients(): ClientInfo[] | undefined {
  const [clients, setClients] = useState<ClientInfo[]>()
  const queries = useQueryClient()
  const known = useRef<string[]>([])
  useSubscription({ topic: 'clients' }, (update) => {
    if (update.type !== 'clients') return
    setClients(update.clients)
    // What was known about a client that is gone, or that lost its DLL, is not true of
    // the one that comes back.
    const connected = new Set(update.clients.filter((client) => client.status === 'connected').map((client) => client.id))
    queries.removeQueries({
      predicate: ({ queryKey: [what, clientId] }) =>
        ABOUT_A_CLIENT.includes(what as string) && typeof clientId === 'string' && !connected.has(clientId),
    })
    const ids = update.clients.map((client) => client.id)
    // A client that came may run from a game NosVibeBOT did not know of: what the game's
    // files did not give before is asked for again.
    if (ids.some((id) => !known.current.includes(id))) {
      forgetMissingImages()
      void queries.invalidateQueries({ queryKey: ['catalog'] })
    }
    known.current = ids
    keepFailuresOf(ids)
  })
  return clients
}

/** The player's characters: one per game client on this PC. `undefined` until NosVibeBOT has told which there are. */
export function useCharacters(): Character[] | undefined {
  const clients = useClients()
  const failures = useFailures()
  return useMemo(() => clients?.map((client) => ({ client, error: client.error ?? failures.get(client.id) })), [clients, failures])
}
