import { useState } from 'react'
import type { PluginView } from '../protocol.ts'
import { useSubscription } from '../shared/useSubscription.ts'

/**
 * The plugins compiled into NosVibeBOT and what each is doing, as NosVibeBOT tells them: all
 * of them whenever one is turned on or off, or fails. `undefined` until it has told for
 * the first time.
 */
export function usePlugins(): PluginView[] | undefined {
  const [plugins, setPlugins] = useState<PluginView[]>()
  useSubscription({ topic: 'plugins' }, (update) => {
    if (update.type === 'plugins') setPlugins(update.plugins)
  })
  return plugins
}
