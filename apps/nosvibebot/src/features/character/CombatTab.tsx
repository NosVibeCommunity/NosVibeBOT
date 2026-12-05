import { useEffect } from 'react'
import { type Character, sourceOf } from '../party/party.ts'
import type { CombatConfig, Entity, MonsterFilter, MonsterKind } from '../../protocol.ts'
import { MonsterIcon } from '../../shared/GameIcon.tsx'
import { Icon } from '@nosvibebot/ui'
import { SortableList } from '../../shared/SortableList.tsx'
import { CatalogSearch } from './CatalogSearch.tsx'
import { NumberSetting, Toggle } from './fields.tsx'
import { useEntities } from './entities.ts'

const FILTERS: { filter: MonsterFilter; label: string; hint: string }[] = [
  { filter: 'blacklist', label: 'All but ignored', hint: 'Every monster is attacked unless it is switched off here.' },
  { filter: 'whitelist', label: 'Only chosen', hint: 'Only the monsters switched on here are attacked.' },
]

/** A kind of monster as the tab lists it. */
interface Row extends MonsterKind {
  /** How many of them are on the map now. */
  count: number
  /** Lowest and highest level among them; absent when none is on the map. */
  levels?: [number, number]
}

/** The kinds of monster on the map, the most numerous first. */
function kindsOn(entities: Entity[] | undefined): Row[] {
  const byVnum = new Map<number, Row>()
  for (const entity of entities ?? []) {
    if (entity.type !== 'monster') continue
    const seen = byVnum.get(entity.vnum)
    const [low, high] = seen?.levels ?? [entity.level, entity.level]
    byVnum.set(entity.vnum, {
      vnum: entity.vnum,
      icon: entity.icon || undefined,
      name: entity.name,
      count: (seen?.count ?? 0) + 1,
      levels: [Math.min(low, entity.level), Math.max(high, entity.level)],
    })
  }
  return [...byVnum.values()].sort((a, b) => b.count - a.count)
}

const has = (kinds: MonsterKind[], vnum: number) => kinds.some((kind) => kind.vnum === vnum)
const nameOf = (kind: MonsterKind) => kind.name || `Monster ${kind.vnum}`

function metaOf(row: Row): string {
  if (!row.levels) return `vnum ${row.vnum}, not on this map`
  const [low, high] = row.levels
  return `Lv ${low === high ? low : `${low}–${high}`}, ${row.count} on this map`
}

interface Props {
  character: Character
  combat: CombatConfig
  change: (apply: (combat: CombatConfig) => CombatConfig) => void
}

/** Which monsters the bot fights, in which order, and how. */
export function CombatTab({ character, combat, change }: Props) {
  const entities = useEntities(character)
  const source = sourceOf(character)

  const set = (patch: Partial<CombatConfig>) => change((current) => ({ ...current, ...patch }))

  // What is on the map, then what the settings name that is not.
  const seen = kindsOn(entities)
  const rows = [...seen]
  for (const kind of [...combat.monsters, ...combat.priority]) {
    if (!has(rows, kind.vnum)) rows.push({ ...kind, count: 0 })
  }
  const kindOf = ({ vnum, icon, name }: MonsterKind): MonsterKind => ({ vnum, icon, name })

  // Monsters the config names without their face (it was made before faces were known)
  // learn it from the map once one of them is around.
  const faceOf = (vnum: number) => seen.find((row) => row.vnum === vnum)?.icon
  const learn = (kinds: MonsterKind[]) => kinds.map((kind) => (kind.icon ? kind : { ...kind, icon: faceOf(kind.vnum) }))
  const unlearned = [...combat.monsters, ...combat.priority].filter((kind) => !kind.icon && faceOf(kind.vnum)).length
  useEffect(() => {
    if (unlearned > 0) change((current) => ({ ...current, monsters: learn(current.monsters), priority: learn(current.priority) }))
    // `learn` reads the map of this render; it only matters when there is something to learn.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [unlearned])

  /** Whether a kind is attacked: the list names the ignored ones, or the chosen ones. */
  const attacked = (vnum: number) => has(combat.monsters, vnum) !== (combat.filter === 'blacklist')
  const toggleAttacked = (row: Row) =>
    set({
      monsters: has(combat.monsters, row.vnum)
        ? combat.monsters.filter((kind) => kind.vnum !== row.vnum)
        : [...combat.monsters, kindOf(row)],
    })
  /** The other way to say it, with every monster listed here attacked or not as before. */
  const setFilter = (filter: MonsterFilter) => {
    if (filter === combat.filter) return
    set({ filter, monsters: rows.filter((row) => !has(combat.monsters, row.vnum)).map(kindOf) })
  }
  const togglePriority = (row: Row) =>
    set({
      priority: has(combat.priority, row.vnum)
        ? combat.priority.filter((kind) => kind.vnum !== row.vnum)
        : [...combat.priority, kindOf(row)],
    })

  const whitelist = combat.filter === 'whitelist'

  return (
    <div className="split combat">
      <section className="pane">
        <h3>
          Monsters
          <span className="end choice" role="group" aria-label="Which monsters are attacked">
            {FILTERS.map(({ filter, label }) => (
              <button key={filter} aria-pressed={combat.filter === filter} onClick={() => setFilter(filter)}>
                {label}
              </button>
            ))}
          </span>
        </h3>
        <p className="pane-note">{FILTERS.find(({ filter }) => filter === combat.filter)?.hint}</p>
        <div className="pane-scroll">
          {rows.length === 0 ? (
            <p className="pane-empty">
              <b>{entities ? 'No monsters on this map' : 'Looking at the map…'}</b>
              {entities && 'Go where the monsters are, or find one by its name below.'}
            </p>
          ) : (
            <ul className="entries">
              {rows.map((row) => {
                const on = attacked(row.vnum)
                const first = has(combat.priority, row.vnum)
                return (
                  <li key={row.vnum} data-off={!on || undefined}>
                    <span className="skill-icon">
                      <MonsterIcon source={source} vnum={row.vnum} icon={row.icon} name={row.name} />
                    </span>
                    <span className="skill-name">
                      <b>{nameOf(row)}</b>
                      <span className="muted">{metaOf(row)}</span>
                    </span>
                    <button
                      className="icon-btn star"
                      aria-pressed={first}
                      aria-label={`Attack ${nameOf(row)} before other monsters`}
                      title={first ? 'Attacked before other monsters' : 'Attack before other monsters'}
                      onClick={() => togglePriority(row)}
                    >
                      <Icon name="star" />
                    </button>
                    <input
                      className="switch"
                      type="checkbox"
                      checked={on}
                      onChange={() => toggleAttacked(row)}
                      aria-label={`Attack ${nameOf(row)}`}
                      title={on ? 'Attacked' : 'Ignored'}
                    />
                  </li>
                )
              })}
            </ul>
          )}
        </div>
        <CatalogSearch
          source={source}
          kind="monster"
          action={whitelist ? 'Attack it' : 'Ignore it'}
          isUsed={(vnum) => has(combat.monsters, vnum)}
          usedLabel={whitelist ? 'attacked' : 'ignored'}
          onPick={({ vnum, name, icon }) => set({ monsters: [...combat.monsters, { vnum, name, icon: icon || undefined }] })}
        />
      </section>

      <div className="side">
        <section className="pane grow">
          <h3>
            Attack first
            {combat.priority.length > 0 && <span className="count">{combat.priority.length}</span>}
          </h3>
          <div className="pane-scroll">
            {combat.priority.length === 0 ? (
              <p className="pane-empty">
                <b>The nearest monster first</b>
                Star a monster to have it attacked before the others.
              </p>
            ) : (
              <SortableList
                items={combat.priority}
                keyOf={(kind) => kind.vnum}
                onReorder={(priority) => set({ priority })}
                aria-label="Monsters attacked first, the most important at the top"
              >
                {(kind, index) => (
                  <>
                    <span className="skill-icon">
                      <MonsterIcon source={source} vnum={kind.vnum} icon={kind.icon ?? faceOf(kind.vnum)} name={kind.name} />
                      <i className="rule-order">{index + 1}</i>
                    </span>
                    <span className="skill-name">
                      <b>{nameOf(kind)}</b>
                      <span className="muted">vnum {kind.vnum}</span>
                    </span>
                    <button
                      className="icon-btn"
                      aria-label={`Remove ${nameOf(kind)}`}
                      onClick={() => togglePriority({ ...kind, count: 0 })}
                    >
                      <Icon name="x" />
                    </button>
                  </>
                )}
              </SortableList>
            )}
          </div>
        </section>

        <section className="pane">
          <h3>Fighting</h3>
          <Toggle
            label="Select the monster in the game"
            hint="As a click on it does: the game shows its frame and asks the server for its HP."
            checked={combat.selectTarget}
            onChange={(selectTarget) => set({ selectTarget })}
          />
          <Toggle
            label="Leave bosses alone"
            hint="Map and event bosses, and the bosses of raids and time-spaces, are never attacked."
            checked={combat.ignoreBosses ?? false}
            onChange={(ignoreBosses) => set({ ignoreBosses })}
          />
          <Toggle
            label="Attack with pets and partner"
            hint="They are ordered to attack the monster the character attacks."
            checked={combat.attackWithCompanions}
            onChange={(attackWithCompanions) => set({ attackWithCompanions })}
          />
          <div className="numbers">
            <NumberSetting
              label="Search radius around a kill point"
              unit="cells"
              value={combat.radius}
              min={1}
              max={50}
              onChange={(cells) => set({ radius: Math.round(cells) })}
            />
          </div>
        </section>
      </div>
    </div>
  )
}
