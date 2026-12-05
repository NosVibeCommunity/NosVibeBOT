import { type DragEvent, useRef, useState } from 'react'
import { type Source, mapLabelOf, summaryOf } from './ConfigContent.tsx'
import { ConfigModal, SetModal } from './ConfigModal.tsx'
import { Icon } from '@nosvibebot/ui'
import { readConfigFile } from './configFiles.ts'
import { CONFIG_KINDS, KIND_LABEL, type Library, idsOf, useLibrary } from './library.ts'
import type { Config, ConfigKind } from '../../protocol.ts'

const VIEWS = [
  { key: 'mine', label: 'My configs' },
  { key: 'sets', label: 'Sets' },
] as const

type View = (typeof VIEWS)[number]['key']

/** Whether a config is about what was searched for: its name, description or map. */
function matches(config: Config, query: string): boolean {
  const needle = query.trim().toLowerCase()
  if (!needle) return true
  const map = config.kind === 'route' ? mapLabelOf(config.config) : ''
  return [config.name, config.description ?? '', map].some((text) => text.toLowerCase().includes(needle))
}

/** The collection of the player: their configs and their sets. */
export function Configs({ source }: { source: Source }) {
  const library = useLibrary()
  const [view, setView] = useState<View>('mine')
  const [problems, setProblems] = useState<string[]>([])
  const [dropping, setDropping] = useState(false)
  const picker = useRef<HTMLInputElement>(null)

  /** Takes config files into the collection. */
  const upload = async (files: Iterable<File>) => {
    const failed: string[] = []
    for (const file of files) {
      try {
        const { name, description, body } = await readConfigFile(file)
        if (!(await library.create(name, body, { description }))) failed.push(`${file.name} was not accepted.`)
      } catch (e) {
        failed.push((e as Error).message)
      }
    }
    setProblems(failed)
    setView('mine')
  }
  const onDrop = (event: DragEvent) => {
    event.preventDefault()
    setDropping(false)
    void upload(event.dataTransfer.files)
  }

  return (
    <section
      className="page configs"
      data-dropping={dropping || undefined}
      onDragOver={(e) => {
        if (!e.dataTransfer.types.includes('Files')) return
        e.preventDefault()
        setDropping(true)
      }}
      onDragLeave={(e) => e.currentTarget === e.target && setDropping(false)}
      onDrop={onDrop}
    >
      <h1 className="page-title">Configs</h1>
      <p className="hero-sub">
        Each tab of a character's bot is a config of its own. Keep them here, combine them into sets, and pass them on as .yaml files.
      </p>

      <div className="command">
        <div className="chips" role="group" aria-label="What to show">
          {VIEWS.map(({ key, label }) => (
            <button key={key} className="chip" aria-pressed={view === key} onClick={() => setView(key)}>
              {label}
              {key === 'mine' && library.configs && <span>{library.configs.length}</span>}
              {key === 'sets' && library.sets && <span>{library.sets.length}</span>}
            </button>
          ))}
        </div>
        <div className="right">
          <input
            ref={picker}
            type="file"
            accept=".yaml,.yml"
            multiple
            hidden
            onChange={(e) => {
              if (e.target.files) void upload([...e.target.files])
              e.target.value = ''
            }}
          />
          <button className="btn btn-line" onClick={() => picker.current?.click()}>
            Add a .yaml file
          </button>
        </div>
      </div>

      {[library.error, ...problems].filter(Boolean).map((problem) => (
        <p key={problem} className="error">
          {problem}
        </p>
      ))}

      {view === 'mine' && <Mine library={library} source={source} />}
      {view === 'sets' && <Sets library={library} source={source} />}

      {dropping && <div className="drop-hint">Drop config files to add them to your collection</div>}
    </section>
  )
}

interface FilterProps {
  kind: ConfigKind | undefined
  onKind: (kind: ConfigKind | undefined) => void
  /** How many there are of a kind. */
  count: (kind: ConfigKind | undefined) => number
  query: string
  onQuery: (query: string) => void
}

function Filter({ kind, onKind, count, query, onQuery }: FilterProps) {
  return (
    <div className="command">
      <div className="chips" role="group" aria-label="Kind of config">
        {[undefined, ...CONFIG_KINDS].map((option) => (
          <button key={option ?? 'all'} className="chip" aria-pressed={kind === option} onClick={() => onKind(option)}>
            {option ? KIND_LABEL[option] : 'All'}
            <span>{count(option)}</span>
          </button>
        ))}
      </div>
      <div className="right">
        <label className="search">
          <Icon name="search" />
          <input value={query} onChange={(e) => onQuery(e.target.value)} placeholder="Find by name, description or map" />
          {query && (
            <button type="button" className="search-clear" onClick={() => onQuery('')} aria-label="Clear search">
              <Icon name="x" />
            </button>
          )}
        </label>
      </div>
    </div>
  )
}

interface RowProps {
  tag: string
  kind?: ConfigKind
  name: string
  detail: string
  /** What is said on the right of the row. */
  aside?: string
  onOpen: () => void
}

/** A config or a set in a list; opening it shows it in a dialog. */
function Row({ tag, kind, name, detail, aside, onOpen }: RowProps) {
  return (
    <li>
      <button className="cfg-row" onClick={onOpen}>
        <span className="kindtag" data-kind={kind}>
          {tag}
        </span>
        <span className="nm">
          <b>{name}</b>
          <span>{detail}</span>
        </span>
        {aside && <span className="aside">{aside}</span>}
      </button>
    </li>
  )
}

/** What a row says under the name of a config: its description, or what it holds. */
const detailOf = (config: Config) => config.description?.split('\n')[0] || summaryOf(config)

function Mine({ library, source }: { library: Library; source: Source }) {
  const [kind, setKind] = useState<ConfigKind>()
  const [query, setQuery] = useState('')
  const [openId, setOpenId] = useState<string>()
  const configs = library.configs
  if (!configs) return <p className="muted">Reading your configs…</p>

  const shown = configs
    .filter((config) => (!kind || config.kind === kind) && matches(config, query))
    .sort((a, b) => a.kind.localeCompare(b.kind) || a.name.localeCompare(b.name))
  const open = configs.find((config) => config.id === openId)

  return (
    <>
      <Filter
        kind={kind}
        onKind={setKind}
        count={(k) => configs.filter((config) => !k || config.kind === k).length}
        query={query}
        onQuery={setQuery}
      />
      {shown.length === 0 ? (
        <div className="empty">
          <b>{configs.length === 0 ? 'No configs yet' : 'Nothing matches'}</b>
          {configs.length === 0
            ? "Make one in a tab of a character's details, or drop a .yaml file here."
            : 'Try another kind or another search.'}
        </div>
      ) : (
        <ul className="cfg-list">
          {shown.map((config) => (
            <Row
              key={config.id}
              tag={KIND_LABEL[config.kind]}
              kind={config.kind}
              name={config.name}
              detail={detailOf(config)}
              onOpen={() => setOpenId(config.id)}
            />
          ))}
        </ul>
      )}
      {open && <ConfigModal key={open.id} config={open} library={library} source={source} onClose={() => setOpenId(undefined)} />}
    </>
  )
}

function Sets({ library, source }: { library: Library; source: Source }) {
  const [openId, setOpenId] = useState<string>()
  const { sets } = library
  if (!sets || !library.configs) return <p className="muted">Reading your sets…</p>

  const create = async () => {
    const name = window.prompt('Name of the new set')?.trim()
    const set = name ? await library.createSet(name, { routes: [] }) : undefined
    if (set) setOpenId(set.id)
  }
  const open = sets.find((set) => set.id === openId)

  return (
    <>
      <div className="m-actions">
        <button className="btn btn-line" onClick={create}>
          <Icon name="plus" />
          New set
        </button>
        <span className="muted">A set is one config per tab, plus routes. Give it to a character in its details.</span>
      </div>
      {sets.length === 0 ? (
        <div className="empty">
          <b>No sets yet</b>
          Start one here, or keep what a character plays as a set from its details.
        </div>
      ) : (
        <ul className="cfg-list">
          {[...sets]
            .sort((a, b) => a.name.localeCompare(b.name))
            .map((set) => (
              <Row
                key={set.id}
                tag="Set"
                name={set.name}
                detail={
                  idsOf(set.loadout)
                    .flatMap((id) => library.find(id)?.name ?? [])
                    .join(' · ') || 'Empty'
                }
                onOpen={() => setOpenId(set.id)}
              />
            ))}
        </ul>
      )}
      {open && <SetModal key={open.id} set={open} library={library} source={source} onClose={() => setOpenId(undefined)} />}
    </>
  )
}
