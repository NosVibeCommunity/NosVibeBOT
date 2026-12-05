import { type Character, sourceOf } from '../party/party.ts'
import type { Bag, ItemRule } from '../../protocol.ts'
import { BagPicker } from './BagPicker.tsx'
import { CatalogSearch } from './CatalogSearch.tsx'
import { ConditionsEditor } from './ConditionsEditor.tsx'
import { RuleCard } from './RuleCard.tsx'
import { useInventory } from './queries.ts'

/** How often the inventory is asked for while this tab is shown. */
const REFRESH_MS = 2000

/** How many of each item the bags hold, all stacks added up. */
function stockOf(bags: Bag[]): Map<number, number> {
  const stock = new Map<number, number>()
  for (const item of bags.flatMap((bag) => bag.items)) stock.set(item.vnum, (stock.get(item.vnum) ?? 0) + item.quantity)
  return stock
}

interface Props {
  character: Character
  /** What the bot uses, and what replaces it. */
  rules: ItemRule[]
  setRules: (rules: ItemRule[]) => void
}

/** The items the bot uses by itself, and when. */
export function ItemsTab({ character, rules, setRules }: Props) {
  const inventory = useInventory(character, REFRESH_MS)

  const source = sourceOf(character)
  const stock = inventory && stockOf(inventory)

  const patch = (vnum: number, change: Partial<ItemRule>) =>
    setRules(rules.map((rule) => (rule.vnum === vnum ? { ...rule, ...change } : rule)))
  const isUsed = (vnum: number) => rules.some((rule) => rule.vnum === vnum)
  // Without conditions an item is never used: adding it only puts it up for its conditions.
  const add = ({ vnum, name, icon }: { vnum: number; name: string; icon: number }) =>
    setRules([...rules, { vnum, name, icon, enabled: true, conditions: [] }])

  return (
    <div className="split picker">
      <section className="pane">
        <h3>
          Used by the bot
          {rules.length > 0 && <span className="count">{rules.length}</span>}
        </h3>
        <p className="pane-note">Checked all the time while the bot runs, in and out of fights.</p>
        <div className="pane-scroll">
          {rules.length === 0 ? (
            <p className="pane-empty">
              <b>Nothing yet</b>
              Click an item in the bags, or find any item by its name below, and say when to use it.
            </p>
          ) : (
            <ul className="entries">
              {rules.map((rule) => (
                <li key={rule.vnum}>
                  <RuleCard
                    source={source}
                    icon={rule.icon}
                    title={rule.name || `Item ${rule.vnum}`}
                    meta={stock ? `${(stock.get(rule.vnum) ?? 0).toLocaleString('en-US')} in the bags` : `vnum ${rule.vnum}`}
                    enabled={rule.enabled}
                    onEnabled={(enabled) => patch(rule.vnum, { enabled })}
                    onRemove={() => setRules(rules.filter((other) => other.vnum !== rule.vnum))}
                  >
                    <ConditionsEditor
                      conditions={rule.conditions}
                      onChange={(conditions) => patch(rule.vnum, { conditions })}
                      match={rule.match ?? 'all'}
                      onMatch={(match) => patch(rule.vnum, { match })}
                      inFight={false}
                      whenEmpty="Not used until it has a condition"
                    />
                  </RuleCard>
                </li>
              ))}
            </ul>
          )}
        </div>
        <CatalogSearch source={source} kind="item" action="Use it" isUsed={isUsed} usedLabel="used" onPick={add} />
      </section>

      <BagPicker source={source} bags={inventory} isUsed={isUsed} onPick={add} />
    </div>
  )
}
