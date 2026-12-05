import type { ReactNode } from 'react'
import { KIND_LABEL, emptyBody, useLibrary } from '../configs/library.ts'
import type {
  CombatConfig,
  ConfigBody,
  MacroConfig,
  DropConfig,
  ConfigKind,
  GameMap,
  ItemsConfig,
  Loadout,
  OwnedConfig,
  PacketsConfig,
  Route,
  SkillsConfig,
} from '../../protocol.ts'
import type { Source } from '../configs/ConfigContent.tsx'
import { ConfigPicker } from '../configs/ConfigPicker.tsx'
import { Icon } from '@nosvibebot/ui'
import type { Bot } from './useBot.ts'

/** What a config of each kind holds. */
interface Contents {
  combat: CombatConfig
  skills: SkillsConfig
  items: ItemsConfig
  route: Route
  drops: DropConfig
  packets: PacketsConfig
  macro: MacroConfig
}

type ContentOf<K extends ConfigKind> = Contents[K]

interface Props<K extends ConfigKind> {
  kind: K
  bot: Bot
  /** Whose game files the icons of the configs are read from. */
  source: Source
  /** For routes: the map the character is on. A route config is the route of one map. */
  map?: GameMap
  /** Whether the tab has something to show while no config is chosen. */
  optional?: boolean
  /** The tab. `content` is absent only for an `optional` tab without a config. */
  children: (content: ContentOf<K> | undefined, change: (apply: (content: ContentOf<K>) => ContentOf<K>) => void) => ReactNode
}

const mapOf = (config: OwnedConfig) => (config.kind === 'route' ? config.config.mapId : undefined)

/**
 * The config a character plays for one tab: the bar to choose, create and copy
 * it, and under it the tab that edits it. Editing changes the config itself, for every
 * character that plays it.
 */
export function ConfigSlot<K extends ConfigKind>({ kind, bot, source, map, optional, children }: Props<K>) {
  const library = useLibrary()
  const loadout = bot.loadout
  if (!loadout || !library.configs) return <p className="muted">{library.error ?? 'Reading the configs…'}</p>

  // What can be chosen here: for a route, the routes of this map.
  const fitting = library.configs
    .filter((config) => config.kind === kind && (kind !== 'route' || mapOf(config) === map?.id))
    .sort((a, b) => a.name.localeCompare(b.name))
  const chosenId =
    kind === 'route'
      ? loadout.routes.find((id) => fitting.some((config) => config.id === id))
      : loadout[kind as Exclude<ConfigKind, 'route' | 'macro'>]
  const chosen = fitting.find((config) => config.id === chosenId)

  // Only this slot is changed: what was chosen in another a moment ago stays chosen.
  const choose = (id: string | undefined) =>
    bot.equip((now): Loadout => {
      if (kind !== 'route') return { ...now, [kind]: id }
      // A map has one route: the one of this map makes way.
      const others = now.routes.filter((route) => !fitting.some((config) => config.id === route))
      return { ...now, routes: id ? [...others, id] : others }
    })
  const label = KIND_LABEL[kind].toLowerCase()
  const add = async (suggestion: string, body: ConfigBody, description?: string) => {
    const name = window.prompt(`Name of the new ${label} config`, suggestion)?.trim()
    if (!name) return
    const created = await library.create(name, body, { description })
    if (created) choose(created.id)
  }
  const create = () => add(kind === 'route' && map?.name ? map.name : `${KIND_LABEL[kind]} ${fitting.length + 1}`, emptyBody(kind, map))
  const rename = () => {
    const name = chosen && window.prompt('Name of the config', chosen.name)?.trim()
    if (chosen && name) library.rename(chosen.id, name)
  }

  return (
    <>
      <div className="cfgbar">
        <ConfigPicker
          configs={fitting}
          chosen={chosen}
          source={source}
          onChoose={choose}
          none={`Without one the bot ${WITHOUT[kind]}`}
          label={`${KIND_LABEL[kind]} config`}
        />
        <button className="chip" onClick={create}>
          <Icon name="plus" />
          New
        </button>
        {chosen && (
          <>
            <button className="chip" onClick={rename}>
              Rename
            </button>
            <button
              className="chip"
              onClick={() => add(`${chosen.name} (copy)`, { kind: chosen.kind, config: chosen.config } as ConfigBody, chosen.description)}
            >
              Duplicate
            </button>
          </>
        )}
        {library.error && <span className="error">{library.error}</span>}
        {chosen?.description && (
          <p className="cfgbar-about" title={chosen.description}>
            {chosen.description}
          </p>
        )}
      </div>
      {chosen ? (
        // The config was picked by its kind, which the types cannot follow.
        children(chosen.config as unknown as ContentOf<K>, (apply) =>
          library.change(chosen.id, (body) => ({ kind, config: apply(body.config as unknown as ContentOf<K>) }) as unknown as ConfigBody),
        )
      ) : optional ? (
        children(undefined, () => undefined)
      ) : (
        <div className="pane cfg-none">
          <p className="pane-empty">
            <b>
              No {label} config{kind === 'route' ? ' for this map' : ''}
            </b>
            {fitting.length > 0
              ? `Choose one above, or start a new one. Without it the bot ${WITHOUT[kind]}.`
              : `Start one here, or get one on the Configs page. Without it the bot ${WITHOUT[kind]}.`}
            <button className="btn btn-go" onClick={create}>
              <Icon name="plus" />
              New {label} config
            </button>
          </p>
        </div>
      )}
    </>
  )
}

/** What the bot does for a kind it has no config for. */
const WITHOUT: Record<ConfigKind, string> = {
  combat: 'fights every monster, the nearest first',
  skills: 'casts nothing',
  items: 'uses nothing',
  route: 'stays where it is and fights what comes near',
  drops: 'picks nothing up',
  packets: 'leaves the packets alone',
  macro: 'runs no macro',
}
