// What a character carries and can do. The game only tells when asked, so these are asked
// again every so often for as long as something on the page shows them, and not at all
// for what nobody looks at.

import { useQuery } from '@tanstack/react-query'
import { commands } from '../../bridge/commands.ts'
import type { Bag, Companion, Skill } from '../../protocol.ts'
import { type Character, isPlayable } from '../party/party.ts'

/** A character's skills as they were when last asked for. */
export interface SkillsSnapshot {
  skills: Skill[]
  /** The pets and the partner out when they were read, with their skills. */
  companions: Companion[]
  /** When they arrived (`performance.now()`): running cooldowns are counted down from here. */
  at: number
}

/**
 * What the character carries, asked again every `everyMs` (once, without it). `undefined`
 * until it was first answered, and for a character that is not in the game.
 */
export function useInventory(character: Character | undefined, everyMs?: number): Bag[] | undefined {
  const clientId = character?.client.id
  const { data } = useQuery({
    // Another character in the same client carries other things.
    queryKey: ['inventory', clientId, character?.client.game?.player.id],
    queryFn: () => commands.inventory(clientId!),
    enabled: character !== undefined && isPlayable(character),
    refetchInterval: everyMs,
  })
  return data
}

/** The character's skills and those of its companions; asked again like `useInventory`. */
export function useSkills(character: Character | undefined, everyMs?: number): SkillsSnapshot | undefined {
  const clientId = character?.client.id
  const { data } = useQuery({
    queryKey: ['skills', clientId, character?.client.game?.player.id],
    queryFn: async (): Promise<SkillsSnapshot> => ({ ...(await commands.skills(clientId!)), at: performance.now() }),
    enabled: character !== undefined && isPlayable(character),
    refetchInterval: everyMs,
  })
  return data
}
