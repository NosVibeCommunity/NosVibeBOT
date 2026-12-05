import { useState } from 'react'
import { CharacterFrame, CharacterRow } from './CharacterCard.tsx'
import { Icon } from '@nosvibebot/ui'
import { commands } from '../../bridge/commands.ts'
import { openRoute } from '../../shared/router.ts'
import { idsOf, useLibrary } from '../configs/library.ts'
import { attempt } from './notices.ts'
import { type Character, isConnected, isOfficial, nameOf, needsAttention } from './party.ts'
import { RiskDialog } from './RiskDialog.tsx'

const isRunning = (c: Character) => isConnected(c) && c.client.botRunning === true

const FILTERS = [
  { key: 'all', label: 'All', test: () => true },
  { key: 'running', label: 'Botting', test: isRunning },
  { key: 'connected', label: 'In game', test: isConnected },
  { key: 'idle', label: 'Not injected', test: (c: Character) => !isConnected(c) && !needsAttention(c) },
  { key: 'issue', label: 'Needs you', test: needsAttention },
] as const

type FilterKey = (typeof FILTERS)[number]['key']
type View = 'frames' | 'rows'

const VIEW_KEY = 'nosvibebot.view'

function storedView(): View {
  try {
    return localStorage.getItem(VIEW_KEY) === 'rows' ? 'rows' : 'frames'
  } catch {
    return 'frames'
  }
}

/** The route of a character's own page. */
export const characterRoute = (c: Character) => ['party', c.client.id]

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? '' : 's'}`

interface Props {
  characters: Character[]
}

/** The party: every game client on this PC, as party frames or a list. */
export function Party({ characters }: Props) {
  const library = useLibrary()
  const [filter, setFilter] = useState<FilterKey>('all')
  const [query, setQuery] = useState('')
  const [view, setView] = useState<View>(storedView)

  const chooseView = (next: View) => {
    setView(next)
    try {
      localStorage.setItem(VIEW_KEY, next)
    } catch {
      // storage unavailable: the choice just does not persist
    }
  }

  // A client that is not the official game client is injected only once the player takes the risk.
  const [risky, setRisky] = useState<Character>()
  const injectNow = ({ client }: Character, atOwnRisk = false) => void attempt(client.id, () => commands.inject(client.id, atOwnRisk))
  const inject = (c: Character) => (isOfficial(c) ? injectNow(c) : setRisky(c))
  const toggleBot = ({ client }: Character) =>
    void attempt(client.id, async () => {
      if (client.botRunning) return void (await commands.stopBot(client.id))
      // The bot plays the configs as NosVibeBOT holds them: what was just edited must be there first.
      const characterId = client.game?.player.id
      if (characterId === undefined) throw new Error('no character is in the game')
      await library.flush(idsOf(await commands.loadout(client.id, characterId)))
      await commands.startBot(client.id, characterId)
    })
  const open = (c: Character) => openRoute(characterRoute(c))

  // "Inject all" leaves out a client that is not the official one: each of those is asked about on its own.
  const injectable = characters.filter((c) => c.client.status === 'ready' && isOfficial(c))
  const running = characters.filter(isRunning)
  const connected = characters.filter(isConnected).length
  const issues = characters.filter(needsAttention).length
  // Filters and search only earn their place once there is something to sort through.
  const crowd = characters.length > 1
  // Once the party is down to one, the hidden search and filter no longer apply.
  const test = FILTERS.find((f) => f.key === filter)!.test
  const needle = query.trim().toLowerCase()
  const shown = crowd ? characters.filter((c) => test(c) && (!needle || nameOf(c).toLowerCase().includes(needle))) : characters

  return (
    <section className="page party">
      <header className="hero">
        <div>
          <h1>Your party</h1>
          <p className="hero-sub">
            {characters.length === 0 ? (
              'Every game client running on this PC shows up here.'
            ) : (
              <>
                <b>
                  {connected} of {plural(characters.length, 'client')}
                </b>{' '}
                in game.{' '}
                {running.length > 0 ? (
                  <>
                    <b className="live">{plural(running.length, 'bot')}</b> running.
                  </>
                ) : (
                  'No bots running.'
                )}
                {issues > 0 && (
                  <>
                    {' '}
                    <b className="bad">{issues}</b> need{issues === 1 ? 's' : ''} you.
                  </>
                )}
              </>
            )}
          </p>
        </div>
        {(injectable.length > 0 || running.length > 0) && (
          <div className="hero-actions">
            {injectable.length > 0 && (
              <button className="btn btn-go" onClick={() => injectable.forEach(inject)}>
                <Icon name="play" />
                Inject all ({injectable.length})
              </button>
            )}
            {running.length > 0 && (
              <button className="btn btn-line btn-stop" onClick={() => running.forEach(toggleBot)}>
                <Icon name="stop" />
                Stop all bots ({running.length})
              </button>
            )}
          </div>
        )}
      </header>

      {crowd && (
        <div className="party-bar">
          <div className="segments" role="group" aria-label="Show">
            {FILTERS.map((f) => {
              const count = characters.filter(f.test).length
              if (count === 0 && f.key !== 'all' && f.key !== filter) return null
              return (
                <button key={f.key} aria-pressed={f.key === filter} data-key={f.key} onClick={() => setFilter(f.key)}>
                  {f.label}
                  <span>{count}</span>
                </button>
              )
            })}
          </div>
          <label className="search">
            <Icon name="search" />
            <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Find a character" aria-label="Find a character" />
            {query && (
              <button type="button" className="search-clear" onClick={() => setQuery('')} aria-label="Clear search">
                <Icon name="x" />
              </button>
            )}
          </label>
          <div className="views" role="group" aria-label="Layout">
            <button aria-pressed={view === 'frames'} onClick={() => chooseView('frames')} title="Party frames" aria-label="Party frames">
              <Icon name="grid" />
            </button>
            <button aria-pressed={view === 'rows'} onClick={() => chooseView('rows')} title="Compact list" aria-label="Compact list">
              <Icon name="rows" />
            </button>
          </div>
        </div>
      )}

      {shown.length === 0 ? (
        <Empty total={characters.length} />
      ) : view === 'frames' || !crowd ? (
        <div className="frames">
          {shown.map((c) => (
            <CharacterFrame
              key={c.client.id}
              character={c}
              onOpen={() => open(c)}
              onInject={() => inject(c)}
              onToggleBot={() => toggleBot(c)}
            />
          ))}
        </div>
      ) : (
        <div className="rows" role="list">
          {shown.map((c) => (
            <CharacterRow
              key={c.client.id}
              character={c}
              onOpen={() => open(c)}
              onInject={() => inject(c)}
              onToggleBot={() => toggleBot(c)}
            />
          ))}
        </div>
      )}
      {risky && <RiskDialog character={risky} onConfirm={() => injectNow(risky, true)} onClose={() => setRisky(undefined)} />}
    </section>
  )
}

/** Explains why the party is empty, starting from the most fundamental cause. */
function Empty({ total }: { total: number }) {
  const [icon, title, text] =
    total === 0
      ? (['play', 'No game clients running', 'Start NosTale. It shows up here on its own.'] as const)
      : (['search', 'No matching characters', 'Show all characters, or clear the search.'] as const)
  return (
    <div className="empty">
      <div className="empty-icon">
        <Icon name={icon} />
      </div>
      <b>{title}</b>
      <p>{text}</p>
    </div>
  )
}
