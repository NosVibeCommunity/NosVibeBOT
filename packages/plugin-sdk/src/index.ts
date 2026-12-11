// What the UI of a plugin is written against (docs/PLUGINS.md). A plugin's `ui/index.tsx`
// says what it shows, with `definePlugin`, and what it shows talks to the plugin's own Rust
// code and to nothing else: it asks it things with `call`, and hears what it tells with
// `usePluginEvents`. The window of NosVibeBOT is what answers both.

import { type ComponentType, createContext, useContext, useEffect, useRef } from 'react'
import type { ClientInfo, Manifest } from './types.ts'

export type * from './types.ts'

/** What a plugin shows for one character is shown with. */
export interface CharacterProps {
  /** The game client of the character. `client.game` is who it is and where; calls and events are `about` it. */
  client: ClientInfo
}

/** What a plugin shows, by where. Each place is optional: a plugin shows what it gives here, and nothing else. */
export interface PluginUi {
  /** A page of its own, under Plugins in the sidebar. */
  page?: ComponentType
  /** Content of the plugin's native window. */
  window?: ComponentType<{ clientId?: string; contribution?: boolean }>
  /** A tab of every character's page. */
  characterTab?: {
    Tab: ComponentType<CharacterProps>
    /**
     * Stands next to the tab's label for as long as the character's page is open, whichever
     * tab is: for a sign that something goes on, and for what must go on while another tab
     * is looked at.
     */
    Mark?: ComponentType<CharacterProps>
  }
  /** What can be set about it, shown with it where plugins are turned on and off. */
  settings?: ComponentType
}

/** A place where a plugin can show something. */
export type Place = keyof PluginUi

/** Says what a plugin shows. It is what `ui/index.tsx` exports by default. */
export const definePlugin = (ui: PluginUi): PluginUi => ui

/** A plugin, as its own UI sees it. */
export interface Plugin {
  /** Its `plugin.toml`. */
  manifest: Manifest
  /**
   * Asks the plugin's Rust code something: its `Plugin::call` answers. What a method takes
   * and answers is between the two. With `about`, the call is about the character that is
   * in the game on that client as the UI sees it: if another one plays there by the time
   * the call arrives, it fails instead of being about the wrong one. Fails also with what
   * the plugin said went wrong, or if it does not run.
   */
  call<T = unknown>(method: string, params?: unknown, about?: ClientInfo): Promise<T>
  openWindow?(clientId: string, title: string, contribution: boolean): Promise<void>
  pinWindow?(pinned: boolean): Promise<void>
}

/**
 * How the window stands behind a plugin's UI. The window makes one for each plugin and
 * puts it around what the plugin shows; a plugin never does.
 */
export interface PluginBridge extends Plugin {
  /** Hears what the plugin tells its UI (about a client) until the function it answers with is called. */
  listen(clientId: string | undefined, onEvent: (event: unknown) => void, onMissed: (count: number) => void): () => void
}

export const PluginBridgeContext = createContext<PluginBridge | undefined>(undefined)

function useBridge(): PluginBridge {
  const bridge = useContext(PluginBridgeContext)
  if (!bridge) throw new Error('This is the UI of a plugin: it is only shown by the window of NosVibeBOT.')
  return bridge
}

/** The plugin whose UI this is. */
export function usePlugin(): Plugin {
  return useBridge()
}

/**
 * Hears what the plugin's Rust code tells its UI with `emit`, for as long as the component
 * is shown: what a `Host` emits without `clientId`, what a `Character` emits with the id of
 * its game client. Without `about`, hears nothing.
 *
 * The plugin knows whether anybody listens (`listening`), so that it can do what costs the
 * game something only while it is looked at. `onMissed` is told how many events were lost
 * when they came faster than the window took them; 0 when it is not known yet whether any
 * were, which is when a UI that can read again what it shows does so.
 */
export function usePluginEvents<T = unknown>(
  about: { clientId?: string } | undefined,
  onEvent: (event: T) => void,
  onMissed?: (count: number) => void,
) {
  const bridge = useBridge()
  const handlers = useRef({ onEvent, onMissed })
  handlers.current = { onEvent, onMissed }
  const listens = about !== undefined
  const clientId = about?.clientId
  useEffect(() => {
    if (!listens) return
    return bridge.listen(
      clientId,
      (event) => handlers.current.onEvent(event as T),
      (count) => handlers.current.onMissed?.(count),
    )
  }, [bridge, listens, clientId])
}
