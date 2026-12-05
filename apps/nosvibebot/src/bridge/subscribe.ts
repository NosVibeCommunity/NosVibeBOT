// What the UI hears without asking each time. A subscription is sent how things are when
// it starts, then every change, over a channel of its own, until it is ended
// (apps/nosvibebot/src-tauri/src/commands/subscriptions.rs). What nobody is subscribed to
// costs the game nothing: its packets are not captured, its map is not watched. Updates
// come in pieces too small for Tauri to keep for fetching (subscriptions.rs says why).

import { Channel, invoke } from '@tauri-apps/api/core'
import type { Topic, Update } from '../protocol.ts'

/**
 * Subscribes to a topic. `onUpdate` is called with everything about it, in order, until
 * the function this returns is called.
 */
export function subscribe(topic: Topic, onUpdate: (update: Update) => void): () => void {
  let ended = false
  // An update comes in pieces of its JSON, in order: `[true, …]` has more after it.
  let held = ''
  const updates = new Channel<[boolean, string]>()
  updates.onmessage = ([more, piece]) => {
    held += piece
    if (more) return
    const json = held
    held = ''
    let update: Update
    try {
      update = JSON.parse(json) as Update
    } catch (e) {
      // Not one update: whatever it was, the next one starts afresh.
      console.warn('[nosvibebot] an update of', topic.topic, 'could not be read', e)
      return
    }
    if (!ended) onUpdate(update)
  }
  const id = invoke<number>('subscribe', { topic, updates })
  id.catch((e: unknown) => console.warn('[nosvibebot] cannot subscribe to', topic.topic, e))
  return () => {
    ended = true
    // Ended before it was answered: it is ended as soon as it is known by its id.
    void id.then((id) => invoke('unsubscribe', { id })).catch(() => undefined)
  }
}
