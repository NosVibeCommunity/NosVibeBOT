import { type CSSProperties, type ReactNode, useEffect, useRef, useState } from 'react'
import { KIND_LABEL, type Library, idsOf } from './library.ts'
import type { ConfigBody, ConfigKind, ConfigSet, Loadout, OwnedConfig } from '../../protocol.ts'
import { ConfigContent, type Source, mapLabelOf, summaryOf } from './ConfigContent.tsx'
import { ConfigPicker } from './ConfigPicker.tsx'
import { Icon } from '@nosvibebot/ui'

/** The colour of each kind of config, as the tags of the Configs page show it. */
const TINT: Record<ConfigKind, string> = {
  combat: 'var(--hp)',
  skills: 'var(--magician)',
  items: 'var(--go)',
  route: 'var(--mp)',
  drops: 'var(--martial)',
  packets: 'var(--warn)',
  macro: 'var(--focus)',
}

const MAX_DESCRIPTION = 1000

const dateOf = (seconds: number) =>
  new Date(seconds * 1000).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' })

interface FrameProps {
  tint: string
  /** The big tag where a character has its portrait. */
  badge: string
  kind?: ConfigKind
  title: ReactNode
  subtitle: ReactNode
  actions: ReactNode
  tabs: { key: string; label: string }[]
  tab: string
  onTab: (tab: string) => void
  onClose: () => void
  children: ReactNode
}

/** A dialog laid out like a character's details: a banner, tabs, and the tab below. */
function Frame({ tint, badge, kind, title, subtitle, actions, tabs, tab, onTab, onClose, children }: FrameProps) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
  }, [])

  return (
    <dialog
      ref={dialog}
      style={{ '--tint': tint } as CSSProperties}
      aria-labelledby="config-name"
      onClose={onClose}
      onClick={(e) => e.target === e.currentTarget && onClose()}
    >
      <div className="m-banner">
        <span className="cfg-badge" data-kind={kind}>
          {badge}
        </span>
        <div className="m-who">
          <h2 id="config-name">{title}</h2>
          <p>{subtitle}</p>
        </div>
        <div className="cfg-banner-actions">{actions}</div>
        <button className="icon-btn" onClick={onClose} aria-label="Close">
          <Icon name="x" />
        </button>
      </div>
      <div className="tabs" role="tablist">
        {tabs.map(({ key, label }) => (
          <button key={key} role="tab" aria-selected={key === tab} onClick={() => onTab(key)}>
            {label}
          </button>
        ))}
      </div>
      <div className="m-body" role="tabpanel" data-fits>
        {children}
      </div>
    </dialog>
  )
}

/** A name that is edited in place and kept once it is a valid one. */
function NameField({ name, onRename }: { name: string; onRename: (name: string) => void }) {
  const [draft, setDraft] = useState(name)
  useEffect(() => setDraft(name), [name])
  const commit = () => {
    const trimmed = draft.trim()
    if (trimmed && trimmed !== name) onRename(trimmed)
    else setDraft(name)
  }
  return (
    <input
      className="cfg-name"
      value={draft}
      maxLength={80}
      aria-label="Name"
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
    />
  )
}

/** Name, description and what is known about a config: the About tab. */
function About({ config, onDescribe }: { config: OwnedConfig; onDescribe: (description: string) => void }) {
  const facts: [string, string][] = [['Kind', KIND_LABEL[config.kind]]]
  if (config.kind === 'route') facts.push(['Map', mapLabelOf(config.config)])
  facts.push(['What it holds', summaryOf(config)])
  facts.push(['Changed', dateOf(config.updatedAt)])

  return (
    <div className="split cfg-about-tab">
      <section className="pane">
        <h3>Description</h3>
        <textarea
          className="field cfg-about"
          value={config.description ?? ''}
          maxLength={MAX_DESCRIPTION}
          placeholder="What is it for? Where, which class, which level…"
          aria-label="Description"
          onChange={(e) => onDescribe(e.target.value)}
        />
      </section>
      <section className="pane">
        <h3>Details</h3>
        <dl className="facts">
          {facts.map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      </section>
    </div>
  )
}

interface ConfigModalProps {
  /** One of the player's configs. */
  config: OwnedConfig
  library: Library
  source: Source
  onClose: () => void
}

/** One config: what it says, in the tab of its kind, and what it is about. */
export function ConfigModal({ config, library, source, onClose }: ConfigModalProps) {
  const [tab, setTab] = useState('content')
  const subtitle = [config.kind === 'route' ? mapLabelOf(config.config) : summaryOf(config), config.description?.split('\n')[0]]
    .filter(Boolean)
    .join(' · ')

  const remove = () => {
    if (!window.confirm(`Delete "${config.name}"? Characters that play it stop doing so.`)) return
    library.remove(config.id)
    onClose()
  }
  const duplicate = () =>
    void library.create(`${config.name} (copy)`, { kind: config.kind, config: config.config } as ConfigBody, {
      description: config.description,
    })

  const actions = (
    <>
      <button className="chip" onClick={duplicate}>
        Duplicate
      </button>
      <button className="chip danger" onClick={remove}>
        Delete
      </button>
    </>
  )

  return (
    <Frame
      tint={TINT[config.kind]}
      badge={KIND_LABEL[config.kind]}
      kind={config.kind}
      title={<NameField name={config.name} onRename={(name) => library.rename(config.id, name)} />}
      subtitle={subtitle}
      actions={actions}
      tabs={[
        { key: 'content', label: KIND_LABEL[config.kind] },
        { key: 'about', label: 'About' },
      ]}
      tab={tab}
      onTab={setTab}
      onClose={onClose}
    >
      {tab === 'about' ? (
        <About config={config} onDescribe={(description) => library.describe(config.id, description)} />
      ) : (
        <ConfigContent config={config} source={source} onChange={(body) => library.change(config.id, () => body)} />
      )}
    </Frame>
  )
}

const SET_TABS: { key: ConfigKind; label: string }[] = [
  { key: 'combat', label: 'Combat' },
  { key: 'skills', label: 'Skills' },
  { key: 'items', label: 'Items' },
  { key: 'route', label: 'Routes' },
  { key: 'drops', label: 'Drop' },
  { key: 'packets', label: 'Packets' },
  { key: 'macro', label: 'Macros' },
]

/** The kinds of which a set holds any number: the ids it holds of one. */
const manyOf = (loadout: Loadout, kind: 'route' | 'macro') => (kind === 'route' ? loadout.routes : (loadout.macros ?? []))

interface SetModalProps {
  set: ConfigSet
  library: Library
  source: Source
  onClose: () => void
}

/** A set: a tab per kind of config, as a character's details have them, each with the config the set holds. */
export function SetModal({ set, library, source, onClose }: SetModalProps) {
  const [tab, setTab] = useState<ConfigKind>('combat')
  const [shownId, setShownId] = useState<string | undefined>(set.loadout.routes[0])
  const configs = library.configs ?? []
  const of = (kind: ConfigKind) => configs.filter((config) => config.kind === kind).sort((a, b) => a.name.localeCompare(b.name))
  const change = (loadout: Loadout) => library.changeSet(set.id, { loadout })

  const remove = () => {
    if (!window.confirm(`Delete the set "${set.name}"? Its configs stay.`)) return
    library.removeSet(set.id)
    onClose()
  }

  const many = tab === 'route' || tab === 'macro' ? tab : undefined
  const chosenId = many
    ? manyOf(set.loadout, many).includes(shownId ?? '')
      ? shownId
      : undefined
    : set.loadout[tab as Exclude<ConfigKind, 'route' | 'macro'>]
  const chosen = configs.find((config) => config.id === chosenId)
  const listed = many ? of(many) : []

  return (
    <Frame
      tint="var(--focus)"
      badge="Set"
      title={<NameField name={set.name} onRename={(name) => library.changeSet(set.id, { name })} />}
      subtitle={`${idsOf(set.loadout).length} configs · give it to a character in its details`}
      actions={
        <button className="chip danger" onClick={remove}>
          Delete set
        </button>
      }
      tabs={SET_TABS}
      tab={tab}
      onTab={(key) => setTab(key as ConfigKind)}
      onClose={onClose}
    >
      <div className="cfgbar">
        {many ? (
          listed.length === 0 ? (
            <span className="muted">
              {many === 'route'
                ? "You have no route configs yet. Make them in a character's Route tab."
                : "You have no macros yet. Make them in a character's Macros tab."}
            </span>
          ) : (
            <div className="chips set-routes" role="group" aria-label={many === 'route' ? 'Routes of the set' : 'Macros of the set'}>
              {listed.map((config) => {
                const ids = manyOf(set.loadout, many)
                const inSet = ids.includes(config.id)
                return (
                  <span key={config.id} className="set-route" data-in={inSet || undefined} data-shown={config.id === chosenId || undefined}>
                    <input
                      type="checkbox"
                      checked={inSet}
                      aria-label={`${config.name} is in the set`}
                      onChange={() => {
                        const next = inSet ? ids.filter((id) => id !== config.id) : [...ids, config.id]
                        change(many === 'route' ? { ...set.loadout, routes: next } : { ...set.loadout, macros: next })
                        if (!inSet) setShownId(config.id)
                      }}
                    />
                    <button onClick={() => inSet && setShownId(config.id)} disabled={!inSet}>
                      {config.name}
                      <small>{config.kind === 'route' ? mapLabelOf(config.config) : summaryOf(config)}</small>
                    </button>
                  </span>
                )
              })}
            </div>
          )
        ) : (
          <ConfigPicker
            configs={of(tab)}
            chosen={chosen}
            source={source}
            onChoose={(id) => change({ ...set.loadout, [tab]: id })}
            none="Characters given this set play none"
            label={`${KIND_LABEL[tab]} config`}
          />
        )}
        {chosen?.description && <p className="cfgbar-about">{chosen.description}</p>}
      </div>
      {chosen ? (
        <ConfigContent config={chosen} source={source} onChange={(body) => library.change(chosen.id, () => body)} />
      ) : (
        <div className="pane cfg-none">
          <p className="pane-empty">
            <b>{many ? `No ${many} shown` : `No ${KIND_LABEL[tab].toLowerCase()} config in this set`}</b>
            {many
              ? `Tick the ${many === 'route' ? 'routes' : 'macros'} the set holds above, and choose one to see it.`
              : 'Choose one above. Characters given this set then play it.'}
          </p>
        </div>
      )}
    </Frame>
  )
}
