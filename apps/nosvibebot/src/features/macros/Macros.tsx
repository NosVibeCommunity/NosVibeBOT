import { type FormEvent, useEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '@nosvibebot/ui'
import { MacroEditor } from './MacroEditor.tsx'
import { commands } from '../../bridge/commands.ts'
import { useLibrary } from '../configs/library.ts'
import { characterKey, emptyMacro, flatten, newCharacter, stepText, triggerText } from './model.ts'
import { useMacros } from './useMacros.ts'
import { openRoute } from '../../shared/router.ts'
import { attempt } from '../party/notices.ts'
import { type Character, isPlayable, nameOf } from '../party/party.ts'
import type { MacroConfig, MacroLogLine, MacroMember, MacroRun, MacrosView, OwnedConfig } from '../../protocol.ts'
import { MACRO_API } from '../../protocol.ts'

interface Props {
  characters: Character[]
  /** The route after `#macros`: the id of the macro open, if one is. */
  path: string[]
}

/** The macros of the characters in the game, by client id; absent until NosVibeBOT has told about one. */
type Views = Record<string, MacrosView>

/** Stops one run of a macro. */
const stopRun = (clientId: string, runId: string) => void attempt(clientId, () => commands.stopMacro(clientId, runId))

/** Asks for images and names without naming a game client: any that is around will do. */
const ANY_CLIENT = { clientId: '' }

type MacroOf = OwnedConfig & { kind: 'macro'; config: MacroConfig }
const isMacro = (config: OwnedConfig): config is MacroOf => config.kind === 'macro'

/** The macros among the player's configs, by name: as the sidebar lists them under Macros. */
export const macrosOf = (configs: OwnedConfig[] | undefined): MacroOf[] =>
  (configs ?? []).filter(isMacro).sort((a, b) => a.name.localeCompare(b.name))
const time = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' })
const STATE_LABEL: Record<MacroRun['state'], string> = { running: 'Running', finished: 'Finished', stopped: 'Stopped', failed: 'Failed' }
const playableOf = (characters: Character[]) => characters.filter(isPlayable)

interface RunOf {
  run: MacroRun
  character: Character
}

type Casts = Record<string, Record<string, string>>
const CAST_KEY = 'nosvibebot.macroCasts'

function readCasts(): Casts {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(CAST_KEY) ?? '{}')
    const isRecord = (value: unknown): value is Record<string, unknown> =>
      typeof value === 'object' && value !== null && !Array.isArray(value)
    // Casts saved before 0.2.0 name a game client as "local/<client id>".
    const clientId = (value: string) => (value.startsWith('local/') ? value.slice('local/'.length) : value)
    if (!isRecord(saved)) return {}
    // What is not a cast is left out on its own: the casts beside it are still good.
    const casts: Casts = {}
    for (const [macroId, cast] of Object.entries(saved)) {
      if (!isRecord(cast)) continue
      casts[macroId] = Object.fromEntries(
        Object.entries(cast).flatMap(([name, value]) => (typeof value === 'string' ? [[name, clientId(value)]] : [])),
      )
    }
    return casts
  } catch {
    return {}
  }
}

function castOf(config: MacroConfig, chosen: Record<string, string>, playable: Character[]): (Character | undefined)[] {
  const keys = config.characters.map((c) => characterKey(c.name))
  const result: (Character | undefined)[] = keys.map((key) => playable.find((c) => c.client.id === chosen[key]))
  const taken = new Set(result.flatMap((c) => (c ? [c.client.id] : [])))
  keys.forEach((key, index) => {
    if (result[index] || chosen[key] === '') return
    const free = playable.find((c) => !taken.has(c.client.id))
    if (free) {
      result[index] = free
      taken.add(free.client.id)
    }
  })
  return result
}

/**
 * The Macros page. The player's macros are in the sidebar, under Macros: `path` is the route after `#macros`, the id
 * of the one open (its builder and logs). Without one, or with `new`, it is the form that makes a new macro.
 */
export function Macros({ characters, path }: Props) {
  const library = useLibrary()
  const playable = playableOf(characters)
  const [casts, setCasts] = useState<Casts>(readCasts)

  const views = useMacros(playable.map((c) => c.client.id))
  const failed = playable.filter((c) => c.error)

  const macros = macrosOf(library.configs)
  const chosen = macros.find((config) => config.id === path[0])

  const runs: RunOf[] = playable.flatMap((character) => (views[character.client.id]?.runs ?? []).map((run) => ({ run, character })))
  const runningOf = (id: string) => runs.filter(({ run }) => run.macroId === id && run.state === 'running')

  const create = async (name: string, config: MacroConfig, description?: string) => {
    const created = await library.create(name, { kind: 'macro', config }, { description })
    if (created) openRoute(['macros', created.id])
  }

  const setCast = (macroId: string, characterName: string, key: string | undefined) =>
    setCasts((all) => {
      const next = { ...all, [macroId]: { ...all[macroId], [characterKey(characterName)]: key ?? '' } }
      try {
        localStorage.setItem(CAST_KEY, JSON.stringify(next))
      } catch {
        // storage unavailable
      }
      return next
    })

  return (
    <div className="page macros">
      {library.error && (
        <p className="notice-line" data-tone="bad" role="alert">
          {library.error}. The last change may not be saved.
        </p>
      )}
      {failed.map((c) => (
        <p key={c.client.id} className="notice-line" data-tone="bad" role="alert">
          {nameOf(c)}: {c.error}
        </p>
      ))}
      {chosen ? (
        <MacroStudio
          key={chosen.id}
          config={chosen}
          playable={playable}
          runs={runs}
          views={views}
          run={runningOf(chosen.id)[0]?.run ?? lastRunOf(runs, chosen.id)}
          cast={castOf(chosen.config, casts[chosen.id] ?? {}, playable)}
          onCast={(index, key) => setCast(chosen.id, chosen.config.characters[index]!.name, key)}
        />
      ) : (
        <>
          <header className="macros-head">
            <h1 className="page-title">Macros</h1>
            <p className="hero-sub">
              Routines your characters run step by step: by hand, on a timer, or when something happens. Yours are in the sidebar, under
              Macros.
            </p>
          </header>
          <NewMacro count={macros.length} onCreate={create} />
        </>
      )}
    </div>
  )
}

/** Makes a new macro: for one character, or for two that play it together. */
function NewMacro({ count, onCreate }: { count: number; onCreate: (name: string, config: MacroConfig) => Promise<void> }) {
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)

  const submit = async (party: boolean, e?: FormEvent) => {
    e?.preventDefault()
    if (busy) return
    setBusy(true)
    const label = name.trim() || (party ? `Party macro ${count + 1}` : `My macro ${count + 1}`)
    const config: MacroConfig = party
      ? { api: MACRO_API, trigger: { type: 'manual' }, characters: [newCharacter('Leader'), newCharacter('Partner')] }
      : emptyMacro()
    try {
      await onCreate(label, config)
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="starter">
      <div className="starter-head">
        <span className="starter-icon">
          <Icon name="plus" />
        </span>
        <div>
          <h2>New macro</h2>
          <p>Name it, then teach the character its routine step by step: when it starts, what it does, and when it is done.</p>
        </div>
      </div>
      <form className="starter-blank" onSubmit={(e) => void submit(false, e)}>
        <input
          className="field grow"
          value={name}
          maxLength={80}
          placeholder="Name it, e.g. Buff and mount"
          aria-label="Name of the new macro"
          onChange={(e) => setName(e.target.value)}
          autoFocus
        />
        <button type="submit" className="btn btn-go" disabled={busy}>
          <Icon name="plus" />
          Create
        </button>
        <button
          type="button"
          className="btn btn-line"
          disabled={busy}
          onClick={() => void submit(true)}
          title="A macro two characters play together"
        >
          <Icon name="users" />
          For two characters
        </button>
      </form>
    </section>
  )
}

function lastRunOf(runs: RunOf[], macroId: string): MacroRun | undefined {
  return runs
    .filter(({ run }) => run.macroId === macroId && run.state === 'failed')
    .sort((a, b) => (b.run.endedAt ?? 0) - (a.run.endedAt ?? 0))[0]?.run
}

interface StudioProps {
  config: MacroOf
  playable: Character[]
  runs: RunOf[]
  views: Views
  run?: MacroRun
  cast: (Character | undefined)[]
  onCast: (index: number, key: string | undefined) => void
}

/** Focused workspace for one macro: Builder tab + Activity & Logs tab. */
function MacroStudio({ config, playable, runs, views, run, cast, onCast }: StudioProps) {
  const library = useLibrary()
  const [view, setView] = useState<'builder' | 'logs'>('builder')
  const [menu, setMenu] = useState(false)
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!menu) return
    const away = (event: PointerEvent) => !box.current?.contains(event.target as Node) && setMenu(false)
    document.addEventListener('pointerdown', away)
    return () => document.removeEventListener('pointerdown', away)
  }, [menu])

  const remove = () => {
    if (!window.confirm(`Delete "${config.name}"? Characters stop running it, and routes that run it skip it.`)) return
    library.remove(config.id)
    openRoute(['macros'])
  }
  const duplicate = () =>
    void library
      .create(`${config.name} (copy)`, { kind: 'macro', config: config.config }, { description: config.description })
      .then((copy) => copy && openRoute(['macros', copy.id]))

  const thisRunning = runs.filter((r) => r.run.macroId === config.id && r.run.state === 'running')
  const logCount = playable.flatMap((c) => (views[c.client.id]?.logs ?? []).filter((l) => l.name === config.name)).length

  const activeWhere = useMemo(() => {
    const active = thisRunning[0]?.run
    if (!active) return undefined
    const columns = config.config.characters
    const parts = columns.flatMap((column, index) => {
      const at = active.steps?.[index]
      if (!at || column.program.type !== 'steps') return []
      const step = flatten(column.program.steps)[at - 1]
      if (!step) return []
      return [`${columns.length > 1 ? `${column.name}, ` : ''}step ${at}: ${stepText(step)}`]
    })
    return parts.join('; ') || 'Starting…'
  }, [thisRunning, config.config.characters])

  return (
    <div className="macro-studio">
      <header className="macro-head">
        <div className="macro-title-block">
          <input
            className="macro-name"
            aria-label="Name of the macro"
            value={config.name}
            maxLength={80}
            onChange={(e) => library.rename(config.id, e.target.value)}
            onBlur={(e) => !e.target.value.trim() && library.rename(config.id, 'Macro')}
          />
          <textarea
            className="macro-description"
            placeholder="Add a note on what this macro does"
            aria-label="Note"
            maxLength={1000}
            rows={1}
            value={config.description ?? ''}
            onChange={(e) => library.describe(config.id, e.target.value)}
          />
        </div>

        <div className="macro-head-right">
          <RunControls config={config} playable={playable} cast={cast} views={views} />
          <div className="menu" ref={box}>
            <button type="button" className="icon-btn" aria-label="More for this macro" aria-expanded={menu} onClick={() => setMenu(!menu)}>
              <Icon name="more" />
            </button>
            {menu && (
              <div className="menu-list" role="menu">
                <button type="button" role="menuitem" onClick={() => (setMenu(false), duplicate())}>
                  <Icon name="copy" />
                  Duplicate
                </button>
                <button type="button" role="menuitem" className="danger" onClick={() => (setMenu(false), remove())}>
                  <Icon name="x" />
                  Delete macro
                </button>
              </div>
            )}
          </div>
        </div>
      </header>

      <nav className="macro-tabs" role="tablist" aria-label="Macro view">
        <button type="button" role="tab" aria-selected={view === 'builder'} onClick={() => setView('builder')}>
          Builder
        </button>
        <button type="button" role="tab" aria-selected={view === 'logs'} onClick={() => setView('logs')}>
          Activity
          {thisRunning.length > 0 ? (
            <i className="tab-live-dot" title="Running now" />
          ) : logCount > 0 ? (
            <span className="tab-count">{logCount}</span>
          ) : null}
        </button>
      </nav>

      {view === 'builder' && (thisRunning.length > 0 || run?.state === 'failed') && (
        <div className="live-run" data-state={thisRunning.length > 0 ? 'running' : 'failed'}>
          <i className="run-dot" data-state={thisRunning.length > 0 ? 'running' : 'failed'} />
          <span className="live-run-text">
            <b>{thisRunning.length > 0 ? 'Running now' : 'The last run failed'}</b>
            <span>{thisRunning.length > 0 ? activeWhere : run?.error}</span>
          </span>
          <button type="button" className="link-btn" onClick={() => setView('logs')}>
            See activity
          </button>
        </div>
      )}

      {view === 'builder' ? (
        <MacroEditor
          config={config.config}
          onChange={(macro) => library.change(config.id, () => ({ kind: 'macro', config: macro }))}
          source={ANY_CLIENT}
          playable={playable}
          cast={cast}
          onCast={onCast}
          run={run}
        />
      ) : (
        <Activity runs={runs} playable={playable} chosen={config} views={views} />
      )}
    </div>
  )
}

/** Running a macro with the characters chosen, plus a clear Auto-run switch for triggered macros. */
function RunControls({
  config,
  playable,
  cast,
  views,
}: {
  config: MacroOf
  playable: Character[]
  cast: (Character | undefined)[]
  views: Views
}) {
  const library = useLibrary()
  const columns = config.config.characters
  const triggered = config.config.trigger.type !== 'manual'
  const leader = cast[0]
  const members: MacroMember[] = columns.flatMap((column, index) => {
    const c = cast[index]
    return c ? [{ character: characterKey(column.name), clientId: c.client.id }] : []
  })
  const missing = columns.filter((_, index) => !cast[index])
  const twice = new Set(cast.flatMap((c) => (c ? [c.client.id] : []))).size < cast.filter(Boolean).length
  const ready = leader !== undefined && missing.length === 0 && !twice
  const running = playable.flatMap((c) =>
    (views[c.client.id]?.runs ?? []).filter((run) => run.macroId === config.id && run.state === 'running').map((run) => ({ run, c })),
  )
  const armed = playable.flatMap((c) => (views[c.client.id]?.armed ?? []).filter((a) => a.macroId === config.id).map(() => c))

  // NosVibeBOT runs the macro, and the configs it names, as it holds them: what was just
  // edited must be there first.
  const played = [config.id, ...config.config.characters.flatMap((c) => Object.values(c.configs ?? {}))]
  const run = () =>
    leader &&
    void attempt(leader.client.id, async () => {
      await library.flush(played)
      await commands.runMacro(leader.client.id, config.id, members)
    })
  const arm = (on: boolean, at: Character | undefined = leader) =>
    at &&
    void attempt(at.client.id, async () => {
      if (!on) return commands.disarmMacro(at.client.id, config.id)
      await library.flush(played)
      await commands.armMacro(at.client.id, config.id, members)
    })

  const problem =
    playable.length === 0
      ? 'No character is in the game'
      : missing.length > 0
        ? `Pick who plays ${missing.map((c) => c.name).join(', ')}`
        : twice
          ? 'Each role needs a different character'
          : undefined

  return (
    <div className="run-controls">
      {problem && running.length === 0 && (
        <span className="run-problem" title={problem}>
          {problem}
        </span>
      )}
      {triggered && (
        <label
          className="arm-switch"
          title={`When switched on, this macro starts automatically (${triggerText(config.config.trigger).toLowerCase()}). Resets if NosVibeBOT restarts.`}
        >
          <input
            className="switch"
            type="checkbox"
            checked={armed.length > 0}
            disabled={!ready && armed.length === 0}
            onChange={(e) => (e.target.checked ? arm(true) : armed.forEach((c) => arm(false, c)))}
          />
          <span>Auto-run</span>
        </label>
      )}
      {running.length > 0 ? (
        <button
          type="button"
          className="btn btn-line btn-stop small"
          onClick={() => running.forEach(({ run: r, c }) => stopRun(c.client.id, r.runId))}
        >
          <Icon name="stop" />
          Stop
        </button>
      ) : (
        <button type="button" className="btn btn-go small" disabled={!ready} onClick={run} title={problem ?? 'Run this macro now'}>
          <Icon name="play" />
          Run now
        </button>
      )}
    </div>
  )
}

/** Runs and log lines for the selected macro (or all macros). */
function Activity({ runs, playable, chosen, views }: { runs: RunOf[]; playable: Character[]; chosen?: MacroOf; views: Views }) {
  const library = useLibrary()
  const [onlyChosen, setOnlyChosen] = useState(true)
  const relevant = (macroId: string) => !onlyChosen || !chosen || macroId === chosen.id
  const running = runs.filter(({ run }) => run.state === 'running' && relevant(run.macroId))
  const recent = runs
    .filter(({ run }) => run.state !== 'running' && relevant(run.macroId))
    .sort((a, b) => (b.run.endedAt ?? 0) - (a.run.endedAt ?? 0))
    .slice(0, 6)
  const lines: (MacroLogLine & { who: string })[] = playable
    .flatMap((c) => (views[c.client.id]?.logs ?? []).map((line) => ({ ...line, who: nameOf(c) })))
    .filter((line) => !onlyChosen || !chosen || line.name === chosen.name)
    .sort((a, b) => a.time - b.time)
    .slice(-300)
  const stop = ({ run, character }: RunOf) => stopRun(character.client.id, run.runId)
  const whereOf = useMemo(
    () =>
      ({ run }: RunOf): string | undefined => {
        const config = library.find(run.macroId)
        if (config?.kind !== 'macro' || run.state !== 'running') return undefined
        const columns = config.config.characters
        const parts = columns.flatMap((column, index) => {
          const at = run.steps?.[index]
          if (!at || column.program.type !== 'steps') return []
          const step = flatten(column.program.steps)[at - 1]
          if (!step) return []
          return [`${columns.length > 1 ? `${column.name}: ` : ''}${at}. ${stepText(step)}`]
        })
        return parts.length ? parts.join(' · ') : undefined
      },
    [library],
  )

  return (
    <div className="macro-activity-tab">
      <div className="macro-activity-bar">
        <div className="chips">
          <button type="button" className="chip" aria-pressed={onlyChosen} onClick={() => setOnlyChosen(true)}>
            This macro
          </button>
          <button type="button" className="chip" aria-pressed={!onlyChosen} onClick={() => setOnlyChosen(false)}>
            All macros
          </button>
        </div>
        {running.length > 1 && (
          <button type="button" className="btn btn-line btn-stop small" onClick={() => running.forEach(stop)}>
            <Icon name="stop" />
            Stop all ({running.length})
          </button>
        )}
      </div>

      {(running.length > 0 || recent.length > 0) && (
        <ul className="run-list">
          {[...running, ...recent].map((entry) => {
            const where = whereOf(entry)
            return (
              <li key={entry.run.runId} className="macro-run" data-state={entry.run.state}>
                <i className="run-dot" data-state={entry.run.state} />
                <span>
                  <b>{onlyChosen ? STATE_LABEL[entry.run.state] : `${entry.run.name} · ${STATE_LABEL[entry.run.state].toLowerCase()}`}</b>
                  <small className="muted">
                    {time(entry.run.endedAt ?? entry.run.startedAt)} · {entry.run.cause}
                    {where && ` · ${where}`}
                  </small>
                  {entry.run.error && <small className="run-error">{entry.run.error}</small>}
                </span>
                {entry.run.state === 'running' && (
                  <button type="button" className="btn btn-line btn-stop small" onClick={() => stop(entry)}>
                    <Icon name="stop" />
                    Stop
                  </button>
                )}
              </li>
            )
          })}
        </ul>
      )}

      {lines.length === 0 ? (
        <div className="empty">
          <div className="empty-icon">
            <Icon name="list" />
          </div>
          <b>No activity yet</b>
          <p>Press “Run now” or turn on Auto-run to see live step progress and log messages here.</p>
        </div>
      ) : (
        <ol className="log-lines macro-log-box" ref={(list) => list?.scrollTo({ top: list.scrollHeight })}>
          {lines.map((line, index) => (
            <li key={`${line.time}-${index}`} data-level={line.level}>
              <time>{time(line.time)}</time>
              <span>{onlyChosen ? line.text : `${line.name}: ${line.text}`}</span>
            </li>
          ))}
        </ol>
      )}
    </div>
  )
}
