// The tabs of a character's page. A tab is an entry of `CHARACTER_TABS`: the page shows
// them in that order, then the tabs of the plugins (plugins/characterTabs.tsx), and knows
// nothing else about any of them.

import type { ReactNode } from 'react'
import type { GameState } from '../../protocol.ts'
import { type Character, sourceOf } from '../party/party.ts'
import { CombatTab } from './CombatTab.tsx'
import { ConfigSlot } from './ConfigSlot.tsx'
import { DropTab } from './DropTab.tsx'
import { ItemsTab } from './ItemsTab.tsx'
import { OverviewTab } from './OverviewTab.tsx'
import { LoggingMark, PacketsTab } from './PacketsTab.tsx'
import { RouteTab } from './RouteTab.tsx'
import { SkillsTab } from './SkillsTab.tsx'
import type { Bot } from './useBot.ts'

interface TabProps {
  character: Character
  bot: Bot
}

interface TabBase {
  /** The part of the route that opens it: `#party/<client>/<key>`. */
  key: string
  label: string
  /**
   * Shown next to the label for as long as the page is open, for a tab that has something
   * to say, or to do, while another is open.
   */
  mark?: (character: Character) => ReactNode
}

export type CharacterTab = TabBase &
  (
    | {
        /** What there must be for the tab to show anything: a client is enough, or one with the DLL in it. */
        needs: 'client' | 'dll'
        render: (props: TabProps & { game?: GameState }) => ReactNode
      }
    | {
        /** A character in the game. The page says what is missing while there is none. */
        needs: 'character'
        render: (props: TabProps & { game: GameState }) => ReactNode
      }
  )

/** The tabs, in order. The first one is where the page opens. */
export const CHARACTER_TABS: CharacterTab[] = [
  { key: 'overview', label: 'Overview', needs: 'client', render: ({ character }) => <OverviewTab character={character} /> },
  {
    key: 'combat',
    label: 'Combat',
    needs: 'character',
    render: ({ character, bot }) => (
      <ConfigSlot kind="combat" bot={bot} source={sourceOf(character)}>
        {(combat, change) => combat && <CombatTab character={character} combat={combat} change={change} />}
      </ConfigSlot>
    ),
  },
  {
    key: 'skills',
    label: 'Skills',
    needs: 'character',
    render: ({ character, bot }) => (
      <ConfigSlot kind="skills" bot={bot} source={sourceOf(character)}>
        {(skills, change) =>
          skills && <SkillsTab character={character} rules={skills.rules} setRules={(rules) => change(() => ({ rules }))} />
        }
      </ConfigSlot>
    ),
  },
  {
    key: 'items',
    label: 'Items',
    needs: 'character',
    render: ({ character, bot }) => (
      <ConfigSlot kind="items" bot={bot} source={sourceOf(character)}>
        {(items, change) => items && <ItemsTab character={character} rules={items.rules} setRules={(rules) => change(() => ({ rules }))} />}
      </ConfigSlot>
    ),
  },
  {
    key: 'route',
    label: 'Route',
    needs: 'character',
    render: ({ character, bot, game }) => (
      <ConfigSlot kind="route" bot={bot} source={sourceOf(character)} map={game.map}>
        {(route, change) => route && <RouteTab character={character} map={game.map} route={route} change={change} />}
      </ConfigSlot>
    ),
  },
  {
    key: 'drops',
    label: 'Drop',
    needs: 'character',
    render: ({ character, bot }) => (
      <ConfigSlot kind="drops" bot={bot} source={sourceOf(character)}>
        {(drops, change) => drops && <DropTab character={character} drops={drops} change={change} />}
      </ConfigSlot>
    ),
  },
  {
    key: 'packets',
    label: 'Packets',
    // Packets go by before a character is chosen, too; only the config that blocks some needs one.
    needs: 'dll',
    mark: (character) => <LoggingMark character={character} />,
    render: ({ character, bot, game }) =>
      game ? (
        <ConfigSlot kind="packets" bot={bot} source={sourceOf(character)} optional>
          {(packets, change) => (
            <PacketsTab
              character={character}
              // Each change is made to the config as it is by then: two quick ones both count.
              config={packets && { rules: packets.blocked, change: (apply) => change((now) => ({ ...now, blocked: apply(now.blocked) })) }}
            />
          )}
        </ConfigSlot>
      ) : (
        <PacketsTab character={character} />
      ),
  },
]

/** The tab a route names among those the page has, or the first one. */
export const tabOf = (tabs: CharacterTab[], key: string | undefined): CharacterTab => tabs.find((tab) => tab.key === key) ?? tabs[0]!
