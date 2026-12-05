// What a config says, laid out as in the tabs of a character's details, for when no
// character is at hand: on the Configs page. Without `onChange` everything is only shown.

import { type CSSProperties, type ReactNode, useEffect, useState } from 'react'
import { useGameImage } from '../../shared/gameImage.ts'
import { CatalogSearch } from '../character/CatalogSearch.tsx'
import type {
  CombatConfig,
  ConfigBody,
  DropConfig,
  DropItem,
  ItemRule,
  MonsterFilter,
  MonsterKind,
  PacketDirection,
  PacketRule,
  PacketsConfig,
  PointKind,
  Route,
  SkillRule,
} from '../../protocol.ts'
import { ConditionsEditor, conditionsText } from '../character/ConditionsEditor.tsx'
import { MacroEditor } from '../macros/MacroEditor.tsx'
import { permissionsOf, triggerText } from '../macros/model.ts'
import { NumberSetting, Toggle } from '../character/fields.tsx'
import { DROP_FILTERS, DropSettings, dropNameOf } from '../character/DropTab.tsx'
import { RuleCard } from '../character/RuleCard.tsx'
import { CASTER_LABEL } from '../character/skillOwners.tsx'
import { GameIcon, MonsterIcon } from '../../shared/GameIcon.tsx'
import { Icon } from '@nosvibebot/ui'
import { SortableList } from '../../shared/SortableList.tsx'

/** The NosVibeBOT and game client the game's images are read from; absent while none is around. */
export type Source = { clientId: string } | undefined

const plural = (count: number, one: string) => `${count} ${one}${count === 1 ? '' : 's'}`

/** A map as people know it: by its name if the route kept it. */
export const mapLabelOf = (route: Pick<Route, 'mapId' | 'mapName'>) =>
  route.mapName ? `${route.mapName} (#${route.mapId})` : `Map #${route.mapId}`

/** What a config holds, in a few words. */
export function summaryOf(config: ConfigBody): string {
  switch (config.kind) {
    case 'combat': {
      const { filter, monsters, priority, radius } = config.config
      const listed =
        filter === 'whitelist'
          ? `Only ${plural(monsters.length, 'monster')}`
          : monsters.length
            ? `All but ${plural(monsters.length, 'monster')}`
            : 'Every monster'
      return `${listed}${priority.length ? `, ${priority.length} first` : ''}, within ${radius} cells`
    }
    case 'skills':
      return plural(config.config.rules.length, 'skill')
    case 'items':
      return plural(config.config.rules.length, 'item')
    case 'route':
      return `${mapLabelOf(config.config)}, ${plural(config.config.points.length, 'point')}`
    case 'drops': {
      const { filter, items, radius } = config.config
      const listed =
        filter === 'whitelist'
          ? `Only ${plural(items.length, 'item')}`
          : items.length
            ? `All but ${plural(items.length, 'item')}`
            : 'Every item'
      return `${listed}, within ${radius} cells`
    }
    case 'packets':
      return `${plural(config.config.blocked.length, 'packet')} blocked`
    case 'macro': {
      const { characters, trigger } = config.config
      const one = plural(characters[0]?.program.steps.length ?? 0, 'step')
      const what = characters.length > 1 ? `${characters.length} characters` : one
      const permissions = permissionsOf(config.config)
      return `${triggerText(trigger)}, ${what}${permissions.length ? ` · may ${permissions.join(', ')}` : ''}`
    }
  }
}

interface Props {
  config: ConfigBody
  source: Source
  /** Replaces what the config says; absent when it is not the player's to change. */
  onChange?: (config: ConfigBody) => void
}

/** What a config says, as the tab of its kind shows it. */
export function ConfigContent({ config, source, onChange }: Props) {
  switch (config.kind) {
    case 'skills':
      return (
        <RulesContent
          title="Rotation"
          note="For every cast the bot takes the first skill from the top that is ready and whose conditions hold."
          rules={config.config.rules}
          source={source}
          ordered
          inFight
          whenEmpty="Cast whenever it is ready"
          onChange={onChange && ((rules) => onChange({ kind: 'skills', config: { rules: rules as SkillRule[] } }))}
        />
      )
    case 'items':
      return (
        <RulesContent
          title="Used by the bot"
          note="Checked all the time while the bot runs, in and out of fights."
          rules={config.config.rules}
          source={source}
          whenEmpty="Not used until it has a condition"
          onChange={onChange && ((rules) => onChange({ kind: 'items', config: { rules: rules as ItemRule[] } }))}
        />
      )
    case 'combat':
      return (
        <CombatContent
          combat={config.config}
          source={source}
          onChange={onChange && ((combat) => onChange({ kind: 'combat', config: combat }))}
        />
      )
    case 'route':
      return (
        <RouteContent
          route={config.config}
          source={source}
          onChange={onChange && ((route) => onChange({ kind: 'route', config: route }))}
        />
      )
    case 'drops':
      return (
        <DropContent drops={config.config} source={source} onChange={onChange && ((drops) => onChange({ kind: 'drops', config: drops }))} />
      )
    case 'packets':
      return <PacketsContent packets={config.config} onChange={onChange && ((packets) => onChange({ kind: 'packets', config: packets }))} />
    case 'macro':
      return (
        <div className="pane macro-pane">
          <MacroEditor
            config={config.config}
            source={source}
            onChange={onChange && ((macro) => onChange({ kind: 'macro', config: macro }))}
          />
        </div>
      )
  }
}

/** A titled pane that takes the height there is and scrolls what is long. */
function Pane({
  title,
  count,
  note,
  end,
  grow,
  children,
}: {
  title: string
  count?: number
  note?: string
  end?: ReactNode
  grow?: boolean
  children: ReactNode
}) {
  return (
    <section className={`pane${grow ? ' grow' : ''}`}>
      <h3>
        {title}
        {count !== undefined && count > 0 && <span className="count">{count}</span>}
        {end && <span className="end">{end}</span>}
      </h3>
      {note && <p className="pane-note">{note}</p>}
      <div className="pane-scroll">{children}</div>
    </section>
  )
}

const Empty = ({ title, children }: { title: string; children?: ReactNode }) => (
  <p className="pane-empty">
    <b>{title}</b>
    {children}
  </p>
)

// ---- drops -------------------------------------------------------------------

function DropContent({ drops, source, onChange }: { drops: DropConfig; source: Source; onChange?: (drops: DropConfig) => void }) {
  const set = onChange && ((patch: Partial<DropConfig>) => onChange({ ...drops, ...patch }))
  const whitelist = drops.filter === 'whitelist'

  return (
    <div className="split combat">
      <section className="pane">
        <h3>
          {whitelist ? 'Picked up' : 'Ignored'}
          {drops.items.length > 0 && <span className="count">{drops.items.length}</span>}
          <span className="end choice" role="group" aria-label="Which items are picked up">
            {DROP_FILTERS.map(({ filter, label }) => (
              <button key={filter} aria-pressed={drops.filter === filter} disabled={!set} onClick={() => set?.({ filter })}>
                {label}
              </button>
            ))}
          </span>
        </h3>
        <p className="pane-note">{DROP_FILTERS.find(({ filter }) => filter === drops.filter)?.hint}</p>
        <div className="pane-scroll">
          {drops.items.length === 0 ? (
            <Empty title={whitelist ? 'Nothing is picked up' : 'Every item is picked up'}>
              {set && 'Find items by their name below, or choose them'}
              {!set && 'Items are best chosen'} in a character's details, from what lies on its map and what it carries.
            </Empty>
          ) : (
            <ul className="entries">
              {drops.items.map((item: DropItem) => (
                <li key={item.vnum}>
                  <span className="skill-icon">
                    <GameIcon source={source} id={item.icon ?? 0} />
                  </span>
                  <span className="skill-name">
                    <b>{dropNameOf(item)}</b>
                    <span className="muted">vnum {item.vnum}</span>
                  </span>
                  {set && (
                    <button
                      className="icon-btn"
                      aria-label={`Remove ${dropNameOf(item)}`}
                      onClick={() => set({ items: drops.items.filter((other) => other.vnum !== item.vnum) })}
                    >
                      <Icon name="x" />
                    </button>
                  )}
                </li>
              ))}
            </ul>
          )}
        </div>
        {set && (
          <CatalogSearch
            source={source}
            kind="item"
            action={whitelist ? 'Pick it up' : 'Ignore it'}
            isUsed={(vnum) => drops.items.some((item) => item.vnum === vnum)}
            usedLabel={whitelist ? 'picked up' : 'ignored'}
            onPick={({ vnum, name, icon }) => set({ items: [...drops.items, { vnum, name, icon: icon || undefined }] })}
          />
        )}
      </section>
      <div className="side">
        <DropSettings drops={drops} set={set} />
      </div>
    </div>
  )
}

// ---- skills and items --------------------------------------------------------

type Rule = SkillRule | ItemRule

/** Tells rules apart: the same skill may be cast by the character and by a companion. */
const keyOfRule = (rule: Rule) => `${('caster' in rule && rule.caster) || 'character'}:${rule.vnum}`

interface RulesProps {
  title: string
  note: string
  rules: Rule[]
  source: Source
  /** Whether their order matters, as it does for skills. */
  ordered?: boolean
  /** Whether the conditions about enemies and the target are offered. */
  inFight?: boolean
  whenEmpty: string
  onChange?: (rules: Rule[]) => void
}

const whenOf = (rule: Rule, whenEmpty: string) => (rule.conditions.length === 0 ? whenEmpty : conditionsText(rule.conditions, rule.match))

function RulesContent({ title, note, rules, source, ordered, inFight = false, whenEmpty, onChange }: RulesProps) {
  const patch = (key: string, change: Partial<Rule>) =>
    onChange?.(rules.map((rule) => (keyOfRule(rule) === key ? { ...rule, ...change } : rule)))
  const card = (rule: Rule, index: number) => (
    <RuleCard
      source={source}
      icon={rule.icon}
      order={ordered ? index + 1 : undefined}
      title={rule.name || `#${rule.vnum}`}
      meta={'caster' in rule && rule.caster ? `${CASTER_LABEL[rule.caster]} · vnum ${rule.vnum}` : `vnum ${rule.vnum}`}
      enabled={rule.enabled}
      onEnabled={onChange && ((enabled) => patch(keyOfRule(rule), { enabled }))}
      onRemove={onChange && (() => onChange(rules.filter((other) => keyOfRule(other) !== keyOfRule(rule))))}
    >
      {onChange ? (
        <ConditionsEditor
          conditions={rule.conditions}
          onChange={(conditions) => patch(keyOfRule(rule), { conditions })}
          match={rule.match ?? 'all'}
          onMatch={(match) => patch(keyOfRule(rule), { match })}
          inFight={inFight}
          whenEmpty={whenEmpty}
        />
      ) : (
        <p className="conditions muted">{whenOf(rule, whenEmpty)}</p>
      )}
    </RuleCard>
  )

  return (
    <div className="split single">
      <Pane title={title} count={rules.length} note={note}>
        {rules.length === 0 ? (
          <Empty title="Nothing yet">Add to it in a character's details, where its skills and bags are at hand.</Empty>
        ) : ordered && onChange ? (
          <SortableList items={rules} keyOf={keyOfRule} onReorder={onChange} aria-label={title}>
            {card}
          </SortableList>
        ) : (
          <ul className="entries">
            {rules.map((rule, index) => (
              <li key={keyOfRule(rule)}>{card(rule, index)}</li>
            ))}
          </ul>
        )}
      </Pane>
    </div>
  )
}

// ---- combat ------------------------------------------------------------------

const FILTERS: { filter: MonsterFilter; label: string; hint: string }[] = [
  { filter: 'blacklist', label: 'All but ignored', hint: 'Every monster is attacked except the ones listed here.' },
  { filter: 'whitelist', label: 'Only chosen', hint: 'Only the monsters listed here are attacked.' },
]

const nameOf = (kind: MonsterKind) => kind.name || `Monster ${kind.vnum}`

function CombatContent({ combat, source, onChange }: { combat: CombatConfig; source: Source; onChange?: (combat: CombatConfig) => void }) {
  const set = onChange && ((patch: Partial<CombatConfig>) => onChange({ ...combat, ...patch }))
  const has = (kinds: MonsterKind[], wanted: number) => kinds.some((kind) => kind.vnum === wanted)

  const monster = (kind: MonsterKind, order?: number) => (
    <>
      <span className="skill-icon">
        <MonsterIcon source={source} vnum={kind.vnum} icon={kind.icon} name={kind.name} />
        {order !== undefined && <i className="rule-order">{order}</i>}
      </span>
      <span className="skill-name">
        <b>{nameOf(kind)}</b>
        <span className="muted">vnum {kind.vnum}</span>
      </span>
    </>
  )

  return (
    <div className="split combat">
      <section className="pane">
        <h3>
          {combat.filter === 'whitelist' ? 'Attacked' : 'Ignored'}
          {combat.monsters.length > 0 && <span className="count">{combat.monsters.length}</span>}
          <span className="end choice" role="group" aria-label="Which monsters are attacked">
            {FILTERS.map(({ filter, label }) => (
              <button key={filter} aria-pressed={combat.filter === filter} disabled={!set} onClick={() => set?.({ filter })}>
                {label}
              </button>
            ))}
          </span>
        </h3>
        <p className="pane-note">{FILTERS.find(({ filter }) => filter === combat.filter)?.hint}</p>
        <div className="pane-scroll">
          {combat.monsters.length === 0 ? (
            <Empty title={combat.filter === 'whitelist' ? 'Nothing is attacked' : 'Every monster is attacked'}>
              {set && 'Find monsters by their name below, or choose them'}
              {!set && 'Monsters are best chosen'} in a character's details, where those of its map are listed.
            </Empty>
          ) : (
            <ul className="entries">
              {combat.monsters.map((kind) => (
                <li key={kind.vnum}>
                  {monster(kind)}
                  {set && (
                    <>
                      <button
                        className="icon-btn star"
                        aria-pressed={has(combat.priority, kind.vnum)}
                        title="Attack before other monsters"
                        onClick={() =>
                          set({
                            priority: has(combat.priority, kind.vnum)
                              ? combat.priority.filter((other) => other.vnum !== kind.vnum)
                              : [...combat.priority, kind],
                          })
                        }
                      >
                        <Icon name="star" />
                      </button>
                      <button
                        className="icon-btn"
                        aria-label={`Remove ${nameOf(kind)}`}
                        onClick={() => set({ monsters: combat.monsters.filter((other) => other.vnum !== kind.vnum) })}
                      >
                        <Icon name="x" />
                      </button>
                    </>
                  )}
                </li>
              ))}
            </ul>
          )}
        </div>
        {set && (
          <CatalogSearch
            source={source}
            kind="monster"
            action={combat.filter === 'whitelist' ? 'Attack it' : 'Ignore it'}
            isUsed={(vnum) => has(combat.monsters, vnum)}
            usedLabel={combat.filter === 'whitelist' ? 'attacked' : 'ignored'}
            onPick={({ vnum, name, icon }) => set({ monsters: [...combat.monsters, { vnum, name, icon: icon || undefined }] })}
          />
        )}
      </section>

      <div className="side">
        <Pane title="Attack first" count={combat.priority.length} grow>
          {combat.priority.length === 0 ? (
            <Empty title="The nearest monster first" />
          ) : set ? (
            <SortableList
              items={combat.priority}
              keyOf={(kind) => kind.vnum}
              onReorder={(priority) => set({ priority })}
              aria-label="Attack first"
            >
              {(kind, index) => (
                <>
                  {monster(kind, index + 1)}
                  <button
                    className="icon-btn"
                    aria-label={`Remove ${nameOf(kind)}`}
                    onClick={() => set({ priority: combat.priority.filter((other) => other.vnum !== kind.vnum) })}
                  >
                    <Icon name="x" />
                  </button>
                </>
              )}
            </SortableList>
          ) : (
            <ul className="entries">
              {combat.priority.map((kind, index) => (
                <li key={kind.vnum}>{monster(kind, index + 1)}</li>
              ))}
            </ul>
          )}
        </Pane>
        <section className="pane">
          <h3>Fighting</h3>
          <Toggle
            label="Select the monster in the game"
            hint="As a click on it does: the game shows its frame and asks the server for its HP."
            checked={combat.selectTarget}
            onChange={set && ((selectTarget) => set({ selectTarget }))}
          />
          <Toggle
            label="Leave bosses alone"
            hint="Map and event bosses, and the bosses of raids and time-spaces, are never attacked."
            checked={combat.ignoreBosses ?? false}
            onChange={set && ((ignoreBosses) => set({ ignoreBosses }))}
          />
          <Toggle
            label="Attack with pets and partner"
            hint="They are ordered to attack the monster the character attacks."
            checked={combat.attackWithCompanions}
            onChange={set && ((attackWithCompanions) => set({ attackWithCompanions }))}
          />
          <div className="numbers">
            <NumberSetting
              label="Search radius around a kill point"
              unit="cells"
              value={combat.radius}
              min={1}
              max={50}
              onChange={set && ((cells) => set({ radius: Math.round(cells) }))}
            />
          </div>
        </section>
      </div>
    </div>
  )
}

// ---- route -------------------------------------------------------------------

const POINT_LABEL: Record<PointKind, string> = { kill: 'Kill', walk: 'Walk', portal: 'Portal', macro: 'Macro' }

/** The size in pixels of an image, once it has loaded. */
function useImageSize(url: string | undefined) {
  const [size, setSize] = useState<{ width: number; height: number }>()
  useEffect(() => {
    setSize(undefined)
    if (!url) return
    const image = new Image()
    // Asked for as the app asks for every image of the game (src-tauri/src/images.rs).
    image.crossOrigin = 'anonymous'
    image.onload = () => setSize({ width: image.naturalWidth, height: image.naturalHeight })
    image.src = url
    return () => {
      image.onload = null
    }
  }, [url])
  return size
}

function RouteContent({ route, source, onChange }: { route: Route; source: Source; onChange?: (route: Route) => void }) {
  const layout = useGameImage(source, { kind: 'map', id: route.mapId })
  // The layout has a pixel per cell, so its size is the map's.
  const size = useImageSize(layout)
  const set = onChange && ((patch: Partial<Route>) => onChange({ ...route, ...patch }))
  const seconds = (ms: number) => ms / 1000

  const at = ({ x, y }: { x: number; y: number }): CSSProperties | undefined =>
    size && { left: `${((x + 0.5) / size.width) * 100}%`, top: `${((y + 0.5) / size.height) * 100}%` }
  const line = route.points.map((point) => `${point.x + 0.5},${point.y + 0.5}`).join(' ')

  return (
    <div className="split route">
      <section className="route-map" aria-label={`Route on ${mapLabelOf(route)}`}>
        <div className="map-stage">
          {size && layout ? (
            <div
              className="minimap-view"
              style={{ aspectRatio: `${size.width} / ${size.height}`, '--ratio': size.width / size.height } as CSSProperties}
            >
              <div className="minimap-ground" style={{ maskImage: `url(${layout})` }} />
              <svg className="route-lines" viewBox={`0 0 ${size.width} ${size.height}`} preserveAspectRatio="none">
                {route.repeat && route.points.length > 2 ? <polygon points={line} /> : <polyline points={line} />}
              </svg>
              {route.points.map((point, index) => (
                <i key={index} className="route-point" data-kind={point.kind} style={at(point)}>
                  {index + 1}
                </i>
              ))}
            </div>
          ) : (
            <p className="muted">{source ? 'Drawing the map…' : 'The map is drawn while one of your game clients is around.'}</p>
          )}
        </div>
        <p className="muted">Points are placed and moved in a character's Route tab, on the map it stands on.</p>
      </section>

      <div className="side">
        <Pane title="Points" count={route.points.length} grow>
          {route.points.length === 0 ? (
            <Empty title="No points" />
          ) : (
            <ol className="entries">
              {route.points.map((point, index) => (
                <li key={index}>
                  <div className="point-row">
                    <i className="route-badge" data-kind={point.kind}>
                      {index + 1}
                    </i>
                    <b>
                      {point.x}, {point.y}
                    </b>
                    <span className="kind" data-kind={point.kind}>
                      {POINT_LABEL[point.kind]}
                    </span>
                  </div>
                </li>
              ))}
            </ol>
          )}
        </Pane>
        <section className="pane">
          <h3>Walking</h3>
          <Toggle
            label="Loop"
            hint="Start over after the last point."
            checked={route.repeat}
            onChange={set && ((repeat) => set({ repeat }))}
          />
          <Toggle
            label="Walk with pets and partner"
            checked={route.walkWithCompanions}
            onChange={set && ((walkWithCompanions) => set({ walkWithCompanions }))}
          />
          <Toggle
            label="Wait for monsters to respawn"
            hint="Each round starts once a monster is near the first point."
            checked={route.waitForMonsters}
            onChange={set && ((waitForMonsters) => set({ waitForMonsters }))}
          />
          <Toggle
            label="Amulet of Return after the last point"
            hint="Instead of walking back to the first point, the character goes to where it saved its place. If a monster breaks the dance off, the bot kills it and dances again. Without Loop, the bot stops once it is back. Needs an Amulet of Return (2071 or 10011) in the etc bag."
            checked={route.returnAmulet}
            onChange={set && ((returnAmulet) => set({ returnAmulet }))}
          />
          <div className="numbers">
            <NumberSetting
              label="Random offset"
              unit="cells"
              value={route.randomize}
              max={10}
              onChange={set && ((cells) => set({ randomize: Math.round(cells) }))}
            />
            <NumberSetting
              label="Wait at each point"
              unit="s"
              value={seconds(route.waitAtPointMs)}
              max={3600}
              step={0.5}
              onChange={set && ((s) => set({ waitAtPointMs: Math.round(s * 1000) }))}
            />
            <NumberSetting
              label="Wait after the last"
              unit="s"
              value={seconds(route.waitAtEndMs)}
              max={3600}
              step={0.5}
              onChange={set && ((s) => set({ waitAtEndMs: Math.round(s * 1000) }))}
            />
          </div>
        </section>
      </div>
    </div>
  )
}

// ---- packets -----------------------------------------------------------------

const sameRule = (a: PacketRule, b: PacketRule) => a.direction === b.direction && a.header === b.header

function PacketsContent({ packets, onChange }: { packets: PacketsConfig; onChange?: (packets: PacketsConfig) => void }) {
  const [direction, setDirection] = useState<PacketDirection>('received')
  const [header, setHeader] = useState('')
  const word = header.trim()
  const rule = { direction, header: word }
  const valid = word !== '' && !/\s/.test(word) && !packets.blocked.some((other) => sameRule(other, rule))

  return (
    <div className="split single">
      <section className="pane">
        <h3>
          Blocked packets
          {packets.blocked.length > 0 && <span className="count">{packets.blocked.length}</span>}
        </h3>
        <p className="pane-note">
          A blocked packet is dropped inside the game client: a sent one never leaves, a received one is never handled.
        </p>
        <div className="pane-scroll">
          {packets.blocked.length === 0 ? (
            <Empty title="Nothing is blocked" />
          ) : (
            <ul className="entries">
              {packets.blocked.map((blocked) => (
                <li key={`${blocked.direction} ${blocked.header}`}>
                  <span className="skill-name">
                    <b>
                      <code>{blocked.header}</code>
                    </b>
                    <span className="muted">{blocked.direction === 'sent' ? 'Sent by the game ↑' : 'Received from the server ↓'}</span>
                  </span>
                  {onChange && (
                    <button
                      className="icon-btn"
                      aria-label={`Stop blocking ${blocked.header}`}
                      onClick={() => onChange({ blocked: packets.blocked.filter((other) => !sameRule(other, blocked)) })}
                    >
                      <Icon name="x" />
                    </button>
                  )}
                </li>
              ))}
            </ul>
          )}
        </div>
        {onChange && (
          <form
            className="pane-foot"
            onSubmit={(e) => {
              e.preventDefault()
              if (!valid) return
              onChange({ blocked: [...packets.blocked, rule] })
              setHeader('')
            }}
          >
            <select
              className="field"
              value={direction}
              onChange={(e) => setDirection(e.target.value as PacketDirection)}
              aria-label="Direction"
            >
              <option value="received">Received ↓</option>
              <option value="sent">Sent ↑</option>
            </select>
            <input
              className="field grow"
              value={header}
              onChange={(e) => setHeader(e.target.value)}
              placeholder="Header, such as walk"
              aria-label="Header"
            />
            <button className="btn btn-line" disabled={!valid}>
              Block
            </button>
          </form>
        )}
      </section>
    </div>
  )
}
