import { type CSSProperties, useEffect, useMemo, useRef } from 'react'
import { GaugeBar, LevelPlate, State } from '../party/CharacterCard.tsx'
import { type Bot, useBot } from './useBot.ts'
import { Icon } from '@nosvibebot/ui'
import { Portrait } from '../party/Portrait.tsx'
import { hrefOf, replaceRoute } from '../../shared/router.ts'
import { idsOf, useLibrary } from '../configs/library.ts'
import {
  type Character,
  classLabel,
  integrityNotice,
  isConnected,
  isPlayable,
  layoutNotice,
  mapLabel,
  nameOf,
  tintOf,
} from '../party/party.ts'
import { pluginTabs } from '../../plugins/characterTabs.tsx'
import type { PluginView } from '../../protocol.ts'
import { useInventory, useSkills } from './queries.ts'
import { CHARACTER_TABS, type CharacterTab, tabOf } from './tabs.tsx'

interface Props {
  /** The character, or nothing once its game client has gone. */
  character: Character | undefined
  /** The tab in the route, if any: `#party/<client>/<tab>`. */
  tab: string | undefined
  /** The plugins: those that are on may add tabs of their own. */
  plugins: PluginView[]
}

/** A character's own page: who it is and how it fights, a tab per subject. */
export function CharacterPage({ character, tab, plugins }: Props) {
  if (!character) {
    return (
      <section className="page">
        <a className="back-link" href="#party">
          <Icon name="back" />
          Your party
        </a>
        <div className="empty spaced">
          <div className="empty-icon">
            <Icon name="search" />
          </div>
          <b>This character is not here</b>
          <p>Its game client closed. It comes back here once it runs again.</p>
        </div>
      </section>
    )
  }
  return <CharacterDetails key={character.client.id} character={character} tabKey={tab} plugins={plugins} />
}

function CharacterDetails({ character, tabKey, plugins }: { character: Character; tabKey: string | undefined; plugins: PluginView[] }) {
  const tabs = useMemo(() => [...CHARACTER_TABS, ...pluginTabs(plugins)], [plugins])
  const tab = tabOf(tabs, tabKey)

  const game = character.client.game
  const player = game?.player
  const notice = layoutNotice(character)
  const risk = integrityNotice(character)
  const playable = isPlayable(character)
  const bot = useBot(character)

  // Skills and inventory are asked for at once, so switching tabs feels instant.
  useInventory(character)
  useSkills(character)

  const base = ['party', character.client.id]
  const routeOf = (other: CharacterTab) => (other === tabs[0] ? base : [...base, other.key])
  // The tab row scrolls in a narrow window; keep the open tab in sight.
  const tabList = useRef<HTMLDivElement>(null)
  useEffect(() => {
    tabList.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }, [tab.key])

  return (
    <section className="char-page" style={{ '--tint': tintOf(character) } as CSSProperties} data-fits>
      <header className="char-head">
        <a className="back-link" href="#party">
          <Icon name="back" />
          Your party
        </a>
        <div className="char-id">
          <div className="frame-portrait">
            <Portrait character={character} />
            <LevelPlate character={character} />
          </div>
          <div className="char-title">
            <h1>{nameOf(character)}</h1>
            <p>
              <State character={character} />
              {game && (
                <span className="char-where">
                  {classLabel(game.player.class)} <span>in</span> {mapLabel(character)}
                </span>
              )}
            </p>
          </div>
          {player && (
            <div className="char-bars">
              <GaugeBar kind="hp" gauge={player.hp} />
              <GaugeBar kind="mp" gauge={player.mp} />
            </div>
          )}
          {playable && <BotControl bot={bot} />}
        </div>
      </header>

      <nav className="char-tabs" role="tablist" aria-label="Character details">
        <div className="char-tabs-list" ref={tabList}>
          {tabs.map((other) => (
            <a
              key={other.key}
              role="tab"
              id={`tab-${other.key}`}
              href={hrefOf(routeOf(other))}
              aria-selected={other.key === tab.key}
              onClick={(e) => {
                // Tabs swap in place: a history entry per tab would make Back walk through them.
                e.preventDefault()
                replaceRoute(routeOf(other))
              }}
            >
              {other.label}
              {other.mark?.(character)}
            </a>
          ))}
        </div>
        {playable && <SetPicker bot={bot} />}
      </nav>

      <div className="m-body char-body" role="tabpanel" aria-labelledby={`tab-${tab.key}`} data-fits>
        {character.error && (
          <p className="notice-line" data-tone="bad">
            {character.error}
          </p>
        )}
        {risk && (
          <p className="notice-line" data-tone={risk.tone} title={risk.hint}>
            {risk.text}
          </p>
        )}
        {notice && (
          <p className="notice-line" data-tone={notice.tone}>
            {notice.text}
          </p>
        )}
        {tab.needs !== 'client' && !isConnected(character) ? (
          <div className="empty">
            <b>Not injected</b>
            <p>Inject NosVibeBOT into this game client to see this.</p>
          </div>
        ) : tab.needs !== 'character' ? (
          tab.render({ character, bot, game })
        ) : game ? (
          tab.render({ character, bot, game })
        ) : (
          <div className="empty">
            <b>No character</b>
            <p>This game client has no character in the game yet.</p>
          </div>
        )}
      </div>
    </section>
  )
}

/** Gives the character all the configs of a set at once, or keeps what it plays now as a set. */
function SetPicker({ bot }: { bot: Bot }) {
  const library = useLibrary()
  const loadout = bot.loadout
  if (!loadout || !library.sets) return null

  const same = (other: typeof loadout) => JSON.stringify(idsOf(other)) === JSON.stringify(idsOf(loadout))
  const worn = library.sets.find((set) => same(set.loadout))
  const keep = () => {
    const name = window.prompt('Name of the set')?.trim()
    if (name) void library.createSet(name, loadout)
  }
  return (
    <div className="set-picker">
      <label>
        <span>Set</span>
        <select
          className="field"
          value={worn?.id ?? ''}
          onChange={(e) => {
            const set = library.sets?.find((s) => s.id === e.target.value)
            if (set) bot.equip(() => set.loadout)
          }}
        >
          <option value="">{library.sets.length === 0 ? 'No sets yet' : 'Custom'}</option>
          {library.sets.map((set) => (
            <option key={set.id} value={set.id}>
              {set.name}
            </option>
          ))}
        </select>
      </label>
      <button
        className="chip"
        disabled={worn !== undefined || idsOf(loadout).length === 0}
        title="Keep the configs this character plays as a set"
        onClick={keep}
      >
        Save as set
      </button>
    </div>
  )
}

/** What the character's bot is doing, and the button that starts and stops it. */
function BotControl({ bot }: { bot: Bot }) {
  const { running, activity, error } = bot.status
  const detail = running ? activity : (error ?? (bot.loadout ? 'Ready to start' : 'Set it up in the tabs below'))
  return (
    <div className="botctl" data-running={running || undefined}>
      <p>
        <b>{running ? 'Bot running' : 'Bot stopped'}</b>
        <span className={!running && error ? 'error' : undefined} title={detail}>
          {detail}
        </span>
      </p>
      {running ? (
        <button className="act stop" onClick={bot.stop}>
          <Icon name="stop" />
          Stop bot
        </button>
      ) : (
        <button className="act start" onClick={bot.start} disabled={!bot.loadout}>
          <Icon name="play" />
          Start bot
        </button>
      )}
    </div>
  )
}
