import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useCallback, useState } from 'react'
import { commands } from '../../bridge/commands.ts'
import type { BotStatus, BotView, Loadout } from '../../protocol.ts'
import { useSubscription } from '../../shared/useSubscription.ts'
import { idsOf, useLibrary } from '../configs/library.ts'
import { type Character, isPlayable } from '../party/party.ts'
import { attempt } from '../party/notices.ts'

export interface Bot {
  /** Which configs the character plays; absent until NosVibeBOT has answered. */
  loadout?: Loadout
  status: BotStatus
  /**
   * Gives the character other configs, by their ids: `change` is given what it plays when
   * its turn comes, which may be more than what is shown. NosVibeBOT remembers them, and a
   * running bot follows.
   */
  equip: (change: (now: Loadout) => Loadout) => void
  start: () => void
  stop: () => void
}

const STOPPED: BotStatus = { running: false }

/** A client plays what its character plays: another character in the same client is another bot. */
const botKey = (clientId: string, characterId: number | undefined) => ['bot', clientId, characterId]

/**
 * The bot of a character, for as long as something shows it: the configs the character
 * plays, and what the bot is doing, which NosVibeBOT tells as it changes. There is a bot to
 * talk to once the client is injected and a character is in the game.
 */
export function useBot(character: Character): Bot {
  const clientId = character.client.id
  const characterId = character.client.game?.player.id
  const key = botKey(clientId, characterId)
  const enabled = isPlayable(character)
  const queries = useQueryClient()
  const library = useLibrary()

  // Asked of this character: what another in the same client plays is not kept as its.
  const { data } = useQuery({
    queryKey: key,
    queryFn: () => commands.bot(clientId, characterId!),
    enabled: enabled && characterId !== undefined,
  })
  // What the bot is doing is told, first of all when the subscription starts; what an
  // answer says about it may be older than what was told since it was asked.
  // It is told of the character that was in the game then: not of the next one in the same client.
  const [told, setTold] = useState<{ of: number | undefined; status: BotStatus }>()
  useSubscription(enabled ? { topic: 'bot', clientId } : undefined, (update) => {
    if (update.type === 'bot') setTold({ of: characterId, status: update.status })
  })
  const status = enabled ? (told && told.of === characterId ? told.status : data?.status) : undefined

  const flush = library.flush
  const equip = useCallback(
    (change: (now: Loadout) => Loadout) =>
      void attempt(clientId, async () => {
        if (characterId === undefined) throw new Error('no character is in the game')
        // What was chosen a moment ago is part of what is changed.
        const now = queries.getQueryData<BotView>(key)?.loadout
        if (!now) throw new Error('what the character plays is not known yet')
        const loadout = change(now)
        // The loadout names configs by their ids: what was just edited must be there first.
        await flush(idsOf(loadout))
        // An answer that is on its way says what the character played before.
        await queries.cancelQueries({ queryKey: key })
        // Shown at once; what NosVibeBOT answers is what it really plays.
        queries.setQueryData<BotView>(key, (known) => known && { ...known, loadout })
        try {
          // For the character that is shown here, whichever is in the game by the time it arrives.
          queries.setQueryData(key, await commands.equip(clientId, characterId, loadout))
        } catch (e) {
          await queries.invalidateQueries({ queryKey: key })
          throw e
        }
      }),
    // `key` is made anew each time and says what these two do.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [clientId, characterId, flush, queries],
  )
  const start = useCallback(
    () =>
      void attempt(clientId, async () => {
        if (characterId === undefined) throw new Error('no character is in the game')
        // The bot plays the configs as NosVibeBOT holds them: what was just edited must be there first.
        const loadout = queries.getQueryData<BotView>(key)?.loadout ?? (await commands.loadout(clientId, characterId))
        await flush(idsOf(loadout))
        await commands.startBot(clientId, characterId)
      }),
    // `key` is made anew each time and says what these two do.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [clientId, characterId, flush, queries],
  )
  const stop = useCallback(() => void attempt(clientId, () => commands.stopBot(clientId)), [clientId])

  return { loadout: data?.loadout, status: status ?? STOPPED, equip, start, stop }
}
