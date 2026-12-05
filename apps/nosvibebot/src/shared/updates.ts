import { useState } from 'react'
import type { UpdateChannel, UpdatesView } from '../protocol.ts'
import { useSubscription } from './useSubscription.ts'

/** The channels a player can follow, as the welcome screen and Settings describe them. */
export const CHANNELS: readonly { key: UpdateChannel; label: string; text: string }[] = [
  {
    key: 'stable',
    label: 'Stable (recommended)',
    text: 'Tested releases. Updates less often, and everything should just work.',
  },
  {
    key: 'dev',
    label: 'Dev',
    text: 'The newest features first, released as they are made. Things may break, and you help find what does.',
  },
]

/** What is said before switching from Dev to Stable, which can be going back to an older version. */
export const DOWNGRADE_WARNING =
  'Switching to Stable installs an older version. Your configs stay, but features that are only in Dev go away.'

/** What NosVibeBOT knows of its updates, as it changes; `undefined` until it has told. */
export function useUpdates(): UpdatesView | undefined {
  const [updates, setUpdates] = useState<UpdatesView>()
  useSubscription({ topic: 'updates' }, (update) => {
    if (update.type === 'updates') setUpdates(update.updates)
  })
  return updates
}
