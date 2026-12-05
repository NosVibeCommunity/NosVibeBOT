import { type Character, sourceOf } from '../party/party.ts'
import type { DropConfig, DropItem, Entity } from '../../protocol.ts'
import { GameIcon } from '../../shared/GameIcon.tsx'
import { BagPicker } from './BagPicker.tsx'
import { CatalogSearch } from './CatalogSearch.tsx'
import { NumberSetting, Toggle } from './fields.tsx'
import { useEntities } from './entities.ts'
import { useInventory } from './queries.ts'

/** How often the inventory is asked for while this tab is shown. */
const REFRESH_MS = 2000

export const DROP_FILTERS: { filter: DropConfig['filter']; label: string; hint: string }[] = [
  { filter: 'blacklist', label: 'All but ignored', hint: 'Every item is picked up unless it is switched off here.' },
  { filter: 'whitelist', label: 'Only chosen', hint: 'Only the items switched on here are picked up.' },
]

/** A kind of item as the tab lists it. */
interface Row extends DropItem {
  /** How many of them lie on the map now. */
  count: number
}

/** The kinds of item lying on the map, the most numerous first. */
function kindsOn(entities: Entity[] | undefined): Row[] {
  const byVnum = new Map<number, Row>()
  for (const entity of entities ?? []) {
    if (entity.type !== 'item') continue
    const seen = byVnum.get(entity.vnum)
    byVnum.set(entity.vnum, { vnum: entity.vnum, icon: entity.icon || undefined, name: entity.name, count: (seen?.count ?? 0) + 1 })
  }
  return [...byVnum.values()].sort((a, b) => b.count - a.count)
}

const has = (items: DropItem[], vnum: number) => items.some((item) => item.vnum === vnum)
export const dropNameOf = (item: DropItem) => item.name || `Item ${item.vnum}`
const itemOf = ({ vnum, icon, name }: DropItem): DropItem => ({ vnum, icon, name })

interface Props {
  character: Character
  drops: DropConfig
  change: (apply: (drops: DropConfig) => DropConfig) => void
}

/** Which items lying on the map the bot picks up. */
export function DropTab({ character, drops, change }: Props) {
  const entities = useEntities(character)
  const inventory = useInventory(character, REFRESH_MS)
  const source = sourceOf(character)
  const set = (patch: Partial<DropConfig>) => change((current) => ({ ...current, ...patch }))

  // What lies on the map, then what the config names that does not.
  const rows = kindsOn(entities)
  for (const item of drops.items) {
    if (!has(rows, item.vnum)) rows.push({ ...item, count: 0 })
  }

  /** Whether a kind is picked up: the list names the ignored ones, or the chosen ones. */
  const wanted = (vnum: number) => has(drops.items, vnum) !== (drops.filter === 'blacklist')
  const toggle = (item: DropItem) =>
    set({ items: has(drops.items, item.vnum) ? drops.items.filter((other) => other.vnum !== item.vnum) : [...drops.items, itemOf(item)] })
  /** The other way to say it, with every item listed here picked up or not as before. */
  const setFilter = (filter: DropConfig['filter']) => {
    if (filter === drops.filter) return
    set({ filter, items: rows.filter((row) => !has(drops.items, row.vnum)).map(itemOf) })
  }

  const whitelist = drops.filter === 'whitelist'

  return (
    <div className="split combat">
      <section className="pane">
        <h3>
          Items
          <span className="end choice" role="group" aria-label="Which items are picked up">
            {DROP_FILTERS.map(({ filter, label }) => (
              <button key={filter} aria-pressed={drops.filter === filter} onClick={() => setFilter(filter)}>
                {label}
              </button>
            ))}
          </span>
        </h3>
        <p className="pane-note">{DROP_FILTERS.find(({ filter }) => filter === drops.filter)?.hint}</p>
        <div className="pane-scroll">
          {rows.length === 0 ? (
            <p className="pane-empty">
              <b>{entities ? 'Nothing lies on this map' : 'Looking at the map…'}</b>
              {entities && 'Items show up here once something drops. Add one from the bags or find it by its name.'}
            </p>
          ) : (
            <ul className="entries">
              {rows.map((row) => {
                const on = wanted(row.vnum)
                return (
                  <li key={row.vnum} data-off={!on || undefined}>
                    <span className="skill-icon">
                      <GameIcon source={source} id={row.icon ?? 0} />
                    </span>
                    <span className="skill-name">
                      <b>{dropNameOf(row)}</b>
                      <span className="muted">{row.count > 0 ? `${row.count} on the ground` : `vnum ${row.vnum}, none on the ground`}</span>
                    </span>
                    <input
                      className="switch"
                      type="checkbox"
                      checked={on}
                      onChange={() => toggle(row)}
                      aria-label={`Pick up ${dropNameOf(row)}`}
                      title={on ? 'Picked up' : 'Left on the ground'}
                    />
                  </li>
                )
              })}
            </ul>
          )}
        </div>
        <CatalogSearch
          source={source}
          kind="item"
          action={whitelist ? 'Pick it up' : 'Ignore it'}
          isUsed={(vnum) => has(drops.items, vnum)}
          usedLabel={whitelist ? 'picked up' : 'ignored'}
          onPick={({ vnum, name, icon }) => set({ items: [...drops.items, { vnum, name, icon: icon || undefined }] })}
        />
      </section>

      <div className="side">
        <BagPicker
          source={source}
          bags={inventory}
          anyBag
          isUsed={(vnum) => has(drops.items, vnum)}
          usedLabel={whitelist ? 'picked up' : 'ignored'}
          onPick={(item) => set({ items: [...drops.items, itemOf(item)] })}
        />
        <DropSettings drops={drops} set={set} />
      </div>
    </div>
  )
}

/** How the bot goes about picking items up; read-only without `set`. */
export function DropSettings({ drops, set }: { drops: DropConfig; set?: (patch: Partial<DropConfig>) => void }) {
  return (
    <section className="pane">
      <h3>Picking up</h3>
      <Toggle
        label="Pick up during fights"
        hint="Otherwise the bot first deals with the monsters it may attack nearby."
        checked={drops.duringFight}
        onChange={set && ((duringFight) => set({ duringFight }))}
      />
      <Toggle
        label="Also items dropped for others"
        hint="The game keeps a drop for the player it fell for a while; until then the bot cannot have it."
        checked={drops.others}
        onChange={set && ((others) => set({ others }))}
      />
      <div className="numbers">
        <NumberSetting
          label="How far to go for an item"
          unit="cells"
          value={drops.radius}
          min={1}
          max={50}
          onChange={set && ((cells) => set({ radius: Math.round(cells) }))}
        />
      </div>
    </section>
  )
}
