// The macros of the characters in the game: whether their triggers are armed, their runs
// and their log, as NosVibeBOT tells them while the Macros page is shown.

import { useEffect, useState } from 'react'
import { subscribe } from '../../bridge/subscribe.ts'
import type { MacroLogLine, MacrosView, Update } from '../../protocol.ts'

/** How many lines of a client's macro log are kept. */
const KEEP_LOG_LINES = 300

const NOTHING: MacrosView = { armed: [], runs: [], logs: [] }

/** The macros of a client after NosVibeBOT told something about them. */
export function applyMacros(known: MacrosView | undefined, update: Update): MacrosView | undefined {
  if (update.type === 'macros') {
    // The log comes whole with the first one, line by line after that.
    const logs: MacroLogLine[] = update.logs && update.logs.length > 0 ? update.logs : (known?.logs ?? [])
    return { armed: update.armed, runs: update.runs, logs: logs.slice(-KEEP_LOG_LINES) }
  }
  if (update.type === 'macro_log') {
    const from = known ?? NOTHING
    return { ...from, logs: [...from.logs, ...update.lines].slice(-KEEP_LOG_LINES) }
  }
  return known
}

/**
 * The macros of each of the clients, by client id, for as long as the component is shown.
 * A client is absent until NosVibeBOT has told about it.
 */
export function useMacros(clientIds: string[]): Record<string, MacrosView> {
  const [macros, setMacros] = useState<Record<string, MacrosView>>({})
  const key = [...clientIds].sort().join('|')
  useEffect(() => {
    const ids = key ? key.split('|') : []
    setMacros((known) => Object.fromEntries(Object.entries(known).filter(([id]) => ids.includes(id))))
    const stops = ids.map((clientId) =>
      subscribe({ topic: 'macros', clientId }, (update) =>
        setMacros((known) => {
          const next = applyMacros(known[clientId], update)
          return next === known[clientId] || !next ? known : { ...known, [clientId]: next }
        }),
      ),
    )
    return () => stops.forEach((stop) => stop())
  }, [key])
  return macros
}
