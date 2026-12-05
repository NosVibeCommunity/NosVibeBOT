import { type ChangeEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { commands } from '../../bridge/commands.ts'
import { Icon } from '@nosvibebot/ui'
import { openRoute } from '../../shared/router.ts'
import {
  CHECK_KIND,
  type Entry,
  type LayoutData,
  type LayoutSummary,
  SECTIONS,
  SECTION_LABEL,
  type Section,
  addMissing,
  ago,
  cloneLayout,
  compareVersions,
  dateTimeOf,
  isVersion,
  layoutsApi,
} from './layouts.ts'
import type { ClientInfo, LayoutCheck, LayoutProbe, LayoutProbeResult, LayoutTarget } from '../../protocol.ts'

// The layouts are a tab of the settings: `#settings/layouts/…`.
const go = (...parts: string[]) => openRoute(['settings', 'layouts', ...parts])

interface Sources {
  /** The game clients running on this PC. */
  clients: ClientInfo[]
}

/**
 * The layouts of the game client, one per version of the game executable: what NosVibeBOT
 * needs to know to read and drive that version (a tab of the settings). `path` is the route after `#settings/layouts`:
 * empty for the list, `[version]` for one layout, `['new', from?]` for a new one.
 */
export function Layouts({ path, clients }: { path: string[] } & Sources) {
  const creating = path[0] === 'new'
  return (
    <section className="layouts">
      {path.length === 0 ? (
        <LayoutList clients={clients} />
      ) : (
        <LayoutEditor
          key={path.join('/')}
          version={creating ? undefined : path[0]}
          from={creating ? path[1] : undefined}
          clients={clients}
        />
      )}
    </section>
  )
}

/** The game versions the running clients are of, with a client of each to check against. */
function runningVersions(clients: ClientInfo[]) {
  const found = new Map<string, { clientId: string; title: string }>()
  for (const client of clients) {
    const version = client.layout?.gameVersion
    if (version && !found.has(version)) found.set(version, { clientId: client.id, title: client.title })
  }
  return found
}

// ---- the list --------------------------------------------------------------------------

function LayoutList({ clients }: Sources) {
  const [layouts, setLayouts] = useState<LayoutSummary[]>()
  const [folder, setFolder] = useState<string>()
  const [error, setError] = useState<string>()

  useEffect(() => {
    layoutsApi
      .list()
      .then((r) => {
        setLayouts(r.layouts)
        setFolder(r.folder)
      })
      .catch((e: Error) => setError(e.message))
  }, [])

  const running = runningVersions(clients)
  const known = new Set(layouts?.map((l) => l.gameVersion))
  const latest = layouts?.[0]?.gameVersion
  const missing = [...running.keys()].filter((v) => layouts && !known.has(v)).sort(compareVersions)

  return (
    <div>
      <p className="hero-sub">
        What NosVibeBOT needs to know about each version of the game: code signatures, classes and field offsets. A game client is read with
        the layout of its version, or else with the highest one, which may not fit. When the game is updated, start a new layout from the
        latest one, check it against the new executable and fix what the check names. Each layout is a file
        {folder && (
          <>
            {' '}
            in <code>{folder}</code>
          </>
        )}
        : they can be passed on, and what is put there is used without a restart.
      </p>
      <div className="command">
        <button className="btn btn-go" onClick={() => go('new', ...(latest ? [latest] : []))}>
          <Icon name="plus" />
          New layout
        </button>
        <button className="btn btn-line" onClick={() => void commands.openFolder('layouts').catch((e: Error) => setError(e.message))}>
          <Icon name="file" />
          Open the folder
        </button>
        <div className="right muted">{layouts && `${layouts.length} version${layouts.length === 1 ? '' : 's'}`}</div>
      </div>

      {missing.length > 0 && (
        <p className="notice-line" data-tone="warn">
          Your game client runs version {missing.join(', ')}, which has no layout yet.{' '}
          <button className="link-btn" onClick={() => go('new', ...(latest ? [latest] : []))}>
            Start one from {latest ?? 'scratch'}
          </button>
        </p>
      )}
      {error && <p className="error">{error}</p>}
      {layouts && layouts.length === 0 && <div className="empty">No layout yet: NosVibeBOT cannot read any game client.</div>}
      {layouts && layouts.length > 0 && (
        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th>Game version</th>
                <th>File</th>
                <th className="num">Signatures</th>
                <th className="num">Classes</th>
                <th className="num">Fields</th>
                <th>Updated</th>
              </tr>
            </thead>
            <tbody>
              {layouts.map((layout, index) => (
                <tr
                  key={layout.gameVersion}
                  tabIndex={0}
                  onClick={() => go(layout.gameVersion)}
                  onKeyDown={(e) => e.key === 'Enter' && go(layout.gameVersion)}
                >
                  <td>
                    <b className="mono">{layout.gameVersion}</b>
                    {index === 0 && <em className="tag">latest</em>}
                    {running.has(layout.gameVersion) && <em className="tag">your client</em>}
                  </td>
                  <td className="clip" title={layout.problem}>
                    {layout.problem ? <span className="bad">cannot be used: {layout.problem}</span> : <span className="good">in use</span>}
                  </td>
                  <td className="num">{(layout.counts.globals ?? 0) + (layout.counts.functions ?? 0)}</td>
                  <td className="num">{layout.counts.classes ?? 0}</td>
                  <td className="num">{(layout.counts.fields ?? 0) + (layout.counts.constants ?? 0)}</td>
                  <td title={dateTimeOf(layout.updatedAt)}>{ago(layout.updatedAt)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  )
}

// ---- one layout --------------------------------------------------------------------------

type Tab = Section | 'json'

interface CheckRun {
  executable?: string
  gameVersion?: string
  ok: boolean
  checks: Map<string, LayoutCheck>
  /** Entries the check says the layout lacks, or that NosVibeBOT does not use. */
  missing: number
  unused: number
  failed: number
}

const checkKey = (kind: string, name: string) => `${kind}:${name}`

function LayoutEditor({ version, from, clients }: { version?: string; from?: string } & Sources) {
  const creating = version === undefined

  const [name, setName] = useState(version ?? '')
  const [data, setData] = useState<LayoutData>()
  /** When it was saved from here, in Unix seconds. */
  const [savedAt, setSavedAt] = useState<number>()
  const [dirty, setDirty] = useState(creating)
  const [busy, setBusy] = useState<string>()
  const [error, setError] = useState<string>()
  const [tab, setTab] = useState<Tab>('globals')
  const [filter, setFilter] = useState('')
  const [onlyProblems, setOnlyProblems] = useState(false)
  const [run, setRun] = useState<CheckRun>()

  const running = runningVersions(clients)
  const [target, setTarget] = useState('')
  const [filePath, setFilePath] = useState('')

  // The layout itself: the saved one, a copy of another to start a new one from, or empty.
  useEffect(() => {
    const source = version ?? from
    if (!source) {
      setData({ globals: {}, functions: {}, classes: {}, fields: {}, constants: {} })
      return
    }
    layoutsApi
      .get(source)
      .then(setData)
      .catch((e: Error) => setError(e.message))
  }, [version, from, creating])

  // Check against the client of the same version by default, or else any client.
  useEffect(() => {
    if (target) return
    const same = version && running.get(version)
    const first = same ?? running.values().next().value
    setTarget(first ? `client:${first.clientId}` : 'file')
  }, [target, version, running])

  const change = useCallback((update: (draft: LayoutData) => void) => {
    setData((prev) => {
      if (!prev) return prev
      const draft = cloneLayout(prev)
      update(draft)
      return draft
    })
    setDirty(true)
  }, [])

  const setEntry = (section: Section, key: string, prop: string, value: unknown) =>
    change((draft) => {
      const entries = (draft[section] ??= {})
      entries[key] = { ...(entries[key] ?? {}), [prop]: value }
    })

  const layoutTarget = (): LayoutTarget | undefined => {
    const [kind, clientId] = target.split(':')
    // A client that closed since it was picked cannot be checked against.
    if (kind === 'client' && clientId && clients.some((client) => client.id === clientId)) return { kind: 'client', clientId }
    if (kind === 'file' && filePath.trim()) return { kind: 'file', path: filePath.trim() }
    return undefined
  }

  const check = async () => {
    const where = layoutTarget()
    if (!data || !where) return
    setBusy('Checking…')
    setError(undefined)
    try {
      const reply = await commands.checkLayout(where, data)
      const checks = new Map(reply.checks.map((c) => [checkKey(c.kind, c.name), c]))
      setRun({
        executable: reply.executable,
        gameVersion: reply.gameVersion,
        ok: reply.ok,
        checks,
        failed: reply.checks.filter((c) => !c.ok).length,
        missing: reply.checks.filter((c) => !c.ok && c.detail === 'missing from the layout').length,
        unused: reply.checks.filter((c) => c.kind === 'layout').length,
      })
    } catch (e) {
      setError((e as Error).message)
    } finally {
      setBusy(undefined)
    }
  }

  const addMissingEntries = async () => {
    setBusy('Asking for the entries…')
    try {
      const template = await layoutsApi.template()
      let added = 0
      change((draft) => {
        added = addMissing(draft, template)
      })
      setError(added === 0 ? 'Nothing was missing.' : undefined)
    } catch (e) {
      setError((e as Error).message)
    } finally {
      setBusy(undefined)
    }
  }

  const save = async (as?: string) => {
    const saveAs = (as ?? name).trim()
    if (!data) return
    if (!isVersion(saveAs)) {
      setError('A game version is numbers separated by dots, e.g. 0.9.3.3261')
      return
    }
    const isNew = as !== undefined || creating
    if (isNew) {
      const exists = await layoutsApi.get(saveAs).then(
        () => true,
        () => false,
      )
      if (exists && !window.confirm(`There is a layout for ${saveAs} already. Replace it?`)) return
    }
    setBusy('Saving…')
    setError(undefined)
    try {
      await layoutsApi.save(saveAs, data)
      setDirty(false)
      if (saveAs !== version) {
        go(saveAs)
      } else {
        setSavedAt(Date.now() / 1000)
      }
    } catch (e) {
      setError((e as Error).message)
    } finally {
      setBusy(undefined)
    }
  }

  const saveAsNew = () => {
    const suggestion = run?.gameVersion && run.gameVersion !== version ? run.gameVersion : ''
    const as = window.prompt('Save this layout as game version:', suggestion)
    if (as) void save(as.trim())
  }

  const remove = async () => {
    if (!version || !window.confirm(`Delete the layout of ${version}? Game clients of that version are read with the highest one left.`))
      return
    try {
      await layoutsApi.remove(version)
      go()
    } catch (e) {
      setError((e as Error).message)
    }
  }

  const importFile = useRef<HTMLInputElement>(null)
  const onImport = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ''
    if (!file) return
    try {
      const parsed = JSON.parse(await file.text()) as LayoutData
      if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) throw new Error('not a JSON object')
      setData(parsed)
      setDirty(true)
      setRun(undefined)
    } catch (err) {
      setError(`Cannot import ${file.name}: ${(err as Error).message}`)
    }
  }

  const counts = useMemo(() => {
    const result = {} as Record<Section, { total: number; failed: number }>
    for (const section of SECTIONS) {
      const keys = Object.keys(data?.[section] ?? {})
      const failed = run ? [...run.checks.values()].filter((c) => c.kind === CHECK_KIND[section] && !c.ok).length : 0
      result[section] = { total: keys.length, failed }
    }
    return result
  }, [data, run])

  if (!data) {
    return (
      <div>
        <button className="btn btn-line" onClick={() => go()}>
          <Icon name="back" /> Layouts
        </button>
        {error ? <p className="error spaced-top">{error}</p> : <p className="muted loading-line">Loading…</p>}
      </div>
    )
  }

  const versionMismatch = run?.gameVersion && run.gameVersion !== (creating ? name : version)

  return (
    <div className="layout-editor">
      <div className="command">
        <button className="btn btn-line" onClick={() => go()} title="All layouts">
          <Icon name="back" />
        </button>
        {creating ? (
          <input
            className="field mono"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Game version, e.g. 0.9.3.3262"
            aria-label="Game version"
          />
        ) : (
          <b className="mono layout-version">{version}</b>
        )}
        <div className="right">
          {savedAt !== undefined && !dirty && <span className="muted small">saved {ago(savedAt)}</span>}
          {dirty && <span className="warn-text small">unsaved changes</span>}
          <button className="btn btn-go" onClick={() => void save()} disabled={busy !== undefined || (!dirty && !creating)}>
            <Icon name="check" />
            Save
          </button>
          {!creating && (
            <button className="btn btn-line" onClick={saveAsNew} disabled={busy !== undefined} title="Save a copy under another version">
              Save as…
            </button>
          )}
          <button className="btn btn-line" onClick={() => importFile.current?.click()} title="Replace with a JSON file">
            Import
          </button>
          <input ref={importFile} type="file" accept=".json,application/json" hidden onChange={onImport} />
          {!creating && (
            <button className="btn btn-stop" onClick={() => void remove()} title="Delete this layout">
              <Icon name="x" />
            </button>
          )}
        </div>
      </div>

      <div className="command check-bar">
        <select className="field" value={target} onChange={(e) => setTarget(e.target.value)} aria-label="Check against">
          {clients.map((client) => (
            <option key={client.id} value={`client:${client.id}`}>
              {client.game?.player.name || client.title} · {client.layout?.gameVersion ?? 'unknown version'}
            </option>
          ))}
          <option value="file">A game executable on this PC…</option>
        </select>
        {target === 'file' && (
          <input
            className="field grow mono"
            value={filePath}
            onChange={(e) => setFilePath(e.target.value)}
            placeholder="C:\Games\NosTale\NostaleClientX.exe"
            aria-label="Path of the game executable"
          />
        )}
        <button className="btn btn-go" onClick={() => void check()} disabled={busy !== undefined || !layoutTarget()}>
          Check
        </button>
        {run && (
          <span className={run.ok ? 'good' : 'bad'}>
            {run.ok ? 'Everything matches' : `${run.failed} problem${run.failed === 1 ? '' : 's'}`}
            {run.gameVersion && <span className="muted"> · executable {run.gameVersion}</span>}
          </span>
        )}
        <div className="right">
          {busy && <span className="muted">{busy}</span>}
          {run && run.missing > 0 && (
            <button className="btn btn-line" onClick={() => void addMissingEntries()} disabled={busy !== undefined}>
              <Icon name="plus" />
              Add {run.missing} missing
            </button>
          )}
        </div>
      </div>
      {versionMismatch && (
        <p className="notice-line" data-tone="warn">
          This executable is version {run.gameVersion}, not {creating ? name || 'the one being made' : version}.{' '}
          {creating ? (
            <button className="link-btn" onClick={() => setName(run.gameVersion ?? '')}>
              Use {run.gameVersion}
            </button>
          ) : (
            <button className="link-btn" onClick={saveAsNew}>
              Save this as {run.gameVersion}…
            </button>
          )}
        </p>
      )}
      {error && <p className="error">{error}</p>}

      <div className="tabs" role="tablist" aria-label="Sections">
        {SECTIONS.map((section) => (
          <button key={section} role="tab" aria-selected={tab === section} onClick={() => setTab(section)}>
            {SECTION_LABEL[section]} <span className="muted small">{counts[section].total}</span>
            {counts[section].failed > 0 && <span className="bad small"> · {counts[section].failed} failed</span>}
          </button>
        ))}
        <button role="tab" aria-selected={tab === 'json'} onClick={() => setTab('json')}>
          JSON
        </button>
      </div>

      {tab === 'json' ? (
        <JsonTab
          data={data}
          onApply={(next) => {
            setData(next)
            setDirty(true)
          }}
        />
      ) : (
        <>
          <div className="command">
            <label className="search grow-search">
              <Icon name="search" />
              <input
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                placeholder="Filter by name, value or note"
                aria-label="Filter"
              />
            </label>
            <label className="toggle compact">
              <input type="checkbox" className="switch" checked={onlyProblems} onChange={(e) => setOnlyProblems(e.target.checked)} />
              <span>Only problems</span>
            </label>
            <div className="right">
              <button
                className="btn btn-line"
                onClick={() => {
                  const key = window.prompt(
                    `Name of the new ${CHECK_KIND[tab]}:`,
                    tab === 'fields' || tab === 'constants' ? 'group.kName' : 'kName',
                  )
                  if (key) setEntry(tab, key.trim(), 'note', '')
                }}
              >
                <Icon name="plus" />
                Entry
              </button>
            </div>
          </div>
          <EntryTable
            section={tab}
            entries={data[tab] ?? {}}
            run={run}
            filter={filter.trim().toLowerCase()}
            onlyProblems={onlyProblems}
            onChange={(key, prop, value) => setEntry(tab, key, prop, value)}
            onRemove={(key) =>
              change((draft) => {
                delete draft[tab]?.[key]
              })
            }
          />
        </>
      )}

      <Probe target={layoutTarget()} />
    </div>
  )
}

/** A number as typed: a decimal integer becomes a number, anything else stays text ("0x1f8"). */
const typed = (text: string): number | string => (/^-?\d+$/.test(text.trim()) ? Number(text.trim()) : text.trim())
const shown = (value: unknown) => (value === undefined || value === null ? '' : String(value))

function EntryTable({
  section,
  entries,
  run,
  filter,
  onlyProblems,
  onChange,
  onRemove,
}: {
  section: Section
  entries: Record<string, Entry>
  run?: CheckRun
  filter: string
  onlyProblems: boolean
  onChange: (key: string, prop: string, value: unknown) => void
  onRemove: (key: string) => void
}) {
  // Entries the check names but the layout lacks are listed too, to be filled in.
  const missing = run
    ? [...run.checks.values()].filter((c) => c.kind === CHECK_KIND[section] && !(c.name in entries)).map((c) => c.name)
    : []
  const keys = [...Object.keys(entries), ...missing]
  const statusOf = (key: string) =>
    run?.checks.get(checkKey(CHECK_KIND[section], key)) ?? run?.checks.get(checkKey('layout', `${section}.${key}`))

  const rows = keys.filter((key) => {
    const status = statusOf(key)
    if (onlyProblems && (!status || status.ok)) return false
    if (!filter) return true
    return `${key} ${JSON.stringify(entries[key] ?? {})} ${status?.detail ?? ''}`.toLowerCase().includes(filter)
  })

  if (rows.length === 0) return <div className="empty">{onlyProblems ? 'No problem here.' : 'Nothing matches.'}</div>

  const input = (key: string, prop: keyof Entry, props: { className?: string; placeholder?: string; number?: boolean }) => (
    <input
      className={`field ${props.className ?? ''}`}
      value={shown(entries[key]?.[prop])}
      placeholder={props.placeholder}
      spellCheck={false}
      onChange={(e) => onChange(key, prop as string, props.number ? typed(e.target.value) : e.target.value)}
      aria-label={`${key} ${prop as string}`}
    />
  )

  return (
    <div className="table-wrap layout-table">
      <table className="table">
        <thead>
          <tr>
            <th>Name</th>
            {(section === 'globals' || section === 'functions') && <th>Pattern</th>}
            {section === 'globals' && <th>Operand</th>}
            {section === 'classes' && <th>Delphi class</th>}
            {section === 'classes' && <th>Size</th>}
            {section === 'fields' && <th>Offset</th>}
            {section === 'constants' && <th>Value</th>}
            <th>Note</th>
            <th>Check</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((key) => {
            const status = statusOf(key)
            const absent = !(key in entries)
            return (
              <tr key={key} data-state={status ? (status.kind === 'layout' ? 'unused' : status.ok ? 'ok' : 'bad') : undefined}>
                <td className="mono key">{key}</td>
                {(section === 'globals' || section === 'functions') && (
                  <td className="wide">{input(key, 'pattern', { className: 'mono pattern', placeholder: 'A1 ?? ?? ?? ?? 8B 00' })}</td>
                )}
                {section === 'globals' && <td>{input(key, 'operand', { className: 'mono num-input', number: true })}</td>}
                {section === 'classes' && <td>{input(key, 'name', { className: 'mono', placeholder: 'TSomething' })}</td>}
                {section === 'classes' && <td>{input(key, 'size', { className: 'mono num-input', placeholder: '0x0', number: true })}</td>}
                {section === 'fields' && <td>{input(key, 'offset', { className: 'mono num-input', placeholder: '0x0', number: true })}</td>}
                {section === 'constants' && <td>{input(key, 'value', { className: 'mono num-input', placeholder: '0', number: true })}</td>}
                <td className="wide">{input(key, 'note', { className: 'note-input', placeholder: absent ? 'missing' : '' })}</td>
                <td className="check-cell" title={status?.detail}>
                  {status ? (
                    <span className={status.kind === 'layout' ? 'muted' : status.ok ? 'good' : 'bad'}>
                      {status.kind === 'layout' ? 'unused' : status.ok ? 'ok' : 'fail'} <small>{status.detail}</small>
                    </span>
                  ) : (
                    <span className="muted">–</span>
                  )}
                </td>
                <td>
                  {!absent && (
                    <button className="icon-btn" onClick={() => onRemove(key)} title="Remove this entry" aria-label={`Remove ${key}`}>
                      <Icon name="x" />
                    </button>
                  )}
                </td>
              </tr>
            )
          })}
        </tbody>
      </table>
    </div>
  )
}

function JsonTab({ data, onApply }: { data: LayoutData; onApply: (data: LayoutData) => void }) {
  const [text, setText] = useState(() => JSON.stringify(data, null, 2))
  const [error, setError] = useState<string>()
  useEffect(() => setText(JSON.stringify(data, null, 2)), [data])
  const apply = () => {
    try {
      const parsed = JSON.parse(text) as LayoutData
      if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) throw new Error('not a JSON object')
      setError(undefined)
      onApply(parsed)
    } catch (e) {
      setError((e as Error).message)
    }
  }
  return (
    <div className="json-tab">
      <textarea
        className="field mono json-text"
        value={text}
        onChange={(e) => setText(e.target.value)}
        spellCheck={false}
        aria-label="Layout JSON"
      />
      <div className="command">
        <button className="btn btn-go" onClick={apply}>
          Apply
        </button>
        {error && <span className="error">{error}</span>}
        <span className="muted small">Numbers may be written as "0x1f8". Notes are for people: the game client never gets them.</span>
      </div>
    </div>
  )
}

/** Looks a pattern or a class up in the executable, to write or repair an entry. */
function Probe({ target }: { target?: LayoutTarget }) {
  const [pattern, setPattern] = useState('')
  const [operand, setOperand] = useState('')
  const [className, setClassName] = useState('')
  const [result, setResult] = useState<LayoutProbeResult>()
  const [busy, setBusy] = useState(false)

  const probe = async (request: LayoutProbe) => {
    if (!target) return
    setBusy(true)
    try {
      const reply = await commands.probeLayout(target, request)
      setResult(reply.result as LayoutProbeResult)
    } catch (e) {
      setResult({ error: (e as Error).message })
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="probe">
      <div className="section-head">
        <h2>Probe</h2>
        <span className="muted small">Where a pattern occurs in the executable chosen above, or what a class is.</span>
      </div>
      <div className="command">
        <input
          className="field grow mono"
          value={pattern}
          onChange={(e) => setPattern(e.target.value)}
          placeholder="Pattern: 8B 15 ?? ?? ?? ?? 8B 12"
          spellCheck={false}
          aria-label="Pattern"
        />
        <input
          className="field mono num-input"
          value={operand}
          onChange={(e) => setOperand(e.target.value)}
          placeholder="operand"
          aria-label="Operand"
        />
        <button
          className="btn btn-line"
          disabled={!target || busy || !pattern.trim()}
          onClick={() => void probe({ pattern: pattern.trim(), ...(operand.trim() ? { operand: Number(operand.trim()) } : {}) })}
        >
          Find
        </button>
        <div className="divider" />
        <input
          className="field mono"
          value={className}
          onChange={(e) => setClassName(e.target.value)}
          placeholder="Class: TPlayerObjManager"
          aria-label="Class name"
        />
        <button
          className="btn btn-line"
          disabled={!target || busy || !className.trim()}
          onClick={() => void probe({ class: className.trim() })}
        >
          Look up
        </button>
      </div>
      {busy && <p className="muted">Scanning…</p>}
      {result?.error && <p className="error">{result.error}</p>}
      {result?.matches && (
        <div className="probe-result">
          <p className={result.count === 1 ? 'good' : 'bad'}>
            {result.count === 0
              ? 'Not found'
              : result.count === 1
                ? 'Found exactly once'
                : `Found ${result.count} times: a signature must be unique`}
          </p>
          {result.matches.map((m) => (
            <div key={m.address} className="mono small">
              code at {m.address}
              {m.operand && (
                <>
                  {' '}
                  · operand {m.operand} {m.operandInImage === false && <span className="bad">(outside the executable)</span>}
                </>
              )}
            </div>
          ))}
        </div>
      )}
      {result?.classes && (
        <div className="probe-result">
          {result.classes.length === 0 && <p className="bad">No class has that name</p>}
          {result.classes.map((c) => (
            <div key={c.vmt} className="mono small">
              vmt {c.vmt} · instance size {c.size}
            </div>
          ))}
        </div>
      )}
    </section>
  )
}
