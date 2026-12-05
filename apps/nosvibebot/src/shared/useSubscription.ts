import { useEffect, useRef } from 'react'
import { subscribe } from '../bridge/subscribe.ts'
import type { Topic, Update } from '../protocol.ts'

/**
 * Subscribes to a topic for as long as the component is shown and `topic` stays the same
 * (compared by what it says, not by identity). Without a topic, to nothing.
 */
export function useSubscription(topic: Topic | undefined, onUpdate: (update: Update) => void) {
  const handler = useRef(onUpdate)
  handler.current = onUpdate
  const key = topic && JSON.stringify(topic)
  useEffect(() => {
    if (!key) return
    return subscribe(JSON.parse(key) as Topic, (update) => handler.current(update))
  }, [key])
}
