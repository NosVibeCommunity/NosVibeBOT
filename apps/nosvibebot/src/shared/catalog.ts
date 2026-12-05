// Searches through every kind of monster, item and skill the game knows, by name or vnum.
// They are read from the game files of the installation a client runs from, named in that
// client's language. Answers are kept for the lifetime of the page.

import { useQuery } from '@tanstack/react-query'
import { commands } from '../bridge/commands.ts'
import type { CatalogEntry, CatalogKind } from '../protocol.ts'

/** The query as it is asked: a search for "Dander" and one for " dander" are the same. */
export const normalize = (query: string) => query.trim().toLowerCase()

/**
 * What the game knows that matches `query`, the closest first; `undefined` while the
 * answer has not arrived, or without a `source` or a query. Nothing, if the game files
 * could not be read.
 */
export function useCatalogSearch(source: { clientId: string } | undefined, kind: CatalogKind, query: string): CatalogEntry[] | undefined {
  const normalized = normalize(query)
  const clientId = source?.clientId
  const { data } = useQuery({
    queryKey: ['catalog', clientId, kind, normalized],
    queryFn: () => commands.searchCatalog(clientId!, kind, normalized).catch(() => []),
    enabled: clientId !== undefined && normalized !== '',
    staleTime: Infinity,
  })
  return data
}
