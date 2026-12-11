import { type ClientInfo, type PluginBridge, PluginBridgeContext } from '@nosvibebot/plugin-sdk'
import { Notice } from '@nosvibebot/ui'
import { type ReactNode, useMemo } from 'react'
import { commands } from '../bridge/commands.ts'
import { subscribe } from '../bridge/subscribe.ts'
import type { PluginView } from '../protocol.ts'
import { ErrorBoundary } from '../shell/ErrorBoundary.tsx'

interface Props {
  plugin: PluginView
  /** For something small next to what the window shows: nothing stands in its place when it cannot be shown. */
  quiet?: boolean
  /** What the plugin shows there. */
  children: ReactNode
}

/**
 * A place in the window where a plugin shows something. What stands in it talks to its
 * plugin through the window, and what breaks in it breaks alone: the rest of the window,
 * and the other plugins, go on.
 */
export function PluginSlot({ plugin, quiet, children }: Props) {
  const { manifest } = plugin
  const bridge = useMemo<PluginBridge>(
    () => ({
      manifest,
      ...(manifest.id === 'mobbing' && { openWindow: commands.openMobbingWindow, pinWindow: commands.pinMobbingWindow }),
      call: async <T,>(method: string, params?: unknown, about?: ClientInfo) => {
        // The character the UI means is the one it shows: named, so that the call is not
        // about whoever plays on that client when it arrives.
        const character = about?.game?.player.id
        if (about && character === undefined) throw new Error('No character is in the game on this game client.')
        const who = about && character !== undefined ? { clientId: about.id, characterId: character } : undefined
        return (await commands.pluginCall(manifest.id, who, method, params)) as T
      },
      listen: (clientId, onEvent, onMissed) =>
        subscribe({ topic: 'plugin', id: manifest.id, clientId }, (update) => {
          if (update.type === 'plugin') onEvent(update.event)
          else if (update.type === 'missed') onMissed(update.count)
        }),
    }),
    // A manifest is compiled into NosVibeBOT: the one of an id never changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [manifest.id],
  )

  if (!plugin.running) {
    if (quiet) return null
    return (
      <Notice tone={plugin.error ? 'bad' : 'warn'}>
        {plugin.error
          ? `${manifest.name} stopped: ${plugin.error}. Turn it off and on again under Plugins to start it anew.`
          : `${manifest.name} is not running.`}
      </Notice>
    )
  }
  return (
    <PluginBridgeContext value={bridge}>
      {/* Keyed: where one plugin broke, the next one shown in the same place starts whole. */}
      <ErrorBoundary key={manifest.id} what={`The plugin ${manifest.name}`} quiet={quiet}>
        {children}
      </ErrorBoundary>
    </PluginBridgeContext>
  )
}
